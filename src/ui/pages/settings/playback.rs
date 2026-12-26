//! How videos play, in Sabiko's window and in an mpv of its own.

use egui::{Align2, Color32, Direction, Rect, Sense, Shape, pos2, vec2};

use super::{committed_field, looking, percent, setting, toggle};
use crate::settings::{
    PlaybackSettings, Screen, Settings, SubtitleBackground, SubtitlePosition, SubtitleSize,
    SubtitleStyle,
};
use crate::ui::theme::{self, rgb};
use crate::ui::widgets::{badge_word, choices, dropdown};
use crate::util::process::find_program;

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
    ("", "As the file has it"),
];

const SCREENS: [(Screen, &str); 2] = [(Screen::Mpv, "mpv"), (Screen::Here, "Sabiko")];

pub fn show(ui: &mut egui::Ui, settings: &mut Settings) {
    let playback = &mut settings.playback;
    let help = "In this window, or an mpv window of its own with your mpv's settings and keys.";
    setting(ui, "Play my files in", help, |ui| {
        choices(ui, &mut playback.screen, &SCREENS);
    });
    let help = "What's played from a torrent always plays here.";
    setting(ui, "Play streams in", help, |ui| {
        choices(ui, &mut playback.stream_screen, &SCREENS);
    });
    watching(ui, playback);
    looking::part(ui, "Audio and subtitles");
    let help = "For each anime: the audio and subtitles you chose last.";
    let remembers = &mut playback.remember_tracks;
    toggle(ui, "Remember audio and subtitles", help, remembers);
    let audio = &mut playback.preferred_audio_lang;
    setting(ui, "Audio language", "", |ui| language(ui, "audio", audio));
    let subtitle = &mut playback.preferred_sub_lang;
    setting(ui, "Subtitle language", "", |ui| {
        language(ui, "subtitles", subtitle);
    });
    subtitles(ui, &mut playback.subtitles);
    looking::part(ui, "Sabiko's player");
    let help = "For quiet videos. It can sound bad.";
    toggle(ui, "Volume up to 300 %", help, &mut playback.volume_boost);
    let help = "Your graphics card decodes the video. Turn it off if the picture is broken.";
    let decodes = &mut playback.hardware_decoding;
    toggle(ui, "Hardware decoding", help, decodes);
    toggle(ui, "Show how it plays", "Also with i.", &mut playback.stats);
    mpv(ui, settings);
    discord(ui, settings);
}

fn watching(ui: &mut egui::Ui, playback: &mut PlaybackSettings) {
    let resumes = &mut playback.resume_playback;
    toggle(ui, "Go on where I stopped", "", resumes);
    let goes_on = &mut playback.auto_play_next;
    toggle(ui, "Play the next episode by itself", "", goes_on);
    let help = "The next episode is the next that isn't filler.";
    toggle(ui, "Skip filler", help, &mut playback.skip_filler);
    let help = "Without it, a button to skip shows.";
    toggle(ui, "Skip openings", help, &mut playback.skip_intro_ani_skip);
    toggle(ui, "Skip endings", "", &mut playback.skip_outro_ani_skip);
    let recaps = &mut playback.skip_recap_ani_skip;
    toggle(ui, "Skip recaps and previews", "", recaps);
    looking::part(ui, "Progress");
    let help = "An episode you've watched counts on your list.";
    let updates = &mut playback.auto_update_progress;
    toggle(ui, "Update my progress", help, updates);
    setting(ui, "Counts as watched after", "", |ui| {
        percent(ui, &mut playback.completion_threshold, 0.5..=0.98);
    });
}

/// Codes with commas between them, the most wanted first: those the user
/// typed before there was a list stay.
fn language(ui: &mut egui::Ui, id: &str, codes: &mut String) {
    let mut options: Vec<(String, &str)> = LANGUAGES
        .iter()
        .map(|(codes, name)| ((*codes).to_owned(), *name))
        .collect();
    let own = codes.clone();
    if !options.iter().any(|(codes, _)| *codes == own) {
        options.push((own.clone(), &own));
    }
    dropdown(ui, id, codes, &options);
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
    if looking::shows(ui, "how subtitles look") {
        sample(ui, *style);
        ui.add_space(14.0);
    }
}

/// A line of subtitles as they'd look.
fn sample(ui: &mut egui::Ui, style: SubtitleStyle) {
    let size = vec2(ui.available_width(), 120.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter().with_clip_rect(rect);
    let colors = [rgb(0x0c4a6e), rgb(0x92400e)];
    let shape = Shape::gradient_rect(rect, Direction::LeftToRight, colors);
    painter.add(shape);
    let font = theme::medium(20.0 * style.size.scale() as f32);
    let text = "This is how subtitles look.".to_owned();
    let line = painter.layout_no_wrap(text, font, Color32::WHITE);
    let lift = match style.position {
        SubtitlePosition::Bottom => 10.0,
        SubtitlePosition::Raised => 34.0,
    };
    let at = pos2(rect.center().x, rect.bottom() - lift);
    let place = Align2::CENTER_BOTTOM.anchor_size(at, line.size());
    let ground = |opacity| {
        let ground: Rect = place.expand2(vec2(8.0, 2.0));
        painter.rect_filled(ground, 2.0, Color32::from_black_alpha(opacity));
    };
    match style.background {
        SubtitleBackground::Solid => ground(235),
        SubtitleBackground::Box => ground(140),
        SubtitleBackground::None => {
            for by in [
                vec2(-1.5, 0.0),
                vec2(1.5, 0.0),
                vec2(0.0, -1.5),
                vec2(0.0, 1.5),
            ] {
                let at = place.min + by;
                painter.galley_with_override_text_color(at, line.clone(), Color32::BLACK);
            }
        }
    }
    painter.galley(place.min, line, Color32::WHITE);
}

fn mpv(ui: &mut egui::Ui, settings: &mut Settings) {
    let mpv = &mut settings.mpv;
    looking::part(ui, "mpv's own window");
    let help = "The command, or where it is.";
    setting(ui, "mpv", help, |ui| {
        committed_field(ui, "mpv-path", &mut mpv.path, "mpv", 220.0, false);
        badge_word(ui, find_program(&mpv.path).is_some());
    });
    let help = "For example --profile=gpu-hq --hwdec=auto";
    setting(ui, "Extra arguments", help, |ui| {
        committed_field(ui, "mpv-arguments", &mut mpv.extra_args, "", 300.0, false);
    });
    toggle(ui, "Start mpv in fullscreen", "", &mut mpv.fullscreen);
}

fn discord(ui: &mut egui::Ui, settings: &mut Settings) {
    looking::part(ui, "Discord");
    let discord = &mut settings.discord;
    let help = "On your Discord profile, if Discord runs on this computer.";
    let shows = &mut discord.rich_presence;
    toggle(ui, "Show what I'm watching on Discord", help, shows);
    let name = "Discord application ID";
    let help = "Make an application at discord.com/developers and paste its ID.";
    setting(ui, name, help, |ui| {
        committed_field(ui, name, &mut discord.client_id, "ID", 200.0, false);
    });
}
