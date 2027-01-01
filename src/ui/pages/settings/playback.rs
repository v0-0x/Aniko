//! How videos play, and what's told of that on Discord.

use egui::Ui;

use super::fields::{Typed, slider};
use super::rows::{Row, setting, setting_below, toggle};
use super::{looking, subtitles};
use crate::settings::{PlaybackSettings, Screen, Settings};
use crate::ui::widgets::dropdown_of;

const LANGUAGES: [(&str, &str); 10] = [
    ("jpn,ja", "Japanese"),
    ("eng,en", "English"),
    ("spa,es", "Spanish"),
    ("por,pt", "Portuguese"),
    ("fre,fra,fr", "French"),
    ("ger,deu,de", "German"),
    ("ita,it", "Italian"),
    ("ara,ar", "Arabic"),
    ("rus,ru", "Russian"),
    ("", "File default"),
];

pub const SCREENS: [(Screen, &str); 2] = [(Screen::Here, "In-app player"), (Screen::Mpv, "mpv")];

pub fn show(ui: &mut Ui, settings: &mut Settings) {
    let playback = &mut settings.playback;
    looking::group(ui, "Player", "", |ui| player(ui, playback));
    looking::group(ui, "Progress", "", |ui| {
        let help = "Mark episodes as watched on AniList when you finish them";
        let updates = &mut playback.auto_update_progress;
        toggle(ui, "Update progress automatically", help, updates);
        let threshold = &mut playback.completion_threshold;
        let name = format!("Count as watched at {:.0}%", *threshold * 100.0);
        let row = Row::new(&name).id("count as watched");
        row.below(ui, |ui| slider(ui, threshold, 0.5..=0.98, 0.01));
    });
    looking::group(ui, "Audio & subtitles", "", |ui| {
        let remembers = &mut playback.remember_tracks;
        toggle(ui, "Remember my track choice per anime", "", remembers);
        let audio = &mut playback.preferred_audio_lang;
        setting(ui, "Preferred audio language", "", |ui| language(ui, audio));
        let subtitle = &mut playback.preferred_sub_lang;
        setting(ui, "Preferred subtitle language", "", |ui| {
            language(ui, subtitle);
        });
    });
    subtitles::show(ui, &mut playback.subtitles);
    looking::group(ui, "In-app player", "", |ui| {
        let help = "For quiet videos. It can sound bad.";
        toggle(ui, "Volume up to 300%", help, &mut playback.volume_boost);
        let help = "Your graphics card decodes the video. Turn it off if the picture is broken.";
        let decodes = &mut playback.hardware_decoding;
        toggle(ui, "Hardware decoding", help, decodes);
        let help = "Its format, frame rate and what was dropped. Also with i while playing.";
        toggle(ui, "Show how it plays", help, &mut playback.stats);
    });
}

fn player(ui: &mut Ui, playback: &mut PlaybackSettings) {
    let help = "mpv opens in its own window. The in-app player also works on other devices.";
    setting(ui, "Default player for local files", help, |ui| {
        dropdown_of(ui, "player", 192.0, &mut playback.screen, &SCREENS);
    });
    let resumes = &mut playback.resume_playback;
    toggle(ui, "Resume where I left off", "", resumes);
    let goes_on = &mut playback.auto_play_next;
    toggle(ui, "Auto play next episode", "", goes_on);
    let help = "Up next goes past episodes MyAnimeList marks as filler";
    toggle(ui, "Skip filler", help, &mut playback.skip_filler);
    let help = "Uses AniSkip timestamps";
    let openings = &mut playback.skip_intro_ani_skip;
    toggle(ui, "Skip openings automatically", help, openings);
    let endings = &mut playback.skip_outro_ani_skip;
    toggle(ui, "Skip endings automatically", "", endings);
    let help = "Where AniSkip has them";
    let recaps = &mut playback.skip_recap_ani_skip;
    toggle(ui, "Skip recaps and previews automatically", help, recaps);
}

/// Codes with commas between them, the most wanted first: those the user
/// typed before there was a list stay.
fn language(ui: &mut Ui, codes: &mut String) {
    let mut options: Vec<(String, &str)> = LANGUAGES
        .iter()
        .map(|(codes, name)| ((*codes).to_owned(), *name))
        .collect();
    let own = codes.clone();
    if !options.iter().any(|(codes, _)| *codes == own) {
        options.push((own.clone(), &own));
    }
    dropdown_of(ui, "language", 176.0, codes, &options);
}

pub fn discord(ui: &mut Ui, settings: &mut Settings) {
    let discord = &mut settings.discord;
    let about = "Uses the Discord app on this computer.";
    looking::group(ui, "Rich presence", about, |ui| {
        let shows = &mut discord.rich_presence;
        toggle(ui, "Show what I'm watching", "", shows);
        let help = "Create an application at discord.com/developers and paste its Application ID.";
        setting_below(ui, "Discord application ID", help, |ui| {
            Typed::new("").show(ui, &mut discord.client_id);
        });
    });
}
