//! What people have been up to, the latest first.

use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat};
use egui::{
    Color32, CursorIcon, Galley, Id, Pos2, Rect, Role, Sense, Stroke, Ui, Vec2, WidgetInfo, pos2,
    vec2,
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
    Button, Look, Size, context_menu, empty, failed, inside, line_shift, menu_item, paint_icon,
    paint_in_line, paint_picture, paint_solid, paint_waiting,
};
use crate::util::Result;
use crate::util::format::ago;

/// What an entry says, laid out.
struct Words {
    galley: Arc<Galley>,
    /// How high each line is.
    line: f32,
    /// There's a word below it to see all of it, or less.
    is_long: bool,
}

impl Words {
    /// The line below with who it was, and how far below it is.
    const FACTS: f32 = 20.0;
    const ABOVE_FACTS: f32 = 2.0;

    /// How high the lines are together, in parts of a point too.
    fn lines(&self) -> f32 {
        self.galley.rows.len() as f32 * self.line
    }

    fn height(&self) -> f32 {
        let more = if self.is_long { 32.0 } else { 0.0 };
        self.lines() + more + Self::ABOVE_FACTS + Self::FACTS
    }
}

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
                return places(ui);
            }
            if let Some(why) = self.more.error().map(ToString::to_string) {
                let title = "Couldn't load the activity";
                if failed(ui, title, &why, self.more.is_loading()) {
                    self.load(cx, feed, 1);
                }
                return;
            }
        }
        for item in &mut self.items {
            item.show(ui, cx, self.has_names);
        }
        let has_more = self.more.get().is_some_and(|page| page.has_more);
        if self.items.is_empty() && !has_more {
            let text = if self.has_names {
                "Follow people on AniList."
            } else {
                ""
            };
            return empty(ui, Icon::UsersRound, "Nothing here yet", text);
        }
        if has_more {
            ui.add_space(12.0);
            let is_loading = self.more.is_loading();
            let label = if !is_loading && self.more.error().is_some() {
                "Couldn't load more. Try again"
            } else {
                "Show more"
            };
            let more = Button::new(label).loading(is_loading);
            let is_clicked = ui.vertical_centered(|ui| more.show(ui).clicked()).inner;
            if is_clicked {
                self.load(cx, feed, self.page + 1);
            }
        }
    }
}

