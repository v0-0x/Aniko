//! Reading pictures, of all kinds sites have them in.

use avif_decode::{Decoder, Image};
use avif_parse::AvifData;
use image::{DynamicImage, RgbaImage};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg;

use super::{Error, Result};

/// The most pixels an AVIF picture may have: small files can be of huge ones.
const MAX_PIXELS: u64 = 100_000_000;

pub fn decode(bytes: &[u8]) -> Result<DynamicImage> {
    let picture = if is_avif(bytes) {
        decode_avif(bytes)
    } else if is_svg(bytes) {
        decode_svg(bytes)
    } else {
        image::load_from_memory(bytes).map_err(|e| e.to_string())
    };
    picture.map_err(|e| Error(format!("the picture can't be read ({e})")))
}

pub fn is_avif(bytes: &[u8]) -> bool {
    matches!(bytes.get(4..12), Some(b"ftypavif" | b"ftypavis"))
}

pub fn is_svg(bytes: &[u8]) -> bool {
    let start = bytes.trim_ascii_start();
    start.starts_with(b"<svg") || start.starts_with(b"<?xml")
}

/// Drawn large enough for an icon, whatever size it's meant to have.
fn decode_svg(bytes: &[u8]) -> Result<DynamicImage, String> {
    const SIZE: f32 = 256.0;
    // What it leads to isn't loaded.
    let resolvers = usvg::Resolvers {
        image_href: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _, _| None),
            resolve_string: Box::new(|_, _, _| None),
        },
    };
    let options = usvg::Options::default();
    let tree = usvg::Tree::from_data(bytes, &options, &resolvers).map_err(|e| e.to_string())?;
    let size = tree.size();
    let scale = SIZE / size.width().max(size.height());
    let (width, height) = (size.width() * scale, size.height() * scale);
    let (width, height) = (width.ceil() as u32, height.ceil() as u32);
    let mut drawn = Pixmap::new(width, height).ok_or("it has no size")?;
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut drawn.as_mut(),
    );
    let pixels = drawn.pixels().iter().map(|pixel| {
        let pixel = pixel.demultiply();
        [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]
    });
    let picture = rgba(width as usize, height as usize, pixels);
    picture.ok_or_else(|| "it can't be drawn".to_owned())
}

fn decode_avif(bytes: &[u8]) -> Result<DynamicImage, String> {
    let about = AvifData::from_reader(&mut &*bytes).map_err(|e| e.to_string())?;
    let size = about.primary_item_metadata().map_err(|e| e.to_string())?;
    let (width, height) = (size.max_frame_width.get(), size.max_frame_height.get());
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err("it's too large".to_owned());
    }
    let decoder = Decoder::from_avif(bytes).map_err(|e| e.to_string())?;
    let high = |value: u16| (value >> 8) as u8;
    let picture = match decoder.to_image().map_err(|e| e.to_string())? {
        Image::Rgb8(p) => {
            let pixels = p.pixels().map(|p| [p.r, p.g, p.b, 255]);
            rgba(p.width(), p.height(), pixels)
        }
        Image::Rgba8(p) => {
            let pixels = p.pixels().map(|p| [p.r, p.g, p.b, p.a]);
            rgba(p.width(), p.height(), pixels)
        }
        Image::Gray8(p) => {
            let pixels = p.pixels().map(|p| p.value());
            rgba(p.width(), p.height(), pixels.map(|v| [v, v, v, 255]))
        }
        Image::Rgb16(p) => {
            let pixels = p.pixels().map(|p| [high(p.r), high(p.g), high(p.b), 255]);
            rgba(p.width(), p.height(), pixels)
        }
        Image::Rgba16(p) => {
            let pixels = p.pixels();
            let pixels = pixels.map(|p| [high(p.r), high(p.g), high(p.b), high(p.a)]);
            rgba(p.width(), p.height(), pixels)
        }
        Image::Gray16(p) => {
            let pixels = p.pixels().map(|p| high(p.value()));
            rgba(p.width(), p.height(), pixels.map(|v| [v, v, v, 255]))
        }
    };
    picture.ok_or_else(|| "it isn't as large as it says".to_owned())
}

fn rgba(
    width: usize,
    height: usize,
    pixels: impl Iterator<Item = [u8; 4]>,
) -> Option<DynamicImage> {
    let bytes = pixels.flatten().collect();
    let picture = RgbaImage::from_raw(width as u32, height as u32, bytes)?;
    Some(DynamicImage::ImageRgba8(picture))
}

#[cfg(test)]
mod tests {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;

    use super::*;

    #[test]
    fn reads_avif() {
        let bytes = STANDARD.decode(PICTURE).unwrap();
        let picture = decode(&bytes).unwrap().into_rgba8();
        assert_eq!((picture.width(), picture.height()), (8, 4));
        let [r, g, b, a] = picture.get_pixel(1, 1).0;
        assert!(r > 220 && g < 40 && b < 40 && a == 255, "{r} {g} {b} {a}");
        assert!(decode(&bytes[..bytes.len() / 2]).is_err());
        assert!(decode(b"\0\0\0\x20ftypavif\0").is_err());
    }

    #[test]
    fn reads_svg() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2">
            <rect width="4" height="2" fill="#00ff00"/></svg>"##;
        let picture = decode(svg).unwrap().into_rgba8();
        assert_eq!((picture.width(), picture.height()), (256, 128));
        assert_eq!(picture.get_pixel(100, 60).0, [0, 255, 0, 255]);
    }

    /// Eight by four red pixels.
    const PICTURE: &str = "AAAAIGZ0eXBhdmlmAAAAAGF2aWZtaWYxbWlhZk1BMUIAAADrbWV0YQAAAAAAAAAhaGRscgAAAAAAAAAAcGljdAAAAAAAAAAAAAAAAAAAAAAOcGl0bQAAAAAAAQAAAB5pbG9jAAAAAEQAAAEAAQAAAAEAAAETAAAAKQAAAChpaW5mAAAAAAABAAAAGmluZmUCAAAAAAEAAGF2MDFDb2xvcgAAAABqaXBycAAAAEtpcGNvAAAAFGlzcGUAAAAAAAAACAAAAAQAAAAQcGl4aQAAAAADCAgIAAAADGF2MUOBAAwAAAAAE2NvbHJuY2x4AAEADQAGgAAAABdpcG1hAAAAAAAAAAEAAQQBAoMEAAAAMW1kYXQSAAoIGAh+0QENBoQyGxXHh4ZlQooovlAAAABIV08s1jFy+IshTn5ERg==";
}
