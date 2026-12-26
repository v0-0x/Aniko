//! Someone's page on AniList: what they've watched in numbers, what they and
//! those they follow are up to, their favorites, and who follows whom.

mod feed;
mod side;

use std::sync::Arc;

use chrono::{DateTime, Local};
use egui::{Align, CursorIcon, Layout, Rect, RichText, Role, Sense, Ui, Vec2, WidgetInfo, vec2};
use lucide_icons::Icon;

use self::feed::FeedView;
use super::content;
use crate::anilist::{Feed, People, Profile, User, character_address, user_address};
use crate::backend::NoticeKind;
use crate::jobs::{Fetch, Task};
use crate::ui::cards;
use crate::ui::cx::{Action, Cx, Page, Route};
use crate::ui::theme::{self, RADIUS, Theme};
use crate::ui::widgets::{
    BAR_HEIGHT, Look, PAGE_MARGIN, backdrop, button, empty, failed, fit_text, grid, heading,
    icon_button, link, loading, muted, page_title, paint_picture, tabs,
};
use crate::util::Result;
use crate::util::format::thousands;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Activity,
    Favorites,
    Following,
    Followers,
}

pub struct ProfilePage {
    /// `None` is the user who's logged in.
    name: Option<String>,
    profile: Fetch<Arc<Profile>>,
    tab: Tab,
    /// Of the people the user follows, or the user's own.
    shows_own: bool,
    following: FeedView,
    own: FeedView,
    /// The answer to following them, or to no longer doing it.
    follow: Option<Task<Result<bool>>>,
}

impl ProfilePage {
    pub fn new(name: Option<String>) -> Self {
        Self {
            name,
            profile: Fetch::default(),
            tab: Tab::default(),
            shows_own: false,
            following: FeedView::new(true),
            own: FeedView::new(false),
            follow: None,
        }
    }

    fn load(&mut self, cx: &Cx<'_>, again: bool) {
        let name = self.name.clone();
        self.profile.start(
            cx.backend
                .run(move |b| b.anilist.profile(name.as_deref(), again)),
        );
        self.following = FeedView::new(true);
        self.own = FeedView::new(false);
    }

    fn poll(&mut self, cx: &Cx<'_>) {
        if self.profile.is_idle() {
            self.load(cx, false);
        }
        self.profile.poll();
        let Some(answer) = self.follow.as_ref().and_then(Task::take) else {
            return;
        };
        self.follow = None;
        let Some(profile) = self.profile.get() else {
            return;
        };
        match answer {
            Ok(is_following) => {
                let text = if is_following {
                    format!("Following {}", profile.name)
                } else {
                    format!("Stopped following {}", profile.name)
                };
                cx.backend.notify(NoticeKind::Success, text);
                let profile = Profile {
                    is_following,
                    ..Profile::clone(profile)
                };
                self.profile.set(Arc::new(profile));
            }
            Err(e) => cx.backend.notify(NoticeKind::Error, e.to_string()),
        }
    }
}

impl Page for ProfilePage {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        if cx.backend.anilist.viewer().is_none() {
            return content(ui, |ui| logged_out(ui, cx));
        }
        self.poll(cx);
        let Some(profile) = self.profile.get().cloned() else {
            return content(ui, |ui| {
                let Some(why) = self.profile.error().map(ToString::to_string) else {
                    return loading(ui);
                };
                let title = match &self.name {
                    Some(name) => format!("{name}'s profile didn't load"),
                    None => "Your profile didn't load".to_owned(),
                };
                if failed(ui, &title, &why, self.profile.is_loading()) {
                    self.load(cx, true);
                }
            });
        };

