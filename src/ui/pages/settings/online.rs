//! Watching without downloading first.

use super::{committed_field, looking, setting, toggle};
use crate::anicli::AniCli;
use crate::online;
use crate::settings::{Settings, StreamMode};
use crate::ui::cx::Cx;
use crate::ui::widgets::{badge_word, choices, dropdown, muted};

pub fn show(ui: &mut egui::Ui, cx: &Cx<'_>, settings: &mut Settings) {
    let stream = &mut settings.online_stream;
    let help = "Anime have a tab for it, and what isn't in your library plays from there.";
    toggle(ui, "Watch online", help, &mut stream.enabled);
    if !stream.enabled {
        return;
    }
    let help = "Unless another is chosen for an anime. Extensions can add more.";
    setting(ui, "Watch from", help, |ui| {
        let providers = online::providers(cx.backend);
        dropdown(ui, "provider", &mut stream.default_provider, &providers);
    });
    let ani_cli = &mut settings.ani_cli;
    let help = "For anime you haven't chosen one for.";
    setting(ui, "Language", help, |ui| {
        let modes = [(StreamMode::Dub, "Dubbed"), (StreamMode::Sub, "Subtitled")];
        choices(ui, &mut ani_cli.default_mode, &modes);
    });
    setting(ui, "Quality", "", |ui| {
        let qualities = [
            ("best", "Best"),
            ("1080", "1080p"),
            ("720", "720p"),
            ("480", "480p"),
            ("worst", "Worst"),
        ];
        let qualities = qualities.map(|(quality, name)| (quality.to_owned(), name));
        dropdown(ui, "quality", &mut ani_cli.quality, &qualities);
    });
    looking::part(ui, "ani-cli");
    let help = "The command, or where it is. Keep it up to date: sites change.";
    setting(ui, "ani-cli", help, |ui| {
        committed_field(ui, "ani-cli", &mut ani_cli.path, "ani-cli", 220.0, false);
        let is_installed = AniCli::is_installed(ani_cli);
        match cx.backend.sharing.ani_cli_from(cx.backend) {
            Some(host) if !is_installed => {
                muted(ui, format!("Uses {host}'s"));
            }
            _ => badge_word(ui, is_installed),
        }
    });
}
