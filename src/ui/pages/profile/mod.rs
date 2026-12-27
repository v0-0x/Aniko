//! Someone's page on AniList: what they've watched in numbers, what they and
//! those they follow are up to, their favorites, and who follows whom.

mod favorites;
mod feed;
mod head;
mod people;
mod side;

use std::sync::Arc;

use egui::{Margin, Rect, Sense, Ui, vec2};
use lucide_icons::Icon;

use self::feed::FeedView;
use super::content;
use crate::anilist::{Feed, People, Profile};
use crate::backend::NoticeKind;
use crate::jobs::{Fetch, Task};
use crate::ui::cx::{Action, Cx, Page};
use crate::ui::widgets::{
    BAR_HEIGHT, Look, backdrop, button, chips, empty, failed, page_margin, page_title,
    paint_waiting, tabs,
};
use crate::util::Result;

/// How high the art behind the top is.
const ART: f32 = 384.0;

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
                    return places(ui);
                };
                let title = match &self.name {
                    Some(name) => format!("Couldn't load {name}'s profile"),
                    None => "Couldn't load your profile".to_owned(),
                };
                if failed(ui, &title, &why, self.profile.is_loading()) {
                    self.load(cx, true);
                }
            });
        };

        let has_banner = !profile.banner_image.is_empty();
        if has_banner {
            let art = ui.max_rect().with_max_y(ui.max_rect().top() + ART);
            backdrop(ui, cx.images, &profile.banner_image, art, 1.0);
        }
        let above = if has_banner { 64.0 } else { 32.0 };
        let margin = Margin {
            left: page_margin(ui.ctx()) as i8,
            right: page_margin(ui.ctx()) as i8,
            top: 0,
            bottom: 96,
        };
        egui::Frame::new().inner_margin(margin).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(BAR_HEIGHT + above);
            self.head(ui, cx, &profile);
            ui.add_space(32.0);
            let count = |people: fn(&Profile) -> Option<&People>| people(&profile).map(|p| p.count);
            let options = [
                (Tab::Activity, "Activity", None),
                (Tab::Favorites, "Favorites", None),
                (Tab::Following, "Following", count(following)),
                (Tab::Followers, "Followers", count(followers)),
            ];
            tabs(ui, &mut self.tab, &options);
            ui.add_space(33.0);
            match self.tab {
                Tab::Activity => self.activity(ui, cx, &profile),
                Tab::Favorites => favorites::show(ui, cx, &profile),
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
    ui.spacing_mut().item_spacing.y = 0.0;
    page_title(ui, "Profile");
    ui.add_space(26.0);
    empty(ui, Icon::UsersRound, "Log in with AniList", "");
    ui.vertical_centered(|ui| {
        if button(ui, Look::Filled, Some(Icon::LogIn), "Log in").clicked() {
            cx.actions.push(Action::LogIn);
        }
    });
}

/// Where its parts will be.
fn places(ui: &mut Ui) {
    ui.add_space(64.0);
    ui.spacing_mut().item_spacing.y = 32.0;
    for (height, corners) in [(160.0, 14.0), (40.0, 8.0), (256.0, 8.0)] {
        let size = vec2(ui.available_width(), height);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        paint_waiting(ui, rect, corners);
    }
}

impl ProfilePage {
    fn activity(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, profile: &Profile) {
        const SIDE: f32 = 320.0;
        const GAP: f32 = 32.0;
        let place = ui.available_rect_before_wrap();
        if ui.ctx().content_rect().width() < 1280.0 {
            self.feed(ui, cx, profile);
            ui.add_space(GAP);
            return side::show(ui, cx, profile);
        }
        let start = place.with_max_x(place.right() - SIDE - GAP);
        let start = column(ui, "feed", start, |ui| self.feed(ui, cx, profile));
        let end = place.with_min_x(place.right() - SIDE);
        let end = column(ui, "side", end, |ui| side::show(ui, cx, profile));
        ui.advance_cursor_after_rect(start.union(end));
    }

    fn feed(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, profile: &Profile) {
        if !profile.is_own {
            return self.own.show(ui, cx, Feed::Of(profile.id));
        }
        let options = [(false, "People you follow", None), (true, "You", None)];
        chips(ui, &mut self.shows_own, &options);
        ui.add_space(20.0);
        if self.shows_own {
            self.own.show(ui, cx, Feed::Of(profile.id));
        } else {
            self.following.show(ui, cx, Feed::Following);
        }
    }
}

/// Things below each other in a part of the page. Gives what they take.
fn column(ui: &mut Ui, name: &str, place: Rect, add: impl FnOnce(&mut Ui)) -> Rect {
    let builder = egui::UiBuilder::new().id_salt(name).max_rect(place);
    let mut column = ui.new_child(builder);
    add(&mut column);
    column.min_rect()
}

fn open_address(ui: &Ui, address: String) {
    ui.ctx().open_url(egui::OpenUrl::new_tab(address));
}