        let has_banner = !profile.banner_image.is_empty();
        if has_banner {
            let art = ui.max_rect().with_max_y(ui.max_rect().top() + 400.0);
            backdrop(ui, cx.images, &profile.banner_image, art, 0.8);
        }
        let margin = egui::Margin {
            left: PAGE_MARGIN as i8,
            right: PAGE_MARGIN as i8,
            top: BAR_HEIGHT as i8 + if has_banner { 60 } else { 24 },
            bottom: 60,
        };
        egui::Frame::new().inner_margin(margin).show(ui, |ui| {
            self.head(ui, cx, &profile);
            ui.add_space(22.0);
            let count = |people: fn(&Profile) -> Option<&People>| people(&profile).map(|p| p.count);
            let options = [
                (Tab::Activity, "Activity", None),
                (Tab::Favorites, "Favorites", None),
                (Tab::Following, "Following", count(following)),
                (Tab::Followers, "Followers", count(followers)),
            ];
            tabs(ui, &mut self.tab, &options);
            ui.add_space(18.0);
            match self.tab {
                Tab::Activity => self.activity(ui, cx, &profile),
                Tab::Favorites => favorites(ui, cx, &profile),
                Tab::Following | Tab::Followers => self.people(ui, cx, &profile),
            }
        });
    }
}

fn following(profile: &Profile) -> Option<&People> {
    profile.follows.as_ref().map(|f| &f.following)
}

fn followers(profile: &Profile) -> Option<&People> {
    profile.follows.as_ref().map(|f| &f.followers)
}

fn logged_out(ui: &mut Ui, cx: &mut Cx<'_>) {
    page_title(ui, "Profile");
    let text = "Then you see your profile here, and what the people you follow watch.";
    empty(ui, Icon::UsersRound, "Log in with AniList", text);
    ui.vertical_centered(|ui| {
        if button(ui, Look::Filled, Some(Icon::LogIn), "Log in").clicked() {
            cx.actions.push(Action::LogIn);
        }
    });
}

