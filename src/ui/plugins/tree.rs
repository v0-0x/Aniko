//! Drawing what a plugin's tray holds, with the app's own widgets, and telling
//! the plugin what's done with them.

mod fields;

use egui::text::LayoutJob;
use egui::{
    Align, Color32, CursorIcon, FontId, Frame, Id, Layout, Rect, Response, ScrollArea, Sense,
    Shape as Drawing, Stroke, StrokeKind, Ui, Vec2, vec2,
};
use serde_json::{Value, json};

use super::web::Shape;
use crate::extensions::plugins::{
    ButtonLook, ButtonSize, Event, FieldKind, Intent, Length, Node, Part, Place, Plugin, Style,
};
use crate::images::extension_url;
use crate::ui::cx::Cx;
use crate::ui::theme::{self, Theme, rgb};
use crate::ui::widgets::{
    self, Hint, Look, Size, dialog, dialog_buttons, dialog_note, line_shift, menu, menu_item,
    menu_label, menu_line, paint_picture, small_popover, words,
};

/// What takes the rest of a row has at least this width.
const LEAST_WIDTH: f32 = 40.0;
const HTML_HEIGHT: f32 = 320.0;

/// Draws what's in the tray of that id.
pub fn show(ui: &mut Ui, cx: &mut Cx<'_>, plugin: &Plugin, tray: &str, node: &Node) {
    let mut tree = Tree {
        plugin,
        tabs: Vec::new(),
    };
    let id = Id::unique(("plugin", &plugin.id, tray));
    tree.node(ui, cx, node, id);
}

struct Tree<'a> {
    plugin: &'a Plugin,
    /// Those around what's drawn now, and which of them is open.
    tabs: Vec<(Id, String)>,
}

