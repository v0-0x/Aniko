//! Settings. A change is saved as it's made.

mod backup;
mod desktop;
mod downloads;
mod extensions;
mod manga;
mod torrents;

use std::path::PathBuf;

use egui::{ComboBox, RichText, Slider, vec2};
use lucide_icons::Icon;

use super::content;
use crate::anicli::AniCli;
use crate::jobs::Task;
use crate::settings::{
    CardSize, Holiday, HomeRow, NotifySettings, Settings, StreamMode, SubtitleBackground,
    SubtitlePosition, SubtitleSize, SubtitleStyle, TitleLanguage, UiSettings,
};
use crate::ui::cx::{Action, Cx, Page};
use crate::ui::theme::{self, THEMES, Theme};
use crate::ui::updates;
use crate::ui::widgets::{
    Look, button, choices, heading, icon, icon_button, list_row, muted, page_title, rows,
    secret_field, switch, tabs, text_field,
};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Section {
    #[default]
    Library,
    Playback,
    Online,
    Downloads,
    Torrents,
    Manga,
    Extensions,
    Notifications,
    Appearance,
    Desktop,
    Account,
    Backup,
    About,
}

#[derive(Default)]
pub struct SettingsPage {
    section: Section,
    /// The system's window to choose a folder in, while it's open.
    choosing: Option<Task<Option<PathBuf>>>,
    backup: backup::BackupSection,
}

impl Page for SettingsPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        let mut settings = cx.settings.clone();
        content(ui, |ui| {
            ui.set_max_width(820.0);
            page_title(ui, "Settings");
            let sections = [
                (Section::Library, "Library", None),
                (Section::Playback, "Playback", None),
                (Section::Online, "Watching online", None),
                (Section::Downloads, "Downloads", None),
                (Section::Torrents, "Torrents", None),
                (Section::Manga, "Manga", None),
                (Section::Extensions, "Extensions", None),
                (Section::Notifications, "Notifications", None),
                (Section::Appearance, "Appearance", None),
                (Section::Desktop, "Desktop app", None),
                (Section::Account, "Account", None),
                (Section::Backup, "Backup", None),
                (Section::About, "Updates", None),
            ];
            tabs(ui, &mut self.section, &sections);
            ui.add_space(16.0);
            match self.section {
                Section::Library => self.library(ui, cx, &mut settings),
                Section::Playback => playback(ui, &mut settings),
                Section::Online => online(ui, &mut settings),
                Section::Downloads => downloads::show(ui, cx, &mut settings),
                Section::Torrents => torrents::show(ui, cx, &mut settings),
                Section::Manga => manga::show(ui, cx, &mut settings),
                Section::Extensions => extensions::show(ui, &mut settings),
                Section::Notifications => notifications(ui, &mut settings.notify),
                Section::Appearance => appearance(ui, &mut settings),
                Section::Desktop => desktop::show(ui, cx, &mut settings),
                Section::Account => account(ui, cx, &mut settings),
                Section::About => updates::about(ui, cx, &mut settings),
                Section::Backup => self.backup.show(ui, cx),
            }
        });
        if settings != *cx.settings {
            cx.backend.save_settings(settings);
        }
    }
}

/// A setting: its name and what it does at the left, how it's set at the right.
pub fn setting(ui: &mut egui::Ui, name: &str, help: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        let width = ui.available_width();
        ui.vertical(|ui| {
            ui.set_width(width * 0.58);
            if help.is_empty() {
                // In the middle of the row, like what's set.
                ui.add_space(7.0);
            }
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(name).font(theme::medium(14.0)));
            if !help.is_empty() {
                ui.scope(|ui| {
                    ui.set_max_width(width * 0.55);
                    muted(ui, help);
                });
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add);
    });
    ui.add_space(14.0);
}

fn toggle(ui: &mut egui::Ui, name: &str, help: &str, on: &mut bool) {
    setting(ui, name, help, |ui| {
        switch(ui, on);
    });
}

/// A text that counts only once it's all typed: with a part of a password,
/// a program would be asked in vain.
fn committed_field(
    ui: &mut egui::Ui,
    name: &str,
    value: &mut String,
    hint: &str,
    width: f32,
    is_secret: bool,
) {
    let id = egui::Id::unique(name);
    let typed = ui.data(|d| d.get_temp::<String>(id));
    let mut text = typed.unwrap_or_else(|| value.clone());
    let field = if is_secret {
        secret_field(ui, &mut text, hint, width)
    } else {
        text_field(ui, &mut text, hint, width)
    };
    if field.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
    } else {
        ui.data_mut(|d| d.remove::<String>(id));
        if field.lost_focus() {
            *value = text;
        }
    }
}

