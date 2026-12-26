//! Drawing what a plugin's tray holds, with Sabiko's own widgets, and telling
//! the plugin what's done with them.

use egui::{
    Align, Color32, ComboBox, CursorIcon, Frame, Id, Label, Layout, Popup, PopupCloseBehavior,
    Rect, Response, RichText, ScrollArea, Sense, Shape as Drawing, Stroke, Ui, UiBuilder, Vec2,
    vec2,
};
use lucide_icons::Icon;
use serde_json::{Value, json};

use super::web::Shape;
use crate::extensions::plugins::{
    Choice, Event, Field, FieldKind, Intent, Length, Node, Part, Place, Plugin, Style, is_true,
    plain,
};
use crate::images::extension_url;
use crate::ui::cx::Cx;
use crate::ui::theme::{self, BAD, Theme, rgb};
use crate::ui::widgets::{
    Look, button, check_box, choices, dialog, menu_item, menu_label, muted, paint_picture, switch,
    tab, text_area, text_field,
};

/// How long after the last key a text is told to the plugin, in seconds.
const PAUSE: f64 = 0.25;
/// What takes the rest of a row has at least this width.
const LEAST_WIDTH: f32 = 40.0;
/// How wide fields are next to other things.
const FIELD_WIDTH: f32 = 180.0;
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
            Part::Text(text) => show_text(ui, text, style),
            Part::Button {
                label,
                intent,
                is_disabled,
                is_loading,
                click,
            } => {
                let is_free = !is_disabled && !is_loading;
                let pressed = ui.add_enabled_ui(is_free, |ui| {
                    show_button(ui, cx, label, *intent, *is_loading, style).clicked()
                });
                if pressed.inner {
                    self.tell(click, json!({}));
                }
            }
            Part::Link { items, url, click } => {
                let link = self.trigger(ui, cx, items, id);
                if link.on_hover_text(url).clicked() {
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
                shown.response.on_hover_text(text);
            }
            Part::Field(field) => self.field(ui, field, style, id),
            Part::Modal { .. } => self.modal(ui, cx, &node.part, id),
            Part::Popover { trigger, items } => {
                let is_menu = |item: &Node| {
                    let part = &item.part;
                    matches!(
                        part,
                        Part::MenuItem { .. } | Part::MenuLabel(_) | Part::Separator
                    )
                };
                let behavior = if items.iter().any(is_menu) {
                    PopupCloseBehavior::CloseOnClick
                } else {
                    PopupCloseBehavior::CloseOnClickOutside
                };
                let trigger = self.trigger(ui, cx, trigger, id);
                Popup::menu(&trigger).close_behavior(behavior).show(|ui| {
                    ui.set_max_width(360.0);
                    self.column(ui, cx, items, 4.0, id.with("popover"));
                });
            }
            Part::MenuItem {
                item,
                is_disabled,
                click,
            } => {
                let label = words(item);
                if ui
                    .add_enabled_ui(!is_disabled, |ui| menu_item(ui, None, &label))
                    .inner
                {
                    self.tell(click, json!({}));
                }
            }
            Part::MenuLabel(text) => menu_label(ui, text),
            Part::Separator => drop(ui.separator()),
            Part::Tabs { first, items } => {
                let open = ui.data(|d| d.get_temp(id)).unwrap_or_else(|| first.clone());
                self.tabs.push((id, open));
                self.column(ui, cx, items, 12.0, id);
                self.tabs.pop();
            }
            Part::Tab { value, item } => {
                let around = self.tabs.last();
                let is_open = around.is_some_and(|(_, open)| open == value);
                if tab(ui, is_open, &words(item), None)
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
                cx.plugins.web(ui, self.plugin, &key, html, shape);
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
        if place == Place::Start && !items.iter().any(grows) {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(gap);
                for (index, item) in items.iter().enumerate() {
                    self.in_row(ui, cx, item, id.with(index));
                }
            });
            return;
        }
        self.filled_row(ui, cx, items, gap, place, id);
    }

    /// Something in a row, which goes to the next line if it doesn't fit.
    fn in_row(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, item: &Node, id: Id) {
        if matches!(
            item.part,
            Part::Text(_) | Part::Button { .. } | Part::Badge(..)
        ) {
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
        let said = Id::unique(words(items));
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
        let shown = ui.scope(|ui| {
            for (index, item) in items.iter().enumerate() {
                self.node(ui, cx, item, id.with(index));
            }
        });
        let pressed = ui.interact(shown.response.rect, id.with("press"), Sense::click());
        pressed.on_hover_cursor(CursorIcon::PointingHand)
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
            let shown = dialog(ui.ctx(), &name, title, 480.0, |ui| {
                if !text.is_empty() {
                    muted(ui, text);
                }
                ui.add_space(8.0);
                self.column(ui, cx, items, 12.0, id.with("items"));
                if !footer.is_empty() {
                    ui.add_space(12.0);
                    self.row(ui, cx, footer, 8.0, Place::Start, id.with("footer"));
                }
            });
            open = !shown.should_close();
        }
        if open != before {
            self.tell(change, json!({ "open": open }));
        }
        ui.data_mut(|d| d.insert_temp(known, (open, *is_open)));
    }

    // --- fields -----------------------------------------------------------------------------

    fn field(&mut self, ui: &mut Ui, field: &Field, style: &Style, id: Id) {
        let mut draft = ui
            .data(|d| d.get_temp(id))
            .filter(|draft: &Draft| draft.theirs == field.value)
            .unwrap_or_else(|| Draft::new(field));
        let is_in_row = ui.layout().is_horizontal();
        let width = width(ui, style).unwrap_or(if is_in_row {
            FIELD_WIDTH.min(ui.available_width())
        } else {
            ui.available_width()
        });
        let builder = UiBuilder::new().scope_id(id.with("field"));
        let builder = builder.layout(Layout::top_down(Align::Min));
        let is_free = !field.is_disabled;
        ui.scope_builder(builder, |ui| {
            ui.add_enabled_ui(is_free, |ui| {
                self.draw_field(ui, field, &mut draft, width);
            });
        });
        ui.data_mut(|d| d.insert_temp(id, draft));
    }

    fn draw_field(&self, ui: &mut Ui, field: &Field, draft: &mut Draft, width: f32) {
        ui.spacing_mut().item_spacing.y = 4.0;
        let is_line = matches!(field.kind, FieldKind::Checkbox | FieldKind::Switch);
        if !field.label.is_empty() && !is_line {
            let label = RichText::new(&field.label).font(theme::medium(13.0));
            ui.label(label);
        }
        match &field.kind {
            FieldKind::Line => {
                let line = text_field(ui, &mut draft.text, &field.placeholder, width);
                self.typed(ui, field, draft, &line);
                if line.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    self.tell(&field.enter, json!({ "value": draft.text }));
                }
            }
            FieldKind::Lines => {
                let lines = text_area(ui, &mut draft.text, &field.placeholder, width);
                self.typed(ui, field, draft, &lines);
            }
            FieldKind::Select(options) => {
                let chosen = options.iter().find(|option| is_same(option, &draft.value));
                let name = chosen.map_or(&*field.placeholder, |option| &option.label);
                let mut picked = None;
                ComboBox::from_id_salt("select")
                    .selected_text(name)
                    .width(width.min(320.0))
                    .show_ui(ui, |ui| {
                        for option in options {
                            let is_chosen = is_same(option, &draft.value);
                            if ui.selectable_label(is_chosen, &option.label).clicked() {
                                picked = Some(option.value.clone());
                            }
                        }
                    });
                if let Some(picked) = picked {
                    self.choose(field, draft, picked);
                }
            }
            FieldKind::Radio(options) => {
                let mut chosen = draft.value.clone();
                let options: Vec<_> = options
                    .iter()
                    .map(|option| (option.value.clone(), &*option.label))
                    .collect();
                if choices(ui, &mut chosen, &options) {
                    self.choose(field, draft, chosen);
                }
            }
            FieldKind::Checkbox | FieldKind::Switch => {
                let is_on = is_true(&draft.value);
                let flips = ui.horizontal(|ui| {
                    let mut flips = false;
                    if field.kind == FieldKind::Checkbox {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                        flips = check_box(ui, rect, is_on, &field.label);
                    } else {
                        flips |= switch(ui, &mut is_on.clone()).changed();
                    }
                    ui.add_space(4.0);
                    let label = Label::new(&field.label).sense(Sense::click());
                    flips | ui.add(label).clicked()
                });
                if flips.inner {
                    self.choose(field, draft, (!is_on).into());
                }
            }
        }
    }

    /// Tells what was typed once there's a pause, or it's left.
    fn typed(&self, ui: &Ui, field: &Field, draft: &mut Draft, response: &Response) {
        let now = ui.input(|i| i.time);
        if response.changed() {
            draft.changed_at = Some(now);
        }
        let Some(changed_at) = draft.changed_at else {
            return;
        };
        if now - changed_at >= PAUSE || response.lost_focus() {
            draft.changed_at = None;
            self.tell_field(field, draft.text.clone().into());
        } else {
            let left = std::time::Duration::from_secs_f64(PAUSE);
            ui.ctx().request_repaint_after(left);
        }
    }

    fn choose(&self, field: &Field, draft: &mut Draft, value: Value) {
        draft.value = value.clone();
        self.tell_field(field, value);
    }

    fn tell_field(&self, field: &Field, value: Value) {
        self.plugin.send(&Event::Field {
            field: field.id.clone(),
            value,
            handler: field.change.clone(),
        });
    }
}