impl Tree<'_> {
    fn tell(&self, handler: &str, payload: Value) {
        if !handler.is_empty() {
            self.plugin.send(&Event::Handler {
                name: handler.to_owned(),
                payload,
            });
        }
    }

    fn node(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, node: &Node, id: Id) {
        let style = &node.style;
        if style.is_hidden {
            return;
        }
        if style.space_above > 0.0 && ui.layout().is_vertical() {
            ui.add_space(style.space_above);
        }
        let has_own_shape = matches!(node.part, Part::Button { .. } | Part::Picture { .. });
        if has_own_shape || !has_box(style) {
            return self.part(ui, cx, node, id);
        }

        let theme = Theme::of(ui.ctx());
        let radius = style.radius.unwrap_or(f32::from(theme::RADIUS)).min(100.0);
        let mut frame = Frame::new()
            .inner_margin(style.padding)
            .corner_radius(radius);
        frame.fill = style.background.map_or(Color32::TRANSPARENT, color);
        if style.has_border {
            frame.stroke = theme.line();
        }
        let width = width(ui, style).map(|width| (width - 2.0 * style.padding).max(0.0));
        let behind = ui.painter().add(Drawing::Noop);
        let shown = frame.show(ui, |ui| {
            if let Some(width) = width {
                ui.set_width(width);
            }
            if let Some(height) = style.height {
                ui.set_min_height((height - 2.0 * style.padding).max(0.0));
            }
            match style.max_height {
                Some(height) => {
                    let area = ScrollArea::vertical().id_salt(id).max_height(height);
                    let area = area.auto_shrink([width.is_none(), true]);
                    area.show(ui, |ui| self.part(ui, cx, node, id));
                }
                None => self.part(ui, cx, node, id),
            }
        });
        if let Some(url) = &style.picture {
            let rect = shown.response.rect;
            if let Some(picture) = picture_shape(ui, cx, url, rect, radius) {
                ui.painter().set(behind, picture);
            }
        }
    }

    fn part(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, node: &Node, id: Id) {
        let style = &node.style;
        match &node.part {
            Part::Group { is_row, gap, items } => {
                let gap = style.gap.unwrap_or(*gap);
                if style.is_row.unwrap_or(*is_row) {
                    self.row(ui, cx, items, gap, style.place, id);
                } else {
                    let align = match style.place {
                        Place::Center => Align::Center,
                        Place::End => Align::Max,
                        Place::Start | Place::Between => Align::Min,
                    };
                    ui.with_layout(Layout::top_down(align), |ui| {
                        self.each(ui, cx, items, gap, id);
                    });
                }
            }
            Part::Text(text) => drop(show_text(ui, text, style)),
            Part::Button { .. } => drop(self.button(ui, cx, node)),
            Part::Link {
                items,
                url,
                click,
                is_underlined,
            } => {
                let link = self.trigger(ui, cx, items, id);
                if *is_underlined {
                    let strength = if link.hovered() { 1.0 } else { 0.4 };
                    let color = Theme::of(ui.ctx()).text.gamma_multiply(strength);
                    // Below its only line, or the last one.
                    let rect = link.rect;
                    let below = if rect.height() < 40.0 {
                        rect.center().y + 10.0
                    } else {
                        rect.bottom()
                    };
                    let (sides, y) = (rect.x_range(), below - 0.5);
                    ui.painter().hline(sides, y, Stroke::new(1.0, color));
                }
                if link.hint(url).clicked() {
                    self.tell(click, json!({}));
                    super::open_url(ui.ctx(), url);
                }
            }
            Part::Picture {
                url,
                text,
                width,
                height,
            } => show_picture(ui, cx, url, text, (*width, *height), style),
            Part::Badge(text, intent) => show_badge(ui, text, *intent),
            Part::Alert {
                title,
                text,
                intent,
            } => show_alert(ui, title, text, *intent),
            Part::Tooltip(item, text) => {
                let shown = ui.scope(|ui| self.node(ui, cx, item, id.with("item")));
                shown.response.hint(text);
            }
            Part::Field(field) => self.field(ui, field, style, id),
            Part::Modal { .. } => self.modal(ui, cx, &node.part, id),
            Part::Popover {
                trigger,
                items,
                is_menu,
            } => {
                let trigger = self.trigger(ui, cx, trigger, id);
                let id = id.with("popover");
                if *is_menu {
                    menu(&trigger).show(|ui| self.each(ui, cx, items, 0.0, id));
                    return;
                }
                small_popover(&trigger).show(|ui| {
                    ui.set_max_width(360.0);
                    self.column(ui, cx, items, 8.0, id);
                });
            }
            Part::MenuItem {
                item,
                is_disabled,
                click,
            } => {
                let label = said(item);
                if ui
                    .add_enabled_ui(!is_disabled, |ui| menu_item(ui, None, &label))
                    .inner
                {
                    self.tell(click, json!({}));
                }
            }
            Part::MenuLabel(text) => menu_label(ui, text),
            Part::Separator => menu_line(ui),
            Part::Tabs { first, items } => {
                let open = ui.data(|d| d.get_temp(id)).unwrap_or_else(|| first.clone());
                self.tabs.push((id, open));
                self.column(ui, cx, items, 12.0, id);
                self.tabs.pop();
            }
            Part::Tab { value, item } => {
                let around = self.tabs.last();
                let is_open = around.is_some_and(|(_, open)| open == value);
                let label = said(item);
                let look = if is_open { Look::Chosen } else { Look::Quiet };
                let tab = widgets::Button::new(&label).look(look).size(Size::Small);
                if tab.show(ui).clicked()
                    && let Some((tabs, _)) = around
                {
                    ui.data_mut(|d| d.insert_temp(*tabs, value.clone()));
                }
            }
            Part::TabContent { value, items } => {
                if self.tabs.last().is_some_and(|(_, open)| open == value) {
                    self.column(ui, cx, items, 8.0, id);
                }
            }
            Part::Html(html) => {
                let shape = Shape {
                    size: vec2(ui.available_width(), style.height.unwrap_or(HTML_HEIGHT)),
                    runs_scripts: false,
                    is_alone: true,
                };
                let key = id.short_debug_format();
                let page = ui.scope(|ui| cx.plugins.web(ui, self.plugin, &key, html, shape));
                let line = Theme::of(ui.ctx()).line();
                let rect = page.response.rect;
                ui.painter()
                    .rect_stroke(rect, 10.0, line, StrokeKind::Outside);
            }
        }
    }

    // --- things with others in them ------------------------------------------------------

    fn column(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, items: &[Node], gap: f32, id: Id) {
        ui.vertical(|ui| self.each(ui, cx, items, gap, id));
    }

    /// One below the other.
    fn each(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, items: &[Node], gap: f32, id: Id) {
        ui.spacing_mut().item_spacing.y = gap;
        for (index, item) in items.iter().enumerate() {
            self.node(ui, cx, item, id.with(index));
        }
    }

    fn row(
        &mut self,
        ui: &mut Ui,
        cx: &mut Cx<'_>,
        items: &[Node],
        gap: f32,
        place: Place,
        id: Id,
    ) {
        let grows = |item: &Node| {
            item.style.is_growing || matches!(item.style.width, Some(Length::Share(_)))
        };
        // Those that are lower are in its middle.
        let height = items.iter().map(least_height).fold(0.0, f32::max);
        if place == Place::Start && !items.iter().any(grows) {
            ui.spacing_mut().interact_size.y = height;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(gap);
                for (index, item) in items.iter().enumerate() {
                    self.in_row(ui, cx, item, id.with(index));
                }
            });
            return;
        }
        ui.spacing_mut().interact_size.y = height;
        self.filled_row(ui, cx, items, gap, place, id);
    }

    /// Something in a row, which goes to the next line if it doesn't fit.
    fn in_row(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, item: &Node, id: Id) {
        let is_words = match &item.part {
            Part::Text(_) | Part::Button { .. } | Part::Badge(..) => true,
            Part::Link { items, .. } => {
                matches!(&items[..], [item] if matches!(item.part, Part::Text(_)))
            }
            _ => false,
        };
        if is_words {
            return self.node(ui, cx, item, id);
        }
        // How wide it is, is known once it was drawn.
        let known = id.with("width");
        let width: Option<f32> = ui.data(|d| d.get_temp(known));
        if width.is_some_and(|width| width > ui.available_size_before_wrap().x + 1.0) {
            ui.end_row();
        }
        let shown = ui.scope(|ui| self.node(ui, cx, item, id));
        ui.data_mut(|d| d.insert_temp(known, shown.response.rect.width()));
    }

    /// A row that takes all the width there is: what grows takes what the
    /// others leave.
    fn filled_row(
        &mut self,
        ui: &mut Ui,
        cx: &mut Cx<'_>,
        items: &[Node],
        gap: f32,
        place: Place,
        id: Id,
    ) {
        // How wide each is with all the room it wants, while it says the same.
        let known = id.with("widths");
        let said = Id::unique(said(items));
        let widths = ui
            .data(|d| d.get_temp::<(Id, Vec<f32>)>(known))
            .filter(|(of, widths)| *of == said && widths.len() == items.len())
            .map(|(_, widths)| widths);
        let all = ui.available_width();
        let growing = items.iter().filter(|item| item.style.is_growing).count() as f32;
        let room = all - gap * items.len().saturating_sub(1) as f32;
        let limit = widths.as_ref().map_or(f32::INFINITY, |widths| {
            widest(widths, room - growing * LEAST_WIDTH)
        });
        let taken = widths.iter().flatten().map(|width| width.min(limit));
        let left = (room - taken.sum::<f32>()).max(0.0);
        let mut measured = Vec::new();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let mut space = match place {
                Place::Center if growing == 0.0 => left / 2.0,
                Place::End if growing == 0.0 => left,
                _ => 0.0,
            };
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    space += gap;
                    if place == Place::Between && growing == 0.0 {
                        space += left / (items.len() - 1) as f32;
                    }
                }
                ui.add_space(space);
                space = 0.0;
                let before = widths.as_ref().map(|widths| widths[index]);
                let shown = ui.scope(|ui| {
                    if item.style.is_growing {
                        ui.set_width((left / growing).max(LEAST_WIDTH));
                    } else {
                        ui.set_max_width(limit.min(all));
                    }
                    self.node(ui, cx, item, id.with(index));
                });
                measured.push(match before {
                    _ if item.style.is_growing => 0.0,
                    Some(before) if before > limit => before,
                    _ => shown.response.rect.width(),
                });
            }
        });
        let is_same = widths.is_some_and(|widths| {
            let mut both = widths.iter().zip(&measured);
            both.all(|(before, now)| (before - now).abs() <= 0.5)
        });
        if !is_same {
            ui.data_mut(|d| d.insert_temp(known, (said, measured)));
            ui.ctx().request_discard("how wide a plugin's row is");
        }
    }

    /// Something that can be pressed as a whole, whatever is in it.
    fn trigger(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, items: &[Node], id: Id) -> Response {
        let click = Sense::click();
        match items {
            [item] if matches!(item.part, Part::Button { .. }) => return self.button(ui, cx, item),
            [
                Node {
                    part: Part::Text(text),
                    style,
                },
            ] => {
                let pressed = show_text(ui, text, style).interact(click);
                return pressed.on_hover_cursor(CursorIcon::PointingHand);
            }
            _ => {}
        }
        let shown = ui.scope(|ui| {
            for (index, item) in items.iter().enumerate() {
                self.node(ui, cx, item, id.with(index));
            }
        });
        let pressed = ui.interact(shown.response.rect, id.with("press"), click);
        pressed.on_hover_cursor(CursorIcon::PointingHand)
    }

    fn button(&self, ui: &mut Ui, cx: &mut Cx<'_>, node: &Node) -> Response {
        let (is_free, click) = match &node.part {
            Part::Button {
                is_disabled, click, ..
            } => (!is_disabled, click.as_str()),
            _ => (false, ""),
        };
        let shown = ui.add_enabled_ui(is_free, |ui| show_button(ui, cx, node));
        if shown.inner.clicked() {
            self.tell(click, json!({}));
        }
        shown.inner
    }

    fn modal(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, part: &Part, id: Id) {
        let Part::Modal {
            trigger,
            title,
            text,
            items,
            footer,
            is_open,
            change,
        } = part
        else {
            return;
        };
        // Whether it's open here, and what the plugin said the last time.
        let known = id.with("open");
        let (mut open, theirs) = ui
            .data(|d| d.get_temp(known))
            .unwrap_or((*is_open, *is_open));
        if theirs != *is_open {
            open = *is_open;
        }
        let before = open;
        open |= self.trigger(ui, cx, trigger, id).clicked();
        if open {
            let name = id.short_debug_format();
            let shown = dialog(ui.ctx(), &name, title, 510.0, |ui| {
                if !text.is_empty() {
                    dialog_note(ui, text);
                }
                self.column(ui, cx, items, 12.0, id.with("items"));
                if !footer.is_empty() {
                    dialog_buttons(ui, |ui| {
                        // From the right.
                        for (index, item) in footer.iter().enumerate().rev() {
                            self.node(ui, cx, item, id.with(("footer", index)));
                        }
                    });
                }
            });
            open = !shown.should_close();
        }
        if open != before {
            self.tell(change, json!({ "open": open }));
        }
        ui.data_mut(|d| d.insert_temp(known, (open, *is_open)));
    }
}