fn percent(ui: &mut egui::Ui, value: &mut f64, range: std::ops::RangeInclusive<f64>) {
    let shown = |value: f64, _| format!("{:.0}%", value * 100.0);
    ui.add(
        Slider::new(value, range)
            .step_by(0.01)
            .custom_formatter(shown),
    );
}

impl SettingsPage {
    fn library(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>, settings: &mut Settings) {
        let library = &mut settings.library;
        if let Some(chosen) = self.choosing.as_ref().and_then(Task::take) {
            self.choosing = None;
            library
                .folders
                .extend(chosen.filter(|dir| !library.folders.contains(dir)));
        }
        ui.label(RichText::new("Folders").font(theme::medium(14.0)));
        muted(
            ui,
            "Where your anime is. Nothing in them changes unless you clean up.",
        );
        let mut removed = None;
        for (index, folder) in library.folders.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(icon(Icon::Folder, 16.0).color(Theme::of(ui.ctx()).muted));
                ui.label(folder.to_string_lossy());
                if icon_button(ui, Icon::X, "Remove").clicked() {
                    removed = Some(index);
                }
            });
        }
        if let Some(index) = removed {
            library.folders.remove(index);
        }
        let add =
            |ui: &mut egui::Ui| button(ui, Look::Filled, Some(Icon::FolderPlus), "Add a folder");
        if ui
            .add_enabled_ui(self.choosing.is_none(), add)
            .inner
            .clicked()
        {
            let choose = |_: &_| rfd::FileDialog::new().pick_folder();
            self.choosing = Some(cx.backend.run(choose));
        }
        ui.add_space(20.0);
        let help = "New and removed files show up by themselves.";
        toggle(ui, "Watch the folders", help, &mut library.auto_refresh);
        toggle(
            ui,
            "Refresh when Sabiko starts",
            "",
            &mut library.refresh_on_startup,
        );
        let help = "How alike a file's name and an anime's have to be. Lower finds more, and more that's wrong.";
        setting(ui, "Matching", help, |ui| {
            percent(ui, &mut library.match_threshold, 0.3..=0.95);
        });
    }
}

fn playback(ui: &mut egui::Ui, settings: &mut Settings) {
    let playback = &mut settings.playback;
    let help = "An episode you've watched counts on your list.";
    toggle(
        ui,
        "Update my progress",
        help,
        &mut playback.auto_update_progress,
    );
    setting(ui, "Counts as watched after", "", |ui| {
        percent(ui, &mut playback.completion_threshold, 0.5..=0.98);
    });
    toggle(
        ui,
        "Go on where I stopped",
        "",
        &mut playback.resume_playback,
    );
    toggle(
        ui,
        "Play the next episode by itself",
        "",
        &mut playback.auto_play_next,
    );
    let help = "For each anime: the audio and subtitles you chose last.";
    toggle(
        ui,
        "Remember audio and subtitles",
        help,
        &mut playback.remember_tracks,
    );
    let help = "Codes with commas between them, the most wanted first.";
    setting(ui, "Audio languages", help, |ui| {
        text_field(ui, &mut playback.preferred_audio_lang, "jpn,ja", 180.0);
    });
    setting(ui, "Subtitle languages", "", |ui| {
        text_field(ui, &mut playback.preferred_sub_lang, "eng,en", 180.0);
    });
    let help = "Without it, a button to skip shows.";
    toggle(ui, "Skip openings", help, &mut playback.skip_intro_ani_skip);
    toggle(ui, "Skip endings", "", &mut playback.skip_outro_ani_skip);
    let recaps = &mut playback.skip_recap_ani_skip;
    toggle(ui, "Skip recaps and previews", "", recaps);
    let help = "The next episode is the next that isn't filler.";
    toggle(ui, "Skip filler", help, &mut playback.skip_filler);
    subtitles(ui, &mut playback.subtitles);
    let help = "For quiet videos. It can sound bad.";
    toggle(ui, "Volume up to 300 %", help, &mut playback.volume_boost);
    let help = "Your graphics card decodes the video. Turn it off if the picture is broken.";
    toggle(
        ui,
        "Hardware decoding",
        help,
        &mut playback.hardware_decoding,
    );
    let discord = &mut settings.discord;
    let help = "On your Discord profile, if Discord runs on this computer.";
    toggle(
        ui,
        "Show what I'm watching",
        help,
        &mut discord.rich_presence,
    );
    if discord.rich_presence {
        let name = "Discord application ID";
        let help = "Make an application at discord.com/developers and paste its ID.";
        setting(ui, name, help, |ui| {
            committed_field(ui, name, &mut discord.client_id, "ID", 200.0, false);
        });
    }
}

