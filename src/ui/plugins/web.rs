//! A plugin's own web page: what a browser draws of it, and the mouse and
//! keys that go there.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

use egui::epaint::RectShape;
use egui::{
    Color32, ColorImage, CursorIcon, Event, EventFilter, Key, Modifiers, PointerButton, Pos2, Rect,
    Response, Sense, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, pos2,
};

use crate::extensions::Reach;
use crate::extensions::browser::{self, Looks, Mouse, News, Page, Pressed};
use crate::extensions::plugins::Message;
use crate::ui::theme::{RADIUS, Theme, rgb};
use crate::ui::widgets::{inside, muted};
use crate::util::Result;

/// What's behind plugins' pages where the theme is light: they're made for
/// Seanime, which is always dark.
const DARK: Color32 = rgb(0x12_12_12);

/// How long two clicks may be apart to be one double click.
const DOUBLE_CLICK: f64 = 0.35;
/// How often its size changes at most, while the window's does.
const RESIZE: f64 = 0.15;

/// What a page is like.
#[derive(Clone, Copy)]
pub struct Shape {
    pub size: Vec2,
    /// It's a plugin's, that it talks to; or else only something to look at,
    /// on white.
    pub runs_scripts: bool,
    /// It scrolls before the page around it does.
    pub is_alone: bool,
}

/// One that's shown.
pub struct Web {
    page: Result<Page>,
    news: Receiver<News>,
    html: Arc<str>,
    looks: Looks,
    /// When it last got other looks.
    changed_at: f64,
    texture: Option<TextureHandle>,
    mouse: Option<[f32; 2]>,
    /// When it was last pressed, and how often in a row.
    clicks: (f64, u32),
    is_pressed: bool,
    /// It was drawn since that was last asked.
    pub is_seen: bool,
}

impl Web {
    fn open(ui: &Ui, html: &str, looks: Looks, runs_scripts: bool, reach: &Reach) -> Self {
        let (tell, news) = mpsc::channel();
        let window = ui.ctx().clone();
        let html: Arc<str> = html.into();
        let tell = move |news| {
            let _ = tell.send(news);
            window.request_repaint();
        };
        let page = Page::open(Arc::clone(&html), looks, runs_scripts, reach.clone(), tell);
        Self {
            page,
            news,
            html,
            looks,
            changed_at: 0.0,
            texture: None,
            mouse: None,
            clicks: (0.0, 0),
            is_pressed: false,
            is_seen: true,
        }
    }

    pub fn send(&self, message: Message) {
        if let Ok(page) = &self.page {
            page.send(message.name, message.payload);
        }
    }

    /// Shows a page in `web`, which it opens in if there's none. Gives what
    /// came of it.
    pub fn show(
        web: &mut Option<Self>,
        ui: &mut Ui,
        html: &str,
        shape: Shape,
        reach: &Reach,
    ) -> Vec<News> {
        if !browser::is_installed() {
            muted(ui, browser::NEEDED);
            return Vec::new();
        }
        let theme = Theme::of(ui.ctx());
        let (rect, response) = ui.allocate_exact_size(shape.size, Sense::click_and_drag());
        let ground = if shape.runs_scripts && theme.is_light {
            DARK
        } else if shape.runs_scripts {
            theme.background
        } else {
            Color32::WHITE
        };
        let looks = Looks {
            size: [rect.width(), rect.height()].map(|n| n.round().max(1.0) as u32),
            scale: ui.pixels_per_point(),
            ground: [ground.r(), ground.g(), ground.b()],
        };
        let web = web.get_or_insert_with(|| Self::open(ui, html, looks, shape.runs_scripts, reach));
        web.is_seen = true;
        web.update(ui, html, looks);
        web.paint(ui, rect);
        ui.painter()
            .rect_stroke(rect, RADIUS, theme.line(), StrokeKind::Inside);
        web.pass_on(ui, &response, shape.is_alone);
        web.news.try_iter().collect()
    }

    fn update(&mut self, ui: &Ui, html: &str, looks: Looks) {
        let Ok(page) = &self.page else { return };
        if *self.html != *html {
            self.html = html.into();
            page.load(Arc::clone(&self.html));
        }
        let now = ui.input(|i| i.time);
        if self.looks == looks {
            return;
        }
        if now - self.changed_at < RESIZE {
            let left = std::time::Duration::from_secs_f64(RESIZE);
            return ui.ctx().request_repaint_after(left);
        }
        self.looks = looks;
        self.changed_at = now;
        page.show(looks);
    }

    fn paint(&mut self, ui: &mut Ui, rect: Rect) {
        let failure = match &self.page {
            Ok(page) => page.failure(),
            Err(e) => Some(e.0.clone()),
        };
        if let Some(failure) = failure {
            let place = rect.shrink(16.0);
            inside(ui, "failure", place, |ui| muted(ui, failure));
            return;
        }
        if let Some(picture) = self.page.as_ref().ok().and_then(Page::picture) {
            let size = [picture.width() as usize, picture.height() as usize];
            let picture = ColorImage::from_rgb(size, &picture.into_rgb8());
            let look = TextureOptions::LINEAR;
            match &mut self.texture {
                Some(texture) => texture.set(picture, look),
                None => self.texture = Some(ui.load_texture("plugin page", picture, look)),
            }
        }
        match &self.texture {
            Some(texture) => {
                let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                let shape = RectShape::filled(rect, RADIUS, Color32::WHITE);
                ui.painter().add(shape.with_texture(texture.id(), all));
            }
            None => {
                let middle = Rect::from_center_size(rect.center(), Vec2::splat(22.0));
                ui.place(middle, egui::Spinner::new());
            }
        }
    }

