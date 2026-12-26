//! What people have been up to, the latest first.

use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align, CursorIcon, Label, Layout, Popup, RichText, Role, Sense, Ui, UiBuilder, Vec2,
    WidgetInfo, vec2,
};
use lucide_icons::Icon;

use super::open_address;
use crate::anilist::{
    Activity, ActivityPage, Feed, Likes, MediaKind, activity_address, plain_post,
};
use crate::backend::NoticeKind;
use crate::jobs::{Fetch, Task};
use crate::ui::cx::{Cx, Route};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Look, button, empty, failed, link, loading, menu_item, paint_icon, paint_picture,
};
use crate::util::Result;
use crate::util::format::{ago, count};

/// From how many characters on a post is cut off.
const LONG: usize = 400;

/// One of them, and what was done with it here.
struct Item {
    activity: Activity,
    /// A post's words.
    text: String,
    is_expanded: bool,
    /// AniList's answer to a like, and how the likes were before it.
    liking: Option<(Task<Result<Likes>>, Likes)>,
}

pub struct FeedView {
    /// They're of several people: each says whose it is.
    has_names: bool,
    page: u32,
    more: Fetch<Arc<ActivityPage>>,
    items: Vec<Item>,
}

impl FeedView {
    pub fn new(has_names: bool) -> Self {
        Self {
            has_names,
            page: 0,
            more: Fetch::default(),
            items: Vec::new(),
        }
    }

    fn load(&mut self, cx: &Cx<'_>, feed: Feed, page: u32) {
        let hides_adult = cx.settings.ui.hide_adult;
        self.more.start(
            cx.backend
                .run(move |b| b.anilist.activity(feed, page, hides_adult)),
        );
    }