/// How subtitles look that don't say so themselves.
fn subtitles(ui: &mut egui::Ui, style: &mut SubtitleStyle) {
    let help = "For subtitles without a look of their own.";
    setting(ui, "Subtitle size", help, |ui| {
        let sizes = [
            (SubtitleSize::ExtraLarge, "Huge"),
            (SubtitleSize::Large, "Large"),
            (SubtitleSize::Medium, "Medium"),
            (SubtitleSize::Small, "Small"),
        ];
        choices(ui, &mut style.size, &sizes);
    });
    setting(ui, "Behind subtitles", "", |ui| {
        let grounds = [
            (SubtitleBackground::Solid, "Black"),
            (SubtitleBackground::Box, "See-through"),
            (SubtitleBackground::None, "Nothing"),
        ];
        choices(ui, &mut style.background, &grounds);
    });
    setting(ui, "Where subtitles are", "", |ui| {
        let positions = [
            (SubtitlePosition::Raised, "Higher"),
            (SubtitlePosition::Bottom, "At the bottom"),
        ];
        choices(ui, &mut style.position, &positions);
    });
}

fn online(ui: &mut egui::Ui, settings: &mut Settings) {
    if !AniCli::is_installed(&settings.ani_cli) {
        muted(ui, "ani-cli isn't installed. Watching online needs it.");
        ui.add_space(12.0);
    }
    let ani_cli = &mut settings.ani_cli;
    setting(ui, "ani-cli", "The command, or where it is.", |ui| {
        text_field(ui, &mut ani_cli.path, "ani-cli", 260.0);
    });
    setting(
        ui,
        "Language",
        "For anime you haven't chosen one for.",
        |ui| {
            let modes = [(StreamMode::Dub, "Dubbed"), (StreamMode::Sub, "Subtitled")];
            choices(ui, &mut ani_cli.default_mode, &modes);
        },
    );
    setting(ui, "Quality", "", |ui| {
        ComboBox::from_id_salt("quality")
            .selected_text(&ani_cli.quality)
            .show_ui(ui, |ui| {
                for quality in ["best", "1080", "720", "480", "worst"] {
                    ui.selectable_value(&mut ani_cli.quality, quality.to_owned(), quality);
                }
            });
    });
}

fn notifications(ui: &mut egui::Ui, notify: &mut NotifySettings) {
    muted(ui, "On your desktop, while Sabiko isn't in front.");
    ui.add_space(12.0);
    let help = "Of the anime you're watching.";
    toggle(ui, "New episodes", help, &mut notify.new_episodes);
    let help = "Also what the auto downloader took, and new files in your library.";
    toggle(ui, "Downloads", help, &mut notify.downloads);
}

fn appearance(ui: &mut egui::Ui, settings: &mut Settings) {
    ui.label(RichText::new("Theme").font(theme::medium(14.0)));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(14.0, 14.0);
        for option in THEMES {
            if theme_card(ui, option, settings.ui.theme == option.id) {
                settings.ui.theme = option.id.to_owned();
            }
        }
    });
    ui.add_space(20.0);
    setting(ui, "Titles", "", |ui| {
        let languages = [
            (TitleLanguage::Romaji, "Romaji"),
            (TitleLanguage::English, "English"),
        ];
        choices(ui, &mut settings.ui.title_language, &languages);
    });
    setting(ui, "Size", "How large everything is.", |ui| {
        let sizes = [
            (1.5, "150%"),
            (1.25, "125%"),
            (1.1, "110%"),
            (1.0, "100%"),
            (0.9, "90%"),
        ];
        choices(ui, &mut settings.ui.scale, &sizes);
    });
    setting(ui, "Covers", "", |ui| {
        let sizes = [
            (CardSize::Large, "Large"),
            (CardSize::Medium, "Medium"),
            (CardSize::Small, "Small"),
        ];
        choices(ui, &mut settings.ui.card_size, &sizes);
    });
    setting(ui, "Holiday theme", "", |ui| {
        ComboBox::from_id_salt("holiday")
            .selected_text(settings.ui.holiday.name())
            .show_ui(ui, |ui| {
                for holiday in Holiday::ALL {
                    let chosen = &mut settings.ui.holiday;
                    ui.selectable_value(chosen, holiday, holiday.name());
                }
            });
    });
    if settings.ui.holiday != Holiday::Off {
        let help = "Snow, petals, bats. The window is drawn all the time then, which takes power.";
        toggle(
            ui,
            "Holiday effects",
            help,
            &mut settings.ui.holiday_effects,
        );
    }
    toggle(ui, "Less motion", "", &mut settings.ui.reduced_motion);
    let help = "Pictures and names of episodes show once you've watched them.";
    toggle(ui, "Hide spoilers", help, &mut settings.ui.blur_unwatched);
    toggle(ui, "Hide adult anime", "", &mut settings.ui.hide_adult);
    ui.add_space(26.0);
    heading(ui, "Home", None);
    rows(ui, |ui| home_rows(ui, &mut settings.ui));
}

