//! How videos are converted for browsers and TVs that can't play them.

use egui::Ui;

use super::fields::Typed;
use super::installed::Installed;
use super::looking;
use super::rows::{found, setting, setting_below};
use crate::settings::{HwAccel, Settings, TranscodeMode, TranscodeSettings};
use crate::ui::cx::Cx;
use crate::ui::widgets::{Hint, dropdown_of};

pub fn show(ui: &mut Ui, cx: &Cx<'_>, settings: &mut Settings, installed: &mut Installed) {
    let transcode = &mut settings.transcode;
    let about = "Formats a browser can't play are converted with ffmpeg.";
    looking::group(ui, "Browsers and TVs", about, |ui| {
        setting(ui, "Status", "", |ui| {
            let Some(programs) = installed.converters(cx) else {
                return;
            };
            for (name, version) in [("ffprobe", &programs.ffprobe), ("ffmpeg", &programs.ffmpeg)] {
                let word = found(ui, name, version.is_some());
                if let Some(version) = version {
                    word.hint(format!("Version {version}"));
                }
            }
        });
        setting(ui, "Mode", "", |ui| {
            let modes = [
                (TranscodeMode::Auto, "Automatic (recommended)"),
                (TranscodeMode::Direct, "Always direct play"),
                (TranscodeMode::Transcode, "Always transcode"),
            ];
            dropdown_of(ui, "mode", 224.0, &mut transcode.mode, &modes);
        });
        setting(ui, "Hardware acceleration", "", |ui| {
            let kinds = HwAccel::choices(transcode.hw_accel);
            dropdown_of(ui, "hardware", 224.0, &mut transcode.hw_accel, &kinds);
        });
        if transcode.hw_accel == HwAccel::Vaapi {
            setting_below(ui, "VA-API device", "", |ui| {
                Typed::new("/dev/dri/renderD128").show(ui, &mut transcode.vaapi_node);
            });
        }
        let help = "Faster presets use less CPU";
        setting(ui, "x264 preset", help, |ui| {
            let presets = TranscodeSettings::PRESETS.map(|name| (name.to_owned(), name));
            dropdown_of(ui, "preset", 160.0, &mut transcode.preset, &presets);
        });
    });
    looking::group(ui, "Paths", "", |ui| {
        for (name, path) in [
            ("ffmpeg", &mut transcode.ffmpeg_path),
            ("ffprobe", &mut transcode.ffprobe_path),
        ] {
            setting_below(ui, name, "", |ui| {
                Typed::new(name).show(ui, path);
            });
        }
    });
}