    fn poll(&mut self, cx: &Cx<'_>, feed: Feed) {
        if self.more.is_idle() {
            self.load(cx, feed, 1);
        }
        if self.more.poll()
            && self.more.error().is_none()
            && let Some(page) = self.more.get()
        {
            self.page += 1;
            let known = |id| self.items.iter().any(|item| item.activity.id == id);
            // Something new since the page before moves them on.
            let new = page.items.iter().filter(|a| !known(a.id));
            let new: Vec<Item> = new.cloned().map(Item::new).collect();
            self.items.extend(new);
        }
        for item in &mut self.items {
            item.poll(cx);
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, feed: Feed) {
        self.poll(cx, feed);
        if self.items.is_empty() {
            if self.more.is_loading() && self.more.error().is_none() {
                return loading(ui);
            }
            if let Some(why) = self.more.error().map(ToString::to_string) {
                let title = "The activity didn't load";
                if failed(ui, title, &why, self.more.is_loading()) {
                    self.load(cx, feed, 1);
                }
                return;
            }
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        for item in &mut self.items {
            item.show(ui, cx, self.has_names);
        }
        let has_more = self.more.get().is_some_and(|page| page.has_more);
        if self.items.is_empty() && !has_more {
            let text = if self.has_names {
                "Follow people on AniList to see what they watch."
            } else {
                ""
            };
            return empty(ui, Icon::UsersRound, "Nothing here yet", text);
        }
        if has_more {
            ui.add_space(14.0);
            let is_loading = self.more.is_loading();
            let label = match (is_loading, self.more.error()) {
                (true, _) => "Loading",
                (false, Some(_)) => "That didn't load. Try again",
                (false, None) => "Show more",
            };
            let show = |ui: &mut Ui| button(ui, Look::Word, None, label).clicked();
            let clicked = ui
                .vertical_centered(|ui| ui.add_enabled_ui(!is_loading, show).inner)
                .inner;
            if clicked {
                self.load(cx, feed, self.page + 1);
            }
        }
    }
}

impl Item {
    fn new(activity: Activity) -> Self {
        Self {
            text: plain_post(&activity.text),
            activity,
            is_expanded: false,
            liking: None,
        }
    }

    fn poll(&mut self, cx: &Cx<'_>) {
        let Some((task, before)) = &self.liking else {
            return;
        };
        let Some(answer) = task.take() else {
            return;
        };
        let likes = answer.unwrap_or_else(|e| {
            cx.backend.notify(NoticeKind::Error, e.to_string());
            *before
        });
        self.set_likes(likes);
        self.liking = None;
    }

    fn set_likes(&mut self, likes: Likes) {
        self.activity.is_liked = likes.is_liked;
        self.activity.like_count = likes.like_count;
    }

    /// At once here, and put back if AniList says no.
    fn like(&mut self, cx: &Cx<'_>) {
        if self.liking.is_some() {
            return;
        }
        let Activity {
            id,
            is_liked,
            like_count,
            ..
        } = self.activity;
        let before = Likes {
            like_count,
            is_liked,
        };
        let task = cx.backend.run(move |b| b.anilist.toggle_like(id));
        self.liking = Some((task, before));
        self.set_likes(Likes {
            is_liked: !is_liked,
            like_count: if is_liked {
                like_count.saturating_sub(1)
            } else {
                like_count + 1
            },
        });
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, has_name: bool) {
        let theme = Theme::of(ui.ctx());
        let builder = UiBuilder::new()
            .id_salt(self.activity.id)
            .sense(Sense::click());
        let row = ui.scope_builder(builder, |ui| {
            ui.add_space(12.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                self.picture(ui, cx, has_name);
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - 76.0).max(100.0));
                    self.words(ui, cx, has_name);
                });
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    self.heart(ui, cx);
                });
            });
            ui.add_space(12.0);
        });
        let rect = row.response.rect;
        ui.painter()
            .hline(rect.x_range(), rect.bottom(), theme.line());
        Popup::context_menu(&row.response).show(|ui| self.menu(ui, cx, has_name));
    }

    /// The anime's cover, or whose post it is.
    fn picture(&self, ui: &mut Ui, cx: &mut Cx<'_>, has_name: bool) {
        let theme = Theme::of(ui.ctx());
        let user = &self.activity.user;
        let (size, picture, round, label) = match &self.activity.media {
            Some(media) => {
                let label = cx.title(media).to_owned();
                (vec2(44.0, 64.0), media.cover(), 4.0, label)
            }
            None => (
                Vec2::splat(44.0),
                &*user.avatar.large,
                22.0,
                user.name.clone(),
            ),
        };
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Link, true, &label));
        ui.painter().rect_filled(rect, round, theme.surface);
        if self.activity.media.is_none() && !has_name {
            let center = rect.center();
            paint_icon(
                ui.painter(),
                center,
                Icon::MessageSquareText,
                18.0,
                theme.muted,
            );
            return;
        }
        paint_picture(ui, cx.images, picture, rect, round, 1.0);
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.open(cx);
        }
    }

    fn open(&self, cx: &mut Cx<'_>) {
        match &self.activity.media {
            Some(media) => cx.open_media(media),
            None => cx.open(Route::Profile(Some(self.activity.user.name.clone()))),
        }
    }

    fn words(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, has_name: bool) {
        let theme = Theme::of(ui.ctx());
        ui.spacing_mut().item_spacing.y = 4.0;
        if let Some(media) = &self.activity.media {
            let mut job = LayoutJob::default();
            let what = format!("{} ", sentence(&self.activity));
            let format = TextFormat::simple(theme::sans(14.0), theme.muted);
            job.append(&what, 0.0, format);
            let format = TextFormat::simple(theme::medium(14.0), theme.text);
            job.append(cx.title(media), 0.0, format);
            job.wrap.max_rows = 2;
            let words = ui.add(Label::new(job).sense(Sense::click()));
            if words.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.open(cx);
            }
        } else {
            let format = TextFormat::simple(theme::sans(14.0), theme.text);
            let mut job = LayoutJob::single_section(self.text.clone(), format);
            if !self.is_expanded {
                job.wrap = TextWrapping {
                    max_rows: 6,
                    ..job.wrap
                };
            }
            ui.add(Label::new(job));
            let label = if self.is_expanded {
                "Show less"
            } else {
                "Read more"
            };
            let word = RichText::new(label).size(13.0).color(theme.muted);
            if self.text.chars().count() > LONG && link(ui, word) {
                self.is_expanded = !self.is_expanded;
            }
        }
        // Who, when, and the replies, which are on AniList.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let faint = |text: &str| RichText::new(text).size(12.5).color(theme.faint);
            if has_name {
                let user = &self.activity.user;
                if self.activity.media.is_some() {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                    ui.painter().rect_filled(rect, 8.0, theme.surface);
                    paint_picture(ui, cx.images, &user.avatar.large, rect, 8.0, 1.0);
                }
                if link(ui, faint(&user.name).color(theme.muted)) {
                    cx.open(Route::Profile(Some(user.name.clone())));
                }
                ui.label(faint("·"));
            }
            ui.label(faint(&ago(self.activity.created_at)));
            if self.activity.reply_count > 0 {
                ui.label(faint("·"));
                let replies = match self.activity.reply_count {
                    1 => "1 reply".to_owned(),
                    n => format!("{n} replies"),
                };
                if link(ui, faint(&replies)) {
                    open_address(ui, activity_address(self.activity.id));
                }
            }
        });
    }

    fn heart(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        let theme = Theme::of(ui.ctx());
        let (rect, response) = ui.allocate_exact_size(vec2(58.0, 34.0), Sense::click());
        let is_liked = self.activity.is_liked;
        let label = self.like_label();
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, is_liked, label));
        let color = if is_liked {
            theme.accent
        } else if response.hovered() || response.has_focus() {
            theme.text
        } else {
            theme.faint
        };
        let painter = ui.painter();
        let at = rect.left_center() + vec2(14.0, 0.0);
        paint_icon(painter, at, Icon::Heart, 16.0, color);
        if self.activity.like_count > 0 {
            let text = self.activity.like_count.to_string();
            let at = at + vec2(14.0, 0.0);
            painter.text(
                at,
                egui::Align2::LEFT_CENTER,
                text,
                theme::sans(13.0),
                color,
            );
        }
        let response = response.on_hover_cursor(CursorIcon::PointingHand);
        let likes = count(self.activity.like_count, "like");
        if response
            .on_hover_text(format!("{label} · {likes}"))
            .clicked()
        {
            self.like(cx);
        }
    }

    fn like_label(&self) -> &'static str {
        if self.activity.is_liked {
            "Unlike"
        } else {
            "Like"
        }
    }

    fn menu(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, has_name: bool) {
        if menu_item(ui, Icon::Heart, self.like_label()) {
            self.like(cx);
        }
        if let Some(media) = &self.activity.media {
            let label = match media.kind() {
                MediaKind::Anime => "Anime page",
                MediaKind::Manga => "Manga page",
            };
            if menu_item(ui, Icon::Info, label) {
                cx.open_media(media);
            }
        }
        let name = &self.activity.user.name;
        if has_name && menu_item(ui, Icon::User, &format!("{name}'s profile")) {
            cx.open(Route::Profile(Some(name.clone())));
        }
        if menu_item(ui, Icon::ExternalLink, "View on AniList") {
            open_address(ui, activity_address(self.activity.id));
        }
    }
}

/// "Watched episode 5 of", "Completed", "Plans to watch": as AniList says it.
fn sentence(activity: &Activity) -> String {
    let status = activity.status.trim();
    let mut letters = status.chars();
    let first = letters.next().map(|c| c.to_uppercase().to_string());
    let status = first.unwrap_or_default() + letters.as_str();
    if activity.progress.is_empty() {
        status
    } else {
        format!("{status} {} of", activity.progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_was_done() {
        let mut activity = Activity {
            status: "watched episode".into(),
            progress: "3 - 5".into(),
            ..Activity::default()
        };
        assert_eq!(sentence(&activity), "Watched episode 3 - 5 of");
        (activity.status, activity.progress) = ("completed".into(), String::new());
        assert_eq!(sentence(&activity), "Completed");
    }
}
