//! Pictures from the internet: fetched once, kept on the disk, and held as
//! textures only while they're being looked at.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use egui::{ColorImage, TextureHandle, TextureOptions};
use image::imageops::FilterType;

use crate::desktop::Window;
use crate::extensions;
use crate::jobs::{Pool, Task};
use crate::providers::Headers;
use crate::util::{Result, http, picture};

/// Downloading and decoding mostly wait: more at once than workers.
const WORKERS: usize = 6;

/// How many bytes of textures are kept that aren't on the screen.
const KEEP_BYTES: usize = 96 << 20;

/// How long, in seconds, a picture takes to appear.
const FADE: f64 = 0.18;

/// After failing (offline, say) it's tried again when shown this much later.
const RETRY_AFTER: f64 = 30.0;

/// How large a picture is decoded, in pixels: more than it's shown at would
/// be wasted memory. Rounded up so that small layout changes don't matter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Width(u32);

impl Width {
    fn fitting(pixels: f32) -> Self {
        const STEPS: [u32; 7] = [64, 160, 320, 480, 720, 1280, 1920];
        let needed = pixels.ceil() as u32;
        Self(STEPS.into_iter().find(|s| *s >= needed).unwrap_or(1920))
    }
}

enum State {
    Loading(Task<Result<ColorImage>>),
    Ready { texture: TextureHandle, since: f64 },
    Failed { at: f64 },
}

struct Entry {
    state: State,
    /// The frame it was last asked for in.
    used: u64,
}

pub struct Images {
    dir: PathBuf,
    pool: Pool,
    entries: HashMap<(String, Width), Entry>,
    frame: u64,
}

impl Images {
    pub fn new(dir: PathBuf, window: Window) -> Self {
        Self {
            dir,
            pool: Pool::new("images", WORKERS, window),
            entries: HashMap::new(),
            frame: 0,
        }
    }

    /// The picture at `url` to show `width` points wide, and how opaque: it
    /// fades in once it's there. Nothing until then.
    pub fn get(
        &mut self,
        ui: &egui::Context,
        url: &str,
        width: f32,
    ) -> Option<(TextureHandle, f32)> {
        self.get_from(ui, url, None, width)
    }

    /// The same for one an extension gave the address of, with what to ask
    /// for it with.
    pub fn get_from(
        &mut self,
        ui: &egui::Context,
        url: &str,
        extension: Option<&Headers>,
        width: f32,
    ) -> Option<(TextureHandle, f32)> {
        if url.is_empty() {
            return None;
        }
        let now = ui.input(|i| i.time);
        let width = Width::fitting(width * ui.pixels_per_point());
        let entry = self
            .entries
            .entry((url.to_owned(), width))
            .or_insert_with(|| Entry {
                state: State::Failed {
                    at: f64::NEG_INFINITY,
                },
                used: 0,
            });
        entry.used = self.frame;
        if let State::Loading(task) = &entry.state
            && let Some(result) = task.take()
        {
            entry.state = match result {
                Ok(picture) => State::Ready {
                    texture: ui.load_texture(url, picture, TextureOptions::LINEAR),
                    since: now,
                },
                Err(e) => {
                    crate::log!("image: {e}");
                    State::Failed { at: now }
                }
            };
        }
        match &entry.state {
            State::Ready { texture, since } => {
                let shown = ((now - since) / FADE).min(1.0);
                if shown < 1.0 {
                    ui.request_repaint();
                }
                Some((texture.clone(), shown as f32))
            }
            State::Failed { at } if now - at > RETRY_AFTER => {
                let (path, url) = (self.dir.join(file_name(url)), url.to_owned());
                let headers = extension.cloned();
                let load = move || load(&path, &url, headers.as_ref(), width);
                entry.state = State::Loading(self.pool.run(load));
                None
            }
            State::Loading(_) | State::Failed { .. } => None,
        }
    }