    fn pass_on(&mut self, ui: &Ui, response: &Response, is_alone: bool) {
        let Ok(page) = &self.page else { return };
        let (events, now) = ui.input(|i| (i.events.clone(), i.time));
        let within = |at: Pos2| (at - response.rect.min).into();
        let is_under = response.contains_pointer();
        if let Some(at) = ui.input(|i| i.pointer.latest_pos())
            && (is_under || self.is_pressed)
            && self.mouse != Some(within(at))
        {
            self.mouse = Some(within(at));
            page.move_to(within(at));
        }
        for event in &events {
            let Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                ..
            } = *event
            else {
                continue;
            };
            if pressed && is_under {
                let (last, count) = self.clicks;
                let count = if now - last < DOUBLE_CLICK {
                    count + 1
                } else {
                    1
                };
                self.clicks = (now, count);
                self.is_pressed = true;
                response.request_focus();
                page.mouse(within(pos), Mouse::Down { count });
            } else if !pressed && self.is_pressed {
                self.is_pressed = false;
                let count = self.clicks.1;
                page.mouse(within(pos), Mouse::Up { count });
            }
        }
        if is_under {
            self.scroll(ui, response, is_alone);
            if page.is_on_link() {
                ui.set_cursor_icon(CursorIcon::PointingHand);
            }
        }
        if response.has_focus() {
            let all = EventFilter {
                tab: true,
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: false,
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(response.id, all));
            for event in events {
                type_in(page, event);
            }
        }
    }

    /// Only the page scrolls then, not what's around it.
    fn scroll(&self, ui: &Ui, response: &Response, is_alone: bool) {
        let (Ok(page), Some(at)) = (&self.page, self.mouse) else {
            return;
        };
        if is_alone || response.has_focus() {
            let by = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta));
            if by != Vec2::ZERO {
                page.mouse(at, Mouse::Scroll([-by.x, -by.y]));
            }
        }
    }
}

fn type_in(page: &Page, event: Event) {
    match event {
        Event::Text(text) | Event::Paste(text) => page.write(text),
        Event::Ime(egui::ImeEvent::Commit(text)) => page.write(text),
        Event::Copy => page.copy(false),
        Event::Cut => page.copy(true),
        Event::Key {
            key,
            pressed,
            modifiers,
            ..
        } => {
            if let Some((name, code, number)) = known_as(key, modifiers.shift) {
                page.key(Pressed {
                    is_down: pressed,
                    key: name,
                    code,
                    number,
                    held: held(modifiers),
                });
            }
        }
        _ => {}
    }
}

fn held(modifiers: Modifiers) -> u8 {
    let bits = [
        (modifiers.alt, 1),
        (modifiers.ctrl, 2),
        (modifiers.mac_cmd, 4),
        (modifiers.shift, 8),
    ];
    bits.iter().filter(|(is, _)| *is).map(|(_, bit)| bit).sum()
}

/// What web pages call a key, where it is, and its number.
fn known_as(key: Key, is_shifted: bool) -> Option<(String, String, u32)> {
    let same = |name: &str, number| Some((name.to_owned(), name.to_owned(), number));
    match key {
        Key::Backspace => return same("Backspace", 8),
        Key::Tab => return same("Tab", 9),
        Key::Enter => return same("Enter", 13),
        Key::Escape => return same("Escape", 27),
        Key::Space => return Some((" ".to_owned(), "Space".to_owned(), 32)),
        Key::PageUp => return same("PageUp", 33),
        Key::PageDown => return same("PageDown", 34),
        Key::End => return same("End", 35),
        Key::Home => return same("Home", 36),
        Key::ArrowLeft => return same("ArrowLeft", 37),
        Key::ArrowUp => return same("ArrowUp", 38),
        Key::ArrowRight => return same("ArrowRight", 39),
        Key::ArrowDown => return same("ArrowDown", 40),
        Key::Delete => return same("Delete", 46),
        _ => {}
    }
    let name = key.symbol_or_name();
    let mut chars = name.chars();
    match (chars.next()?, chars.next()) {
        (letter @ 'A'..='Z', None) => {
            let typed = if is_shifted {
                letter
            } else {
                letter.to_ascii_lowercase()
            };
            Some((typed.to_string(), format!("Key{letter}"), letter.into()))
        }
        (digit @ '0'..='9', None) => {
            Some((digit.to_string(), format!("Digit{digit}"), digit.into()))
        }
        ('F', Some('1'..='9')) => {
            let number: u32 = name[1..].parse().ok()?;
            same(name, 111 + number)
        }
        // What the others type comes as text.
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_keys_as_browsers_do() {
        let known = |key, is_shifted| known_as(key, is_shifted).unwrap();
        assert_eq!(known(Key::A, false), ("a".into(), "KeyA".into(), 65));
        assert_eq!(known(Key::A, true).0, "A");
        assert_eq!(known(Key::Num7, false), ("7".into(), "Digit7".into(), 55));
        assert_eq!(known(Key::F5, false), ("F5".into(), "F5".into(), 116));
        assert_eq!(known(Key::ArrowUp, false).2, 38);
        assert_eq!(known_as(Key::Comma, false), None);
    }
}