// --- things on their own --------------------------------------------------------------------

/// Whether there's something around it.
fn has_box(style: &Style) -> bool {
    style.background.is_some()
        || style.picture.is_some()
        || style.has_border
        || style.padding > 0.0
        || style.width.is_some()
        || style.height.is_some()
        || style.max_height.is_some()
}

fn width(ui: &Ui, style: &Style) -> Option<f32> {
    let all = ui.available_width();
    Some(match style.width? {
        Length::Points(width) => width.min(all),
        Length::Share(share) => all * share,
    })
}

fn color([r, g, b, a]: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// What something in a row takes at least.
fn least_height(item: &Node) -> f32 {
    let highest = |items: &[Node]| items.iter().map(least_height).fold(0.0, f32::max);
    if let Some(height) = item.style.height {
        return height;
    }
    match &item.part {
        Part::Text(_) => line_height(&item.style),
        Part::Badge(..) => 20.0,
        Part::Button { size, .. } => measures(*size).1[0],
        Part::Field(field) if matches!(field.kind, FieldKind::Checkbox | FieldKind::Switch) => 20.0,
        Part::Tooltip(item, _) => least_height(item),
        Part::Link { items, .. }
        | Part::Modal { trigger: items, .. }
        | Part::Popover { trigger: items, .. } => highest(items),
        _ => 0.0,
    }
}

/// All that's written in some components.
fn said(items: &[Node]) -> String {
    let words = items.iter().map(|item| match &item.part {
        Part::Text(text) | Part::Badge(text, _) | Part::Button { label: text, .. } => text.clone(),
        Part::Group { items, .. } | Part::Link { items, .. } => said(items),
        Part::Tooltip(item, _) => said(std::slice::from_ref(item)),
        _ => String::new(),
    });
    let words: Vec<_> = words.filter(|words| !words.is_empty()).collect();
    words.join(" ")
}

fn line_height(style: &Style) -> f32 {
    let lines = if style.is_airy { 1.625 } else { 20.0 / 14.0 };
    style.size.unwrap_or(14.0) * lines
}

fn show_text(ui: &mut Ui, text: &str, style: &Style) -> Response {
    let theme = Theme::of(ui.ctx());
    let size = style.size.unwrap_or(14.0);
    let font = if style.is_bold {
        theme::medium(size)
    } else {
        theme::sans(size)
    };
    let plain = if style.is_muted {
        theme.muted
    } else {
        theme.text
    };
    let color = style.color.map_or(plain, color);
    let align = match style.place {
        Place::Center => Align::Center,
        Place::End => Align::Max,
        Place::Start | Place::Between if ui.layout().is_horizontal() => {
            return words_in_row(ui, text, font, color, line_height(style));
        }
        Place::Start | Place::Between => {
            return words(ui, text, font, color, line_height(style));
        }
    };
    ui.with_layout(Layout::top_down(align), |ui| {
        words(ui, text, font, color, line_height(style))
    })
    .inner
}

/// A button's size here, with its height, the room beside its words and how
/// large they are.
fn measures(size: ButtonSize) -> (Size, [f32; 3]) {
    match size {
        ButtonSize::Small => (Size::Tiny, [28.0, 10.0, 12.0]),
        ButtonSize::Usual => (Size::Small, [32.0, 12.0, 13.0]),
        ButtonSize::Large => (Size::Usual, [36.0, 16.0, 13.0]),
    }
}

fn show_button(ui: &mut Ui, cx: &mut Cx<'_>, node: &Node) -> Response {
    let Part::Button {
        label,
        intent,
        look,
        size,
        is_loading,
        ..
    } = &node.part
    else {
        return ui.response();
    };
    let style = &node.style;
    let (size, [least, beside, letters]) = measures(*size);
    let has_look = style.background.is_some()
        || style.picture.is_some()
        || style.color.is_some()
        || style.width.is_some()
        || style.height.is_some()
        || style.has_border
        || *intent == Intent::Good;
    if !has_look || *is_loading {
        let look = match look {
            _ if *intent == Intent::Bad => Look::Danger,
            ButtonLook::Filled => Look::Filled,
            ButtonLook::White => Look::OnArt,
            ButtonLook::Word => Look::Word,
            ButtonLook::Quiet => Look::Quiet,
        };
        let button = widgets::Button::new(label).look(look).size(size);
        return button.loading(*is_loading).show(ui);
    }

    let theme = Theme::of(ui.ctx());
    let text_color = match (style.color, style.background) {
        (Some(ink), _) => color(ink),
        (None, Some(ground)) if ground[3] > 128 => Theme::on(color(ground)),
        _ if *intent == Intent::Good => theme.good(),
        _ => theme.text.gamma_multiply(0.85),
    };
    let font = theme::medium(style.size.unwrap_or(letters));
    let text = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, text_color);
    let natural = text.size().x + 2.0 * beside;
    let height = style.height.unwrap_or(least).max(text.size().y);
    let size = vec2(width(ui, style).unwrap_or(natural), height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let radius = style.radius.unwrap_or(f32::from(theme::RADIUS));
    let ground = style.background.map_or(theme.ink(0.08 * hover), |ground| {
        color(ground).gamma_multiply(1.0 - 0.15 * hover)
    });
    let painter = ui.painter();
    painter.rect_filled(rect, radius, ground);
    if let Some(url) = &style.picture {
        paint_picture(ui, cx.images, &extension_url(url), rect, radius as u8, 1.0);
    }
    if style.has_border || response.has_focus() {
        let line = Stroke::new(1.0, theme.ink(if response.has_focus() { 0.8 } else { 0.2 }));
        painter.rect_stroke(rect, radius, line, StrokeKind::Inside);
    }
    painter.galley(rect.center() - text.size() / 2.0, text, text_color);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

fn show_picture(
    ui: &mut Ui,
    cx: &mut Cx<'_>,
    url: &str,
    text: &str,
    (width_given, height_given): (Option<f32>, Option<f32>),
    style: &Style,
) {
    let all = ui.available_width();
    let wide = width(ui, style).or(width_given).map(|width| width.min(all));
    let high = style.height.or(height_given);
    let address = extension_url(url);
    let known = cx.images.get(ui.ctx(), &address, wide.unwrap_or(all));
    let size = known.map_or(vec2(1.0, 1.0), |(texture, _)| texture.resolution_vec2());
    let ratio = size.y / size.x.max(1.0);
    let size = match (wide, high) {
        (Some(wide), Some(high)) => vec2(wide, high),
        (Some(wide), None) => vec2(wide, wide * ratio),
        (None, Some(high)) => vec2((high / ratio.max(0.01)).min(all), high),
        (None, None) => size * (all / size.x.max(1.0)).min(1.0),
    };
    let (rect, response) = ui.allocate_exact_size(size.min(vec2(all, 1200.0)), Sense::hover());
    let radius = style.radius.unwrap_or(8.0) as u8;
    paint_picture(ui, cx.images, &address, rect, radius, 1.0);
    if !text.is_empty() {
        response.hint(text);
    }
}

/// A word in the color of what it means.
fn show_badge(ui: &mut Ui, text: &str, intent: Intent) {
    let theme = Theme::of(ui.ctx());
    let color = match intent {
        Intent::Plain => theme.muted,
        Intent::Primary => theme.accent_word(),
        Intent::Good => theme.good(),
        Intent::Warning => theme.warning(),
        Intent::Bad => theme.bad(),
        Intent::Info => theme.info(),
    };
    let font = theme::medium(12.0);
    if ui.layout().is_horizontal() {
        words_in_row(ui, text, font, color, 20.0);
    } else {
        words(ui, text, font, color, 20.0);
    }
}

/// Words in a row, which stay together: all of them go to the next line if
/// they don't fit.
fn words_in_row(ui: &mut Ui, text: &str, font: FontId, color: Color32, height: f32) -> Response {
    let mut job = LayoutJob::simple(text.to_owned(), font, color, ui.max_rect().width());
    for section in &mut job.sections {
        section.format.line_height = Some(height);
    }
    let galley = ui.painter().layout_job(job);
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), text));
    let at = rect.min + vec2(0.0, line_shift(&galley, height));
    ui.painter().galley(at, galley, color);
    response
}