    /// Forgets all of them. What's shown is read again.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Call once per frame, after drawing: forgets the pictures that haven't
    /// been shown for longest when there are too many.
    pub fn end_frame(&mut self) {
        let frame = self.frame;
        self.frame += 1;
        // One no longer wanted before it came would never be taken in.
        self.entries
            .retain(|_, e| e.used == frame || !matches!(e.state, State::Loading(_)));
        let mut hidden: Vec<(u64, usize, (String, Width))> = self
            .entries
            .iter()
            .filter(|(_, e)| e.used != frame)
            .filter_map(|(key, e)| match &e.state {
                State::Ready { texture, .. } => Some((e.used, texture.byte_size(), key.clone())),
                _ => None,
            })
            .collect();
        let mut bytes: usize = hidden.iter().map(|(_, size, _)| size).sum();
        if bytes <= KEEP_BYTES {
            return;
        }
        hidden.sort_unstable_by_key(|(used, ..)| *used);
        for (_, size, key) in hidden {
            self.entries.remove(&key);
            bytes -= size;
            if bytes <= KEEP_BYTES {
                break;
            }
        }
    }
}

/// The address of a picture that's a file here.
pub fn file_url(path: &Path) -> String {
    format!("{FILE}{}", path.display())
}

const FILE: &str = "file://";

/// The address of a picture that an extension gave, which only leads to the
/// internet.
pub fn extension_url(url: &str) -> String {
    format!("{EXTENSION}{url}")
}

const EXTENSION: &str = "extension:";

fn load(
    path: &PathBuf,
    url: &str,
    extension: Option<&Headers>,
    width: Width,
) -> Result<ColorImage> {
    if let Some(path) = url.strip_prefix(FILE).filter(|_| extension.is_none()) {
        return decode(&fs::read(path)?, width);
    }
    let fetch = || match (extension, url.strip_prefix(EXTENSION)) {
        (Some(headers), _) => extensions::picture(url, headers),
        (None, Some(url)) => extensions::picture(url, &BTreeMap::new()),
        (None, None) => http::get_bytes(url),
    };
    let bytes = kept_at(path, fetch)?;
    decode(&bytes, width).inspect_err(|_| {
        // Not a picture: rather fetch it again than keep it.
        let _ = fs::remove_file(path);
    })
}

/// A picture that's kept in `dir`, fetched the first time.
pub fn kept(dir: &Path, url: &str, fetch: impl FnOnce() -> Result<Vec<u8>>) -> Result<Vec<u8>> {
    kept_at(&dir.join(file_name(url)), fetch)
}

fn kept_at(path: &PathBuf, fetch: impl FnOnce() -> Result<Vec<u8>>) -> Result<Vec<u8>> {
    if let Ok(bytes) = fs::read(path) {
        return Ok(bytes);
    }
    let bytes = fetch()?;
    store(path, &bytes);
    Ok(bytes)
}

/// Keeps a download. Moved in place when complete, for other threads (and the
/// next start) to never see half of it.
fn store(path: &PathBuf, bytes: &[u8]) {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let temporary = path.with_extension(COUNT.fetch_add(1, Ordering::Relaxed).to_string());
    let stored = fs::write(&temporary, bytes).and_then(|()| fs::rename(&temporary, path));
    if let Err(e) = stored {
        crate::log!("image cache: {e}");
    }
}

fn decode(bytes: &[u8], Width(width): Width) -> Result<ColorImage> {
    let picture = picture::decode(bytes)?;
    let picture = if picture.width() > width {
        picture.resize(width, u32::MAX, FilterType::Triangle)
    } else {
        picture
    };
    let rgba = picture.into_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

/// A file name for an address: its FNV-1a hash, which unlike the standard
/// library's is the same in every version.
fn file_name(url: &str) -> String {
    let hash = url.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_no_larger_than_shown() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(1000, 500)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let picture = decode(png.get_ref(), Width::fitting(300.0)).unwrap();
        assert_eq!(picture.resolution(), [320, 160]);
        assert_eq!(Width::fitting(5000.0), Width(1920));
        assert!(decode(b"<html>", Width(64)).is_err());
    }

    #[test]
    fn names_files_the_same_every_time() {
        assert_eq!(file_name("a"), "af63dc4c8601ec8c");
    }
}
