//! What a plugin asks for, for the user to allow.

use egui::RichText;
use lucide_icons::Icon;

use crate::extensions::permissions::{Permissions, Point, Topic};
use crate::ui::theme::Theme;
use crate::ui::widgets::{icon, muted};

pub fn show(ui: &mut egui::Ui, permissions: &Permissions) {
    muted(ui, "It asks to:");
    for point in permissions.points() {
        show_point(ui, &point);
    }
    ui.add_space(8.0);
    for remark in permissions.remarks() {
        muted(ui, remark);
    }
}

fn show_point(ui: &mut egui::Ui, point: &Point) {
    let theme = Theme::of(ui.ctx());
    let color = if point.is_risky {
        theme.bad()
    } else {
        theme.text
    };
    let symbol = match point.topic {
        Topic::Usual => Icon::Check,
        Topic::Login => Icon::KeyRound,
        Topic::Web => Icon::Globe,
    };
    ui.horizontal_top(|ui| {
        ui.label(icon(symbol, 15.0).color(color));
        ui.add(egui::Label::new(RichText::new(&point.text).color(color)).wrap());
    });
    if !point.reason.is_empty() {
        ui.indent("reason", |ui| muted(ui, format!("“{}”", point.reason)));
    }
}