/// What's in a field, which the plugin doesn't know of yet.
#[derive(Clone)]
struct Draft {
    text: String,
    value: Value,
    /// The plugin's value when this was made: another one replaces it.
    theirs: Value,
    /// When something was typed that the plugin wasn't told.
    changed_at: Option<f64>,
}

impl Draft {
    fn new(field: &Field) -> Self {
        Self {
            text: plain(&field.value),
            value: field.value.clone(),
            theirs: field.value.clone(),
            changed_at: None,
        }
    }
}

/// Plugins mix up numbers and texts.
fn is_same(option: &Choice, value: &Value) -> bool {
    plain(&option.value) == plain(value)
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

fn intent_color(theme: Theme, intent: Intent) -> Color32 {
    match intent {
        Intent::Plain => theme.ink(0.75),
        Intent::Primary => theme.accent,
        Intent::Good => theme.good(),
        Intent::Warning => rgb(0xd9_96_1a),
        Intent::Bad => BAD,
        Intent::Info => rgb(0x5b_9f_e8),
    }
}

/// All that's written in some components.
fn words(items: &[Node]) -> String {
    let words = items.iter().map(|item| match &item.part {
        Part::Text(text) | Part::Badge(text, _) | Part::Button { label: text, .. } => text.clone(),
        Part::Group { items, .. } | Part::Link { items, .. } => words(items),
        Part::Tooltip(item, _) => words(std::slice::from_ref(item)),
        _ => String::new(),
    });
    let words: Vec<_> = words.filter(|words| !words.is_empty()).collect();
    words.join(" ")
}

fn show_text(ui: &mut Ui, text: &str, style: &Style) {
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
    let text = RichText::new(text).font(font);
    let label = Label::new(text.color(style.color.map_or(plain, color))).wrap();
    let align = match style.place {
        Place::Center => Align::Center,
        Place::End => Align::Max,
        Place::Start | Place::Between => return drop(ui.add(label)),
    };
    ui.with_layout(Layout::top_down(align), |ui| ui.add(label));
}

fn show_button(
    ui: &mut Ui,
    cx: &mut Cx<'_>,
    label: &str,
    intent: Intent,
    is_loading: bool,
    style: &Style,
) -> Response {
    let symbol = is_loading.then_some(Icon::LoaderCircle);
    let has_look = style.background.is_some()
        || style.picture.is_some()
        || style.color.is_some()
        || style.width.is_some()
        || style.height.is_some()
        || matches!(intent, Intent::Bad | Intent::Good | Intent::Warning);
    if !has_look {
        let look = if intent == Intent::Primary {
            Look::Filled
        } else {
            Look::Word
        };
        return button(ui, look, symbol, label);
    }

    let theme = Theme::of(ui.ctx());
    let text_color = match (style.color, style.background) {
        (Some(ink), _) => color(ink),
        (None, Some(ground)) if ground[3] > 128 => Theme::on(color(ground)),
        _ => intent_color(theme, intent),
    };
    let font = theme::medium(style.size.unwrap_or(13.0));
    let text = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, text_color);
    let natural = text.size().x + 22.0;
    let height = style.height.unwrap_or(36.0).max(text.size().y);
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
        painter.rect_stroke(rect, radius, line, egui::StrokeKind::Inside);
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
        response.on_hover_text(text);
    }
}