impl ProfilePage {
    fn head(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, profile: &Profile) {
        const AVATAR: f32 = 112.0;
        let theme = Theme::of(ui.ctx());
        ui.horizontal(|ui| {
            let (avatar, _) = ui.allocate_exact_size(Vec2::splat(AVATAR), Sense::hover());
            ui.painter().rect_filled(avatar, 8.0, theme.surface);
            paint_picture(ui, cx.images, &profile.avatar.large, avatar, 8.0, 1.0);
            ui.add_space(18.0);
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - 260.0).max(120.0));
                ui.add_space(24.0);
                let name = RichText::new(&profile.name).font(theme::bold(38.0));
                ui.add(egui::Label::new(name).truncate());
                let facts = [since(profile.created_at), follows_you(profile)];
                let facts: Vec<String> = facts.into_iter().flatten().collect();
                muted(ui, facts.join(" · "));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.buttons(ui, cx, profile);
            });
        });
        ui.add_space(14.0);
        self.totals(ui, profile);
    }

    fn buttons(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, profile: &Profile) {
        if icon_button(ui, Icon::ExternalLink, "Open on AniList").clicked() {
            open_address(ui, user_address(&profile.name));
        }
        let can_refresh = !self.profile.is_loading();
        let refresh = |ui: &mut Ui| icon_button(ui, Icon::RefreshCw, "Refresh").clicked();
        if ui.add_enabled_ui(can_refresh, refresh).inner {
            self.load(cx, true);
        }
        if profile.is_own {
            return;
        }
        let (look, symbol, label) = if profile.is_following {
            (Look::Word, Icon::UserCheck, "Following")
        } else {
            (Look::Filled, Icon::UserPlus, "Follow")
        };
        ui.add_enabled_ui(self.follow.is_none(), |ui| {
            if button(ui, look, Some(symbol), label).clicked() {
                let id = profile.id;
                self.follow = Some(cx.backend.run(move |b| b.anilist.toggle_follow(id)));
            }
        });
    }

    /// Everything in numbers, on a line.
    fn totals(&mut self, ui: &mut Ui, profile: &Profile) {
        let theme = Theme::of(ui.ctx());
        let anime = &profile.statistics.anime;
        let days = anime.minutes_watched as f64 / 1440.0;
        let days = if days >= 10.0 {
            thousands(days.round() as i64)
        } else {
            format!("{days:.1}")
        };
        let score = match anime.mean_score.round() {
            0.0 => "–".to_owned(),
            score => format!("{score}%"),
        };
        let mut totals = Vec::new();
        let people = [
            (following(profile), "following", Tab::Following),
            (followers(profile), "followers", Tab::Followers),
        ];
        for (people, name, tab) in people {
            if let Some(people) = people {
                let name = match (people.count, tab) {
                    (1, Tab::Followers) => "follower",
                    _ => name,
                };
                totals.push((people_count(people), name, Some(tab)));
            }
        }
        totals.push((thousands(anime.count), "anime", None));
        totals.push((thousands(anime.episodes_watched), "episodes", None));
        totals.push((days, "days watched", None));
        totals.push((score, "mean score", None));
        let chapters = profile.statistics.manga.chapters_read;
        if chapters > 0 {
            totals.push((thousands(chapters), "chapters read", None));
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (index, (number, name, tab)) in totals.into_iter().enumerate() {
                if index > 0 {
                    ui.label(RichText::new("·").color(theme.faint));
                }
                ui.label(RichText::new(number).font(theme::bold(14.0)));
                let name = RichText::new(name).size(14.0).color(theme.muted);
                match tab {
                    Some(tab) => {
                        if link(ui, name) {
                            self.tab = tab;
                        }
                    }
                    None => {
                        ui.label(name);
                    }
                }
            }
        });
    }

    fn activity(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, profile: &Profile) {
        const SIDE: f32 = 320.0;
        const GAP: f32 = 48.0;
        let width = ui.available_width();
        let is_wide = width > 980.0;
        let mut feed = |ui: &mut Ui, cx: &mut Cx<'_>| {
            if !profile.is_own {
                return self.own.show(ui, cx, Feed::Of(profile.id));
            }
            let options = [(false, "People you follow", None), (true, "You", None)];
            tabs(ui, &mut self.shows_own, &options);
            ui.add_space(6.0);
            if self.shows_own {
                self.own.show(ui, cx, Feed::Of(profile.id));
            } else {
                self.following.show(ui, cx, Feed::Following);
            }
        };
        if !is_wide {
            feed(ui, cx);
            ui.add_space(30.0);
            return side::show(ui, cx, profile);
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.vertical(|ui| {
                ui.set_width(width - SIDE - GAP);
                feed(ui, cx);
            });
            ui.add_space(GAP);
            ui.vertical(|ui| {
                ui.set_width(SIDE);
                side::show(ui, cx, profile);
            });
        });
    }

    fn people(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, profile: &Profile) {
        let is_following = self.tab == Tab::Following;
        let people = if is_following {
            following(profile)
        } else {
            followers(profile)
        };
        let Some(people) = people else {
            let title = if is_following {
                "Who they follow didn't load"
            } else {
                "Who follows them didn't load"
            };
            let why = "AniList didn't answer just now.";
            if failed(ui, title, why, self.profile.is_loading()) {
                self.load(cx, true);
            }
            return;
        };
        if people.first.is_empty() {
            let title = if is_following {
                "Not following anyone yet"
            } else {
                "No followers yet"
            };
            return empty(ui, Icon::UsersRound, title, "");
        }
        let height = |width: f32| width + 30.0;
        grid(ui, people.first.len(), 120.0, height, |ui, index, rect| {
            user_tile(ui, cx, &people.first[index], rect);
        });
        let rest = people.count - people.first.len();
        if rest > 0 || people.has_more {
            ui.add_space(18.0);
            let more = match rest {
                0 => "And more on AniList".to_owned(),
                rest => format!("And {} more on AniList", thousands(rest as i64)),
            };
            let theme = Theme::of(ui.ctx());
            if link(ui, RichText::new(more).size(13.0).color(theme.muted)) {
                let list = if is_following {
                    "following"
                } else {
                    "followers"
                };
                open_address(ui, format!("{}/{list}", user_address(&profile.name)));
            }
        }
    }
}

