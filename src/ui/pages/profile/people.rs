//! Who someone follows, and who follows them.

use egui::{
    Color32, CursorIcon, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
    vec2,
};
use lucide_icons::Icon;

use super::{ProfilePage, Tab, followers, following, open_address};
use crate::anilist::{Profile, User, user_address};
use crate::ui::cx::{Cx, Route};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    empty, failed, grid, low_row, paint_in_line, paint_picture, words_in_row,
};
use crate::util::format::thousands;

/// How high a line with a name is.
pub const NAME: f32 = 19.5;
/// Between a picture and its name.
pub const BELOW: f32 = 8.0;

impl ProfilePage {
    pub fn people(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, profile: &Profile) {
        const EDGE: f32 = 4.0;
        let is_following = self.tab == Tab::Following;
        let people = if is_following {
            following(profile)
        } else {
            followers(profile)
        };
        let Some(people) = people else {
            let name = &profile.name;
            let what = match (is_following, profile.is_own) {
                (true, true) => "who you follow".to_owned(),
                (true, false) => format!("who {name} follows"),
                (false, true) => "your followers".to_owned(),
                (false, false) => format!("{name}'s followers"),
            };
            let why = "AniList didn't answer just now.";
            let title = format!("Couldn't load {what}");
            if failed(ui, &title, why, self.profile.is_loading()) {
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
        let height = |width: f32| width + BELOW + NAME;
        grid(ui, people.first.len(), 120.0, height, |ui, index, rect| {
            user_tile(ui, cx, &people.first[index], rect.shrink(EDGE));
        });
        let rest = people.count - people.first.len();
        if rest == 0 && !people.has_more {
            return;
        }
        ui.add_space(24.0);
        let more = match rest {
            _ if people.has_more => "And more".to_owned(),
            rest => format!("And {} more", thousands(rest as i64)),
        };
        let theme = Theme::of(ui.ctx());
        low_row(ui, 20.0, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let mut say =
                |text: &str, color| words_in_row(ui, text, theme::sans(14.0), color, 20.0);
            say(&format!("{more} "), theme.muted);
            let color = theme.text.gamma_multiply(0.85);
            let link = say("on AniList", color).interact(Sense::click());
            say(".", theme.muted);
            let link = link.on_hover_cursor(CursorIcon::PointingHand);
            if link.hovered() {
                let y = link.rect.bottom() - 1.0;
                let line = Stroke::new(1.0, color);
                ui.painter().hline(link.rect.x_range(), y, line);
            }
            if link.clicked() {
                let list = if is_following {
                    "following"
                } else {
                    "followers"
                };
                open_address(ui, format!("{}/{list}", user_address(&profile.name)));
            }
        });
    }
}

fn user_tile(ui: &mut Ui, cx: &mut Cx<'_>, user: &User, rect: Rect) {
    const CORNERS: f32 = 12.0;
    const LIFT: f32 = 2.0;
    let response = tile_link(ui, ("user", user.id), &user.name, rect);
    let lift = ui.ctx().animate_bool(response.id, response.hovered());
    let square = Rect::from_min_size(rect.min, Vec2::splat(rect.width()));
    picture(
        ui,
        cx,
        &user.avatar.large,
        square.translate(vec2(0.0, -LIFT * lift)),
        CORNERS,
    );
    let theme = Theme::of(ui.ctx());
    let font = theme::medium(13.0);
    let painter = ui.painter();
    let text = painter.layout_no_wrap(user.name.clone(), font.clone(), theme.text);
    let left = (square.width() - text.size().x).max(0.0) / 2.0;
    let at = square.left_bottom() + vec2(left, BELOW);
    let width = square.width();
    paint_in_line(painter, at, NAME, &user.name, font, theme.text, width);
    if response.clicked() {
        cx.open(Route::Profile(Some(user.name.clone())));
    }
}

/// What makes someone's picture and name something to click on.
pub fn tile_link(ui: &Ui, id: (&str, i64), name: &str, rect: Rect) -> Response {
    let response = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, name));
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Someone's picture with a pale ring around it.
pub fn picture(ui: &Ui, cx: &mut Cx<'_>, url: &str, rect: Rect, corners: f32) {
    let painter = ui.painter();
    painter.rect_filled(rect, corners, Theme::of(ui.ctx()).surface);
    paint_picture(ui, cx.images, url, rect, corners, 1.0);
    let ring = Stroke::new(1.0, Color32::WHITE.gamma_multiply(0.1));
    painter.rect_stroke(rect, corners, ring, StrokeKind::Outside);
}