fn show_badge(ui: &mut Ui, text: &str, intent: Intent) {
    let theme = Theme::of(ui.ctx());
    let ink = intent_color(theme, intent);
    let text = ui
        .painter()
        .layout_no_wrap(text.to_owned(), theme::medium(11.0), ink);
    let (rect, _) = ui.allocate_exact_size(text.size() + vec2(12.0, 6.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, theme::RADIUS, ink.gamma_multiply(0.14));
    painter.galley(rect.center() - text.size() / 2.0, text, ink);
}

/// What's said, along a line in the colour of what it means.
fn show_alert(ui: &mut Ui, title: &str, text: &str, intent: Intent) {
    let theme = Theme::of(ui.ctx());
    let margin = egui::Margin {
        left: 14,
        ..egui::Margin::same(4)
    };
    let shown = Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if !title.is_empty() {
                ui.label(RichText::new(title).font(theme::medium(14.0)));
            }
            if !text.is_empty() {
                muted(ui, text);
            }
        });
    });
    let rect = shown.response.rect;
    let line = Rect::from_min_size(rect.min, vec2(2.0, rect.height()));
    let intent = if intent == Intent::Plain {
        Intent::Info
    } else {
        intent
    };
    let painter = ui.painter();
    painter.rect_filled(line, 1.0, intent_color(theme, intent));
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
