//! Who it is: their picture and name, since when, and everything in numbers.

use chrono::{DateTime, Local};
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Color32, CursorIcon, Layout, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, vec2,
};
use lucide_icons::Icon;

use super::{ProfilePage, Tab, followers, following, open_address};
use crate::anilist::{People, Profile, user_address};
use crate::ui::cx::Cx;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{Button, Look, line_shift, paint_in_line, paint_picture, words_in_row};
use crate::util::format::thousands;

const AVATAR: f32 = 112.0;

impl ProfilePage {
    pub fn head(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, profile: &Profile) {
        let theme = Theme::of(ui.ctx());
        let white = on_art(theme);
        let size = vec2(ui.available_width(), AVATAR);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let avatar = rect.with_max_x(rect.left() + AVATAR);
        ui.painter().rect_filled(avatar, 12.0, theme.surface);
        paint_picture(ui, cx.images, &profile.avatar.large, avatar, 12.0, 1.0);
        let ring = Stroke::new(1.0, Color32::WHITE.gamma_multiply(0.1));
        ui.painter()
            .rect_stroke(avatar, 12.0, ring, StrokeKind::Outside);

        let layout = Layout::right_to_left(Align::Center);
        let builder = egui::UiBuilder::new().max_rect(rect).layout(layout);
        let mut buttons = ui.new_child(builder);
        buttons.spacing_mut().item_spacing.x = 8.0;
        self.buttons(&mut buttons, cx, profile);

        const NAME: f32 = 50.0;
        const FACTS: f32 = 20.0;
        let facts = [since(profile.created_at), follows_you(profile)];
        let facts: Vec<String> = facts.into_iter().flatten().collect();
        let below = if facts.is_empty() { 0.0 } else { 4.0 + FACTS };
        let mut at = avatar.right_top() + vec2(24.0, (AVATAR - NAME - below) / 2.0);
        let width = buttons.min_rect().left() - 20.0 - at.x;
        let painter = ui.painter();
        let font = theme::bold(40.0);
        paint_in_line(painter, at, NAME, &profile.name, font, white, width);
        at.y += NAME + 4.0;
        let (facts, font) = (facts.join(" · "), theme::sans(14.0));
        let color = white.gamma_multiply(0.55);
        paint_in_line(painter, at, FACTS, &facts, font, color, width);
        ui.add_space(20.0);
        self.totals(ui, profile);
    }

    fn buttons(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, profile: &Profile) {
        let site = Button::icon(Icon::ExternalLink, "Open on AniList").look(Look::Word);
        if site.show(ui).clicked() {
            open_address(ui, user_address(&profile.name));
        }
        let refresh = Button::icon(Icon::RefreshCw, "Refresh").look(Look::Word);
        let is_loading = self.profile.is_loading();
        if refresh.loading(is_loading).show(ui).clicked() {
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
        let follow = Button::new(label).look(look).with(symbol);
        if follow.loading(self.follow.is_some()).show(ui).clicked() {
            let id = profile.id;
            self.follow = Some(cx.backend.run(move |b| b.anilist.toggle_follow(id)));
        }
    }

    /// Everything in numbers, on a line.
    fn totals(&mut self, ui: &mut Ui, profile: &Profile) {
        const HEIGHT: f32 = 20.0;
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
                let name = match (people.count, people.has_more, tab) {
                    (1, false, Tab::Followers) => "follower",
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

        let white = on_art(Theme::of(ui.ctx()));
        ui.spacing_mut().interact_size.y = HEIGHT;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
            for (index, (number, name, tab)) in totals.into_iter().enumerate() {
                if index > 0 {
                    let color = white.gamma_multiply(0.25);
                    words_in_row(ui, "·", theme::sans(14.0), color, HEIGHT);
                }
                let id = ui.scope_id().with(name);
                let before = tab.and_then(|_| ui.ctx().read_response(id));
                let is_lit = before.is_some_and(|before| before.hovered());
                let strength = if is_lit { 1.0 } else { 0.7 };
                let mut job = LayoutJob::default();
                let mut add = |text: &str, font, strength| {
                    let format = TextFormat {
                        line_height: Some(HEIGHT),
                        ..TextFormat::simple(font, white.gamma_multiply(strength))
                    };
                    job.append(text, 0.0, format);
                };
                add(&number, theme::bold(14.0), 1.0);
                add(&format!(" {name}"), theme::sans(14.0), strength);
                let galley = ui.painter().layout_job(job);
                let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
                let at = rect.min + vec2(0.0, line_shift(&galley, HEIGHT));
                ui.painter().galley(at, galley, white);
                let Some(tab) = tab else {
                    continue;
                };
                let link = ui.interact(rect.expand2(vec2(4.0, 0.0)), id, Sense::click());
                link.widget_info(|| WidgetInfo::labeled(Role::Link, true, name));
                if link.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    self.tab = tab;
                }
            }
        });
    }
}

/// White, or what's as strong on a light page: its art fades to white.
fn on_art(theme: Theme) -> Color32 {
    if theme.is_light {
        theme.text
    } else {
        Color32::WHITE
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