/// Where the first ones will be.
fn places(ui: &mut Ui) {
    for _ in 0..5 {
        let size = vec2(ui.available_width(), 72.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        paint_waiting(ui, rect, 8.0);
        ui.add_space(8.0);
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
        const EDGE: f32 = 12.0;
        const BESIDE: f32 = 14.0;
        let theme = Theme::of(ui.ctx());
        let id = ui.scope_id().with(self.activity.id);
        let picture = match self.activity.media {
            Some(_) => vec2(44.0, 64.0),
            None => Vec2::splat(44.0),
        };
        let likes = self.likes(ui);
        let heart = likes.as_ref().map_or(0.0, |likes| likes.size().x + 6.0) + 36.0;
        let available = ui.available_width();
        let width = available - picture.x - heart - 2.0 * BESIDE;
        let words = self.words(ui, cx, id, width);
        let height = picture.y.max(words.height()) + 2.0 * EDGE;
        let size = vec2(available, height + 1.0);
        let (rect, row) = ui.allocate_exact_size(size, Sense::click());
        if !ui.is_rect_visible(rect) {
            return;
        }
        let line = rect.bottom() - 0.5;
        ui.painter().hline(rect.x_range(), line, theme.line());
        let middle = rect.top() + height / 2.0;

        // A cover is in the middle, someone's picture beside a post's start.
        let top = match self.activity.media {
            Some(_) => middle - picture.y / 2.0,
            None => rect.top() + EDGE,
        };
        let place = Rect::from_min_size(pos2(rect.left(), top), picture);
        self.picture(ui, cx, id, place, has_name);
        let at = pos2(place.right() + BESIDE, middle - words.height() / 2.0);
        let place = Rect::from_min_size(at, vec2(width, words.height()));
        self.show_words(ui, cx, id, place, words, has_name);
        let at = pos2(rect.right() - heart, middle - 18.0);
        let heart = Rect::from_min_size(at, vec2(heart, 36.0));
        self.heart(ui, cx, id, heart, likes);
        // What's in it opens the same menu.
        let parts = ["picture", "words", "name", "replies", "heart"];
        let parts = parts.map(|part| ui.ctx().read_response(id.with(part)));
        let row = parts
            .into_iter()
            .flatten()
            .fold(row, |row, part| row | part);
        context_menu(&row).show(|ui| self.menu(ui, cx, has_name));
    }

    /// The anime's cover, or whose post it is.
    fn picture(&self, ui: &mut Ui, cx: &mut Cx<'_>, id: Id, rect: Rect, has_name: bool) {
        let theme = Theme::of(ui.ctx());
        let user = &self.activity.user;
        let (picture, corners, label) = match &self.activity.media {
            Some(media) => (media.cover(), 8.0, cx.title(media).to_owned()),
            None => (&*user.avatar.large, 22.0, user.name.clone()),
        };
        if self.activity.media.is_none() && !has_name {
            let painter = ui.painter();
            painter.circle_filled(rect.center(), corners, theme.ink(0.06));
            let symbol = Icon::MessageSquareText;
            paint_icon(painter, rect.center(), symbol, 18.0, theme.muted);
            return;
        }
        let response = ui.interact(rect, id.with("picture"), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Link, true, &label));
        ui.painter().rect_filled(rect, corners, theme.surface);
        paint_picture(ui, cx.images, picture, rect, corners, 1.0);
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            match &self.activity.media {
                Some(media) => cx.open_media(media),
                None => cx.open(Route::Profile(Some(user.name.clone()))),
            }
        }
    }

    /// What was done, or the post, laid out in `width`.
    fn words(&self, ui: &Ui, cx: &Cx<'_>, id: Id, width: f32) -> Words {
        const POST_LINES: usize = 6;
        let theme = Theme::of(ui.ctx());
        let pale = theme.text.gamma_multiply(0.85);
        let format = |font, color, line| TextFormat {
            line_height: Some(line),
            ..TextFormat::simple(font, color)
        };
        let mut job = LayoutJob::default();
        job.wrap.max_width = width;
        let (line, is_long) = if let Some(media) = &self.activity.media {
            let line = 22.0;
            let what = format!("{} ", self.activity.sentence());
            job.append(&what, 0.0, format(theme::sans(16.0), pale, line));
            let title = ui.ctx().read_response(id.with("words"));
            let mut format = format(theme::medium(16.0), theme.text, line);
            if title.is_some_and(|title| title.hovered()) {
                format.underline = Stroke::new(1.0, theme.text);
            }
            job.append(cx.title(media), 0.0, format);
            job.wrap.max_rows = 2;
            (line, false)
        } else {
            let line = 14.5 * 1.625;
            job.append(&self.text, 0.0, format(theme::sans(14.5), pale, line));
            if !self.is_expanded {
                job.wrap.max_rows = POST_LINES;
            }
            (line, self.text.chars().count() > LONG)
        };
        Words {
            galley: ui.painter().layout_job(job),
            line,
            is_long,
        }
    }

    /// Shows them from the corner of `place` on, as wide as it is, and who
    /// it was below them.
    fn show_words(
        &mut self,
        ui: &mut Ui,
        cx: &mut Cx<'_>,
        id: Id,
        place: Rect,
        words: Words,
        has_name: bool,
    ) {
        const MORE: f32 = 28.0;
        let theme = Theme::of(ui.ctx());
        let mut at = place.min;
        let down = line_shift(&words.galley, words.line);
        let size = words.galley.size();
        let galley = Arc::clone(&words.galley);
        ui.painter()
            .galley(at + vec2(0.0, down), galley, theme.text);
        if let Some(media) = &self.activity.media {
            let rect = Rect::from_min_size(at, size);
            let link = ui.interact(rect, id.with("words"), Sense::click());
            if link.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                cx.open_media(media);
            }
        }
        at.y += words.lines();
        if words.is_long {
            let label = if self.is_expanded {
                "Show less"
            } else {
                "Read more"
            };
            // Its words start where the others do.
            let start = at + vec2(-12.0, 2.0);
            let rect = Rect::from_min_size(start, vec2(place.width(), 32.0));
            let more = Button::new(label).look(Look::Quiet).size(Size::Small);
            let is_clicked = inside(ui, id.with("more"), rect, |ui| more.show(ui).clicked());
            self.is_expanded ^= is_clicked;
            at.y += 4.0 + MORE;
        }
        at.y += Words::ABOVE_FACTS;
        self.facts(ui, cx, id, place.with_min_y(at.y), has_name);
    }

    /// Who, when, and the replies, which are on AniList.
    fn facts(&self, ui: &mut Ui, cx: &mut Cx<'_>, id: Id, place: Rect, has_name: bool) {
        const GAP: f32 = 6.0;
        const FACE: f32 = 16.0;
        let theme = Theme::of(ui.ctx());
        let mut at = place.min;
        let say = |ui: &Ui, at: &mut Pos2, text: &str, color, link: Option<&str>| {
            let font = theme::sans(14.0);
            let width = place.right() - at.x;
            let painter = ui.painter();
            let id = id.with(link.unwrap_or_default());
            let before = link.and_then(|_| ui.ctx().read_response(id));
            let is_lit = before.is_some_and(|before| before.hovered());
            let color = if is_lit { theme.text } else { color };
            let rect = paint_in_line(painter, *at, Words::FACTS, text, font, color, width);
            at.x = rect.right() + GAP;
            if is_lit {
                let line = Stroke::new(1.0, color);
                painter.hline(rect.x_range(), rect.bottom() - 2.0, line);
            }
            link.is_some_and(|_| {
                let link = ui.interact(rect, id, Sense::click());
                link.widget_info(|| WidgetInfo::labeled(Role::Link, true, text));
                link.on_hover_cursor(CursorIcon::PointingHand).clicked()
            })
        };
        if has_name {
            let user = &self.activity.user;
            if self.activity.media.is_some() {
                let face = Rect::from_min_size(at + vec2(0.0, 2.0), Vec2::splat(FACE));
                ui.painter()
                    .circle_filled(face.center(), FACE / 2.0, theme.surface);
                paint_picture(ui, cx.images, &user.avatar.large, face, FACE / 2.0, 1.0);
                at.x += FACE + GAP;
            }
            if say(ui, &mut at, &user.name, theme.muted, Some("name")) {
                cx.open(Route::Profile(Some(user.name.clone())));
            }
            say(ui, &mut at, "·", theme.faint, None);
        }
        let when = ago(self.activity.created_at);
        say(ui, &mut at, &when, theme.muted, None);
        if self.activity.reply_count > 0 {
            say(ui, &mut at, "·", theme.faint, None);
            let replies = match self.activity.reply_count {
                1 => "1 reply".to_owned(),
                n => format!("{n} replies"),
            };
            if say(ui, &mut at, &replies, theme.muted, Some("replies")) {
                open_address(ui, activity_address(self.activity.id));
            }
        }
    }

    /// How many like it, if someone does.
    fn likes(&self, ui: &Ui) -> Option<Arc<Galley>> {
        let count = self.activity.like_count;
        let lay_out = |text| {
            let font = theme::sans(13.0);
            ui.painter()
                .layout_no_wrap(text, font, Color32::PLACEHOLDER)
        };
        (count > 0).then(|| lay_out(count.to_string()))
    }

    fn heart(&mut self, ui: &Ui, cx: &Cx<'_>, id: Id, rect: Rect, likes: Option<Arc<Galley>>) {
        const EDGE: f32 = 10.0;
        const ICON: f32 = 16.0;
        let theme = Theme::of(ui.ctx());
        let response = ui.interact(rect, id.with("heart"), Sense::click());
        let is_liked = self.activity.is_liked;
        let label = self.like_label();
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, is_liked, label));
        let hover = ui.ctx().animate_bool(response.id, response.hovered());
        let painter = ui.painter();
        painter.rect_filled(rect, rect.height() / 2.0, theme.ink(0.07 * hover));
        let (color, paint) = if is_liked {
            (theme.text, paint_solid as fn(&_, _, _, _, _))
        } else {
            (theme.muted, paint_icon as fn(&_, _, _, _, _))
        };
        let at = rect.left_center() + vec2(EDGE + ICON / 2.0, 0.0);
        paint(painter, at, Icon::Heart, ICON, color);
        if let Some(likes) = likes {
            let at = rect.left_center() + vec2(EDGE + ICON + 6.0, -likes.size().y / 2.0);
            painter.galley(at, likes, color);
        }
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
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
