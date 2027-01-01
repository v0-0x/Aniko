//! The pages of the chapter that's open: what's near is loaded, what's far
//! only kept as it came.

use std::ops::Range;
use std::sync::Arc;

use egui::{Color32, ColorImage, Rect, TextureFilter, TextureHandle, TextureOptions, pos2, vec2};
use image::RgbaImage;
use image::imageops::FilterType;

use crate::desktop::Window;
use crate::jobs::{Pool, Task};
use crate::manga::{Page, PageLook};
use crate::util::{Result, picture};

const WORKERS: usize = 4;
/// Long pages are cut up: no graphics card takes a picture of any height.
const TILE: usize = 2048;

/// Smooth when it's shown much smaller, too.
const OPTIONS: TextureOptions = TextureOptions {
    mipmap_mode: Some(TextureFilter::Linear),
    ..TextureOptions::LINEAR
};

/// A page as it comes off a worker.
struct Loaded {
    bytes: Arc<Vec<u8>>,
    look: PageLook,
    tiles: Vec<ColorImage>,
}

enum State {
    Idle,
    Loading(Task<Result<Loaded>>),
    /// The page's tiles, from its top to its bottom.
    Ready(Vec<TextureHandle>),
    Failed(String),
}

struct Sheet {
    page: Page,
    /// Kept while the chapter is open: links to pages stop working.
    bytes: Option<Arc<Vec<u8>>>,
    look: Option<PageLook>,
    state: State,
}

pub struct Sheets {
    sheets: Vec<Sheet>,
    pool: Pool,
    /// The largest picture the graphics card takes.
    max_side: usize,
}

impl Sheets {
    pub fn new(ui: &egui::Context, window: Window, pages: Vec<Page>) -> Self {
        let sheet = |page| Sheet {
            page,
            bytes: None,
            look: None,
            state: State::Idle,
        };
        Self {
            sheets: pages.into_iter().map(sheet).collect(),
            pool: Pool::new("pages", WORKERS, window),
            max_side: ui.input(|i| i.max_texture_side),
        }
    }

    pub fn len(&self) -> usize {
        self.sheets.len()
    }

    /// What a page looks like, once it has loaded.
    pub fn look(&self, index: usize) -> Option<PageLook> {
        self.sheets.get(index)?.look
    }

    /// Its width over its height, or a page's usual one until that's known.
    pub fn ratio(&self, index: usize) -> f32 {
        self.look(index).map_or(0.7, |look| look.ratio)
    }

    pub fn is_ready(&self, index: usize) -> bool {
        let state = self.sheets.get(index).map(|sheet| &sheet.state);
        matches!(state, Some(State::Ready(_)))
    }

    /// Takes in the pages that came.
    pub fn update(&mut self, ui: &egui::Context) {
        for sheet in &mut self.sheets {
            let State::Loading(task) = &sheet.state else {
                continue;
            };
            let Some(result) = task.take() else {
                continue;
            };
            sheet.state = match result {
                Ok(loaded) => {
                    sheet.bytes = Some(loaded.bytes);
                    sheet.look = Some(loaded.look);
                    let upload = |tile| ui.load_texture("page", tile, OPTIONS);
                    State::Ready(loaded.tiles.into_iter().map(upload).collect())
                }
                Err(e) => State::Failed(e.0),
            };
        }
    }

    /// Loads these pages, in this order, unless they're there.
    pub fn want(&mut self, pages: impl IntoIterator<Item = usize>) {
        for index in pages {
            let Some(sheet) = self.sheets.get_mut(index) else {
                continue;
            };
            if matches!(sheet.state, State::Idle) {
                let (page, bytes, max) = (sheet.page.clone(), sheet.bytes.clone(), self.max_side);
                sheet.state = State::Loading(self.pool.run(move || load(&page, bytes, max)));
            }
        }
    }

    /// Loads those of these pages it isn't known of what they look like.
    pub fn want_looks(&mut self, pages: Range<usize>) {
        let unknown: Vec<usize> = pages.filter(|index| self.look(*index).is_none()).collect();
        self.want(unknown);
    }

    /// Lets go of the pictures of the pages that aren't in `near`.
    pub fn keep(&mut self, near: Range<usize>) {
        for (index, sheet) in self.sheets.iter_mut().enumerate() {
            if !near.contains(&index) && matches!(sheet.state, State::Ready(_)) {
                sheet.state = State::Idle;
            }
        }
    }