/// What's said, with a line around it in the color of what it means.
fn show_alert(ui: &mut Ui, title: &str, text: &str, intent: Intent) {
    let theme = Theme::of(ui.ctx());
    let line = match intent {
        Intent::Good => 0x34_d3_99,
        Intent::Warning => 0xfb_bf_24,
        Intent::Bad => 0xfb_71_85,
        Intent::Plain | Intent::Primary | Intent::Info => 0x38_bd_f8,
    };
    let frame = Frame::new()
        .inner_margin(egui::Margin::symmetric(16, 12))
        .stroke(Stroke::new(1.0, rgb(line).gamma_multiply(0.45)))
        .corner_radius(10);
    frame.show(ui, |ui| {
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.0;
            if !title.is_empty() {
                words(ui, title, theme::bold(14.0), theme.text, 20.0);
            }
            if !text.is_empty() {
                words(ui, text, theme::sans(14.0), theme.muted, 20.0);
            }
        });
    });
}

/// The picture behind something, once it's there.
fn picture_shape(ui: &Ui, cx: &mut Cx<'_>, url: &str, rect: Rect, radius: f32) -> Option<Drawing> {
    let address = extension_url(url);
    let (texture, arrived) = cx.images.get(ui.ctx(), &address, rect.width())?;
    let size = texture.resolution_vec2();
    let scale = (rect.width() / size.x).max(rect.height() / size.y);
    let part = Rect::from_center_size(egui::pos2(0.5, 0.5), rect.size() / (size * scale));
    let shape =
        egui::epaint::RectShape::filled(rect, radius, Color32::WHITE.gamma_multiply(arrived));
    Some(shape.with_texture(texture.id(), part).into())
}

/// How wide things may be so that all of them fit: the widest give way.
fn widest(widths: &[f32], room: f32) -> f32 {
    let mut sorted = widths.to_vec();
    sorted.sort_by(f32::total_cmp);
    let mut left = room.max(0.0);
    for (index, width) in sorted.iter().enumerate() {
        let share = left / (sorted.len() - index) as f32;
        if *width > share {
            return share.max(LEAST_WIDTH);
        }
        left -= width;
    }
    f32::INFINITY
}

#[cfg(test)]
mod tests {
    use super::widest;

    #[test]
    fn the_widest_give_way() {
        assert_eq!(widest(&[50.0, 60.0], 200.0), f32::INFINITY);
        assert_eq!(widest(&[50.0, 400.0], 200.0), 150.0);
        assert_eq!(widest(&[300.0, 50.0, 400.0], 250.0), 100.0);
        assert_eq!(widest(&[], 200.0), f32::INFINITY);
    }
}