/// Which rows Home has, and in which order.
fn home_rows(ui: &mut egui::Ui, settings: &mut UiSettings) {
    let theme = Theme::of(ui.ctx());
    let mut rows = settings.home_rows();
    let mut moved = None;
    for (index, row) in rows.iter().enumerate() {
        let mut is_shown = settings.shows_on_home(*row);
        let (_, rect) = list_row(ui, 46.0, 150.0, |ui| {
            ui.push_id(index, |ui| {
                switch(ui, &mut is_shown);
                ui.add_space(8.0);
                let mut step = |is_enabled, symbol, label, to| {
                    let add = |ui: &mut egui::Ui| icon_button(ui, symbol, label).clicked();
                    if ui.add_enabled_ui(is_enabled, add).inner {
                        moved = Some((index, to));
                    }
                };
                let is_last = index + 1 == HomeRow::ALL.len();
                step(!is_last, Icon::ArrowDown, "Move down", index + 1);
                let above = index.saturating_sub(1);
                step(index > 0, Icon::ArrowUp, "Move up", above);
            });
        });
        let color = if is_shown { theme.text } else { theme.faint };
        let font = theme::medium(14.0);
        let at = rect.left_center();
        let painter = ui.painter();
        painter.text(at, egui::Align2::LEFT_CENTER, row.name(), font, color);
        if is_shown != settings.shows_on_home(*row) {
            settings.show_on_home(*row, is_shown);
        }
    }
    if let Some((from, to)) = moved {
        rows.swap(from, to);
        settings.order_home(&rows);
    }
}

/// A theme in its own colours. Says whether it was chosen.
fn theme_card(ui: &mut egui::Ui, option: Theme, is_chosen: bool) -> bool {
    let theme = Theme::of(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(124.0, 74.0), egui::Sense::click());
    let line = if is_chosen {
        egui::Stroke::new(2.0, theme.accent)
    } else {
        egui::Stroke::new(1.0, theme.ink(if response.hovered() { 0.45 } else { 0.15 }))
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        10.0,
        option.background,
        line,
        egui::StrokeKind::Inside,
    );
    let at = rect.left_top() + vec2(14.0, 12.0);
    let font = theme::medium(13.5);
    painter.text(at, egui::Align2::LEFT_TOP, option.name, font, option.text);
    let dots = [option.accent, option.muted, option.surface];
    for (index, color) in dots.into_iter().enumerate() {
        let center = rect.left_bottom() + vec2(20.0 + index as f32 * 18.0, -18.0);
        painter.circle_filled(center, 6.0, color);
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn account(ui: &mut egui::Ui, cx: &mut Cx<'_>, settings: &mut Settings) {
    match cx.backend.anilist.viewer() {
        Some(viewer) => {
            setting(ui, &viewer.name, "Logged in with AniList.", |ui| {
                if button(ui, Look::Word, Some(Icon::LogOut), "Log out").clicked() {
                    cx.backend.logout();
                }
            });
        }
        None => {
            let help = "Your lists, progress and scores, the same everywhere.";
            setting(ui, "AniList", help, |ui| {
                if button(ui, Look::Filled, Some(Icon::LogIn), "Log in").clicked() {
                    cx.actions.push(Action::LogIn);
                }
            });
        }
    }
    let help = "Nothing goes to the internet: what's on this computer still plays, and your progress goes to AniList later.";
    toggle(ui, "Offline mode", help, &mut settings.offline);
}