    /// Paints a page in `rect`. Until it's there, that it's coming; and if it
    /// isn't, why, with a word to try again.
    pub fn show(&mut self, ui: &mut egui::Ui, index: usize, rect: Rect) {
        let Some(sheet) = self.sheets.get_mut(index) else {
            return;
        };
        match &sheet.state {
            State::Ready(tiles) => paint(ui, tiles, rect),
            State::Failed(why) => {
                let text = format!("Page {} didn't load: {why}\nClick to try again", index + 1);
                let color = Color32::from_white_alpha(170);
                let font = crate::ui::theme::sans(13.5);
                let width = rect.width() - 24.0;
                let text = ui.painter().layout(text, font, color, width);
                let place = Rect::from_center_size(rect.center(), text.size());
                ui.painter().galley(place.min, text, color);
                let id = ui.scope_id().with(("page", index));
                if ui.interact(place, id, egui::Sense::click()).clicked() {
                    sheet.state = State::Idle;
                    ui.ctx().request_repaint();
                }
            }
            State::Idle | State::Loading(_) => {
                super::paint_loading(ui, rect);
            }
        }
    }
}

fn paint(ui: &egui::Ui, tiles: &[TextureHandle], rect: Rect) {
    let total: f32 = tiles.iter().map(|tile| tile.resolution_vec2().y).sum();
    let scale = rect.height() / total.max(1.0);
    let pixels = ui.pixels_per_point();
    // On whole pixels, for nothing to show between two tiles.
    let snap = |y: f32| (y * pixels).round() / pixels;
    let mut top = rect.top();
    for tile in tiles {
        let bottom = top + tile.resolution_vec2().y * scale;
        let place = Rect::from_min_max(
            pos2(rect.left(), snap(top)),
            pos2(rect.right(), snap(bottom)),
        );
        let all = Rect::from_min_size(pos2(0.0, 0.0), vec2(1.0, 1.0));
        if ui.is_rect_visible(place) {
            ui.painter().image(tile.id(), place, all, Color32::WHITE);
        }
        top = bottom;
    }
}

fn load(page: &Page, bytes: Option<Arc<Vec<u8>>>, max_side: usize) -> Result<Loaded> {
    let bytes = match bytes {
        Some(bytes) => bytes,
        None => Arc::new(page.load()?),
    };
    let mut picture = picture::decode(&bytes)?.into_rgba8();
    let look = PageLook::at(&picture);
    if picture.width() as usize > max_side {
        let height = (max_side as f32 / look.ratio) as u32;
        picture = image::imageops::resize(&picture, max_side as u32, height, FilterType::Triangle);
    }
    let tiles = tiles(&picture, TILE.min(max_side));
    Ok(Loaded { bytes, look, tiles })
}

fn tiles(picture: &RgbaImage, height: usize) -> Vec<ColorImage> {
    let width = picture.width() as usize;
    let row = width * 4;
    let tile = |part: &[u8]| ColorImage::from_rgba_unmultiplied([width, part.len() / row], part);
    picture.as_raw().chunks(row * height).map(tile).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_long_pages_up() {
        let picture = RgbaImage::from_fn(10, 250, |_, y| image::Rgba([y as u8, 0, 0, 255]));
        let tiles = tiles(&picture, 100);
        let sizes: Vec<_> = tiles.iter().map(|tile| tile.resolution()).collect();
        assert_eq!(sizes, [[10, 100], [10, 100], [10, 50]]);
        assert_eq!(tiles[2].pixels()[0].r(), 200);
    }

    #[test]
    fn a_page_whose_look_is_known_isnt_loaded_for_it_again() {
        let pages = (0..2).map(|n| Page::File("/none.cbz".into(), n)).collect();
        let mut sheets = Sheets::new(&egui::Context::default(), Window::default(), pages);
        sheets.sheets[0].look = Some(PageLook::at(&RgbaImage::new(2, 3)));
        sheets.want_looks(0..2);
        assert!(matches!(sheets.sheets[0].state, State::Idle));
        assert!(matches!(sheets.sheets[1].state, State::Loading(_)));
    }
}