fn since(created_at: i64) -> Option<String> {
    let created = DateTime::from_timestamp(created_at, 0).filter(|_| created_at > 0)?;
    let created = created.with_timezone(&Local);
    Some(format!("On AniList since {}", created.format("%B %Y")))
}

fn follows_you(profile: &Profile) -> Option<String> {
    (!profile.is_own && profile.is_follower).then(|| "Follows you".to_owned())
}

fn people_count(people: &People) -> String {
    let more = if people.has_more { "+" } else { "" };
    format!("{}{more}", thousands(people.count as i64))
}

fn open_address(ui: &Ui, address: String) {
    ui.ctx().open_url(egui::OpenUrl::new_tab(address));
}

fn favorites(ui: &mut Ui, cx: &mut Cx<'_>, profile: &Profile) {
    let favorites = &profile.favourites;
    if favorites.are_empty() {
        let text = if profile.is_own {
            "Add them on AniList."
        } else {
            ""
        };
        return empty(ui, Icon::Heart, "No favorites yet", text);
    }
    let width = cards::poster_width(&cx.settings.ui);
    let hides_adult = cx.settings.ui.hide_adult;
    for (name, media) in [("Anime", &favorites.anime), ("Manga", &favorites.manga)] {
        let media: Vec<_> = media
            .nodes
            .iter()
            .filter(|m| !(hides_adult && m.is_adult))
            .collect();
        if media.is_empty() {
            continue;
        }
        heading(ui, name, None);
        ui.add_space(6.0);
        ui.push_id(name, |ui| {
            grid(
                ui,
                media.len(),
                width,
                cards::poster_height,
                |ui, index, rect| {
                    cards::found_poster(ui, cx, media[index], rect);
                },
            );
        });
        ui.add_space(30.0);
    }
    let characters = &favorites.characters.nodes;
    if characters.is_empty() {
        return;
    }
    heading(ui, "Characters", None);
    ui.add_space(6.0);
    let height = |width: f32| width + 42.0;
    grid(ui, characters.len(), 110.0, height, |ui, index, rect| {
        let character = &characters[index];
        let round = rect.width() / 2.0;
        let id = ("character", character.id);
        if tile(
            ui,
            cx,
            id,
            &character.name.full,
            &character.image.large,
            round,
            rect,
        ) {
            open_address(ui, character_address(character.id));
        }
    });
}

fn user_tile(ui: &mut Ui, cx: &mut Cx<'_>, user: &User, rect: Rect) {
    let id = ("user", user.id);
    if tile(
        ui,
        cx,
        id,
        &user.name,
        &user.avatar.large,
        f32::from(RADIUS),
        rect,
    ) {
        cx.open(Route::Profile(Some(user.name.clone())));
    }
}

/// Someone's picture over their name. Says whether it was clicked.
fn tile(
    ui: &mut Ui,
    cx: &mut Cx<'_>,
    id: (&str, i64),
    name: &str,
    picture: &str,
    round: f32,
    rect: Rect,
) -> bool {
    let theme = Theme::of(ui.ctx());
    let response = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, name));
    let square = Rect::from_min_size(rect.min, Vec2::splat(rect.width()));
    ui.painter().rect_filled(square, round, theme.surface);
    paint_picture(ui, cx.images, picture, square, round, 1.0);
    let is_lit = response.hovered() || response.has_focus();
    let color = if is_lit { theme.text } else { theme.muted };
    let painter = ui.painter();
    let text = fit_text(painter, name, theme::medium(13.0), color, rect.width(), 2);
    let at = square.center_bottom() + vec2(-text.size().x / 2.0, 8.0);
    painter.galley(at, text, color);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
