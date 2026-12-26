//! Reads the picture `screenshot-raw` answers with: for an mpv that was built
//! without what writes one to a file.

use std::ffi::CStr;
use std::slice;

use image::RgbaImage;

use super::ffi::{self, Node};

/// Far more than any video is wide or high.
const LARGEST: usize = 1 << 15;

/// # Safety
/// `node` is one mpv made, with everything it points to still there.
pub(super) unsafe fn read(node: &Node) -> Option<RgbaImage> {
    let number = |name| {
        // SAFETY: as this function's.
        let node = unsafe { entry(node, name) }.filter(|n| n.format == ffi::FORMAT_INT64)?;
        // SAFETY: a number, by its format.
        let number = unsafe { node.data.number };
        usize::try_from(number).ok().filter(|n| *n <= LARGEST * 8)
    };
    let (width, height, stride) = (number(c"w")?, number(c"h")?, number(c"stride")?);
    // SAFETY: as this function's.
    let data = unsafe { entry(node, c"data") }.filter(|n| n.format == ffi::FORMAT_BYTE_ARRAY)?;
    // SAFETY: an array of bytes, by its format.
    let bytes = unsafe {
        let bytes = &*data.data.bytes;
        slice::from_raw_parts(bytes.data.cast::<u8>(), bytes.size)
    };
    to_rgba(bytes, width, height, stride)
}

/// The value called `name` in a map.
///
/// # Safety
/// As for [`read`].
unsafe fn entry<'n>(map: &'n Node, name: &CStr) -> Option<&'n Node> {
    if map.format != ffi::FORMAT_NODE_MAP {
        return None;
    }
    // SAFETY: a map, by its format: as many keys as values.
    unsafe {
        let list = &*map.data.list;
        let count = usize::try_from(list.num).ok().filter(|n| *n > 0)?;
        let keys = slice::from_raw_parts(list.keys, count);
        let at = keys.iter().position(|key| CStr::from_ptr(*key) == name)?;
        Some(&slice::from_raw_parts(list.values, count)[at])
    }
}

/// From rows of blue, green, red and nothing, `stride` bytes apart.
fn to_rgba(bytes: &[u8], width: usize, height: usize, stride: usize) -> Option<RgbaImage> {
    if width == 0 || width > LARGEST || height > LARGEST || stride < width * 4 {
        return None;
    }
    let mut pixels = Vec::with_capacity(width * height * 4);
    for row in 0..height {
        let row = bytes.get(row * stride..)?.get(..width * 4)?;
        for [blue, green, red, _] in row.as_chunks().0 {
            pixels.extend([*red, *green, *blue, 255]);
        }
    }
    RgbaImage::from_raw(width as u32, height as u32, pixels)
}

#[cfg(test)]
mod tests {
    use std::ffi::{c_int, c_void};
    use std::ptr;

    use super::*;
    use crate::player::window::ffi::NodeData;

    fn number(number: i64) -> Node {
        Node {
            data: NodeData { number },
            format: ffi::FORMAT_INT64,
        }
    }

    #[test]
    fn reads_what_mpv_answers() {
        let mut pixels = [
            1_u8, 2, 3, 0, 4, 5, 6, 0, 9, 9, 7, 8, 9, 0, 1, 1, 1, 0, 9, 9,
        ];
        let mut bytes = ffi::ByteArray {
            data: pixels.as_mut_ptr().cast::<c_void>(),
            size: pixels.len(),
        };
        let data = Node {
            data: NodeData {
                bytes: ptr::from_mut(&mut bytes),
            },
            format: ffi::FORMAT_BYTE_ARRAY,
        };
        let mut values = [number(2), number(2), number(10), data];
        let mut keys = [c"w", c"h", c"stride", c"data"].map(CStr::as_ptr);
        let mut list = ffi::NodeList {
            num: values.len() as c_int,
            values: values.as_mut_ptr(),
            keys: keys.as_mut_ptr(),
        };
        let map = Node {
            data: NodeData {
                list: ptr::from_mut(&mut list),
            },
            format: ffi::FORMAT_NODE_MAP,
        };
        // SAFETY: made like mpv makes them, above.
        let picture = unsafe { read(&map) }.unwrap();
        assert_eq!(picture.dimensions(), (2, 2));
        assert_eq!(picture.get_pixel(1, 0).0, [6, 5, 4, 255]);
        assert_eq!(picture.get_pixel(0, 1).0, [9, 8, 7, 255]);
        // SAFETY: a number isn't followed anywhere.
        assert!(unsafe { read(&number(1)) }.is_none());
    }

    #[test]
    fn does_not_read_past_the_end() {
        assert!(to_rgba(&[0; 30], 2, 4, 8).is_none());
        assert!(to_rgba(&[0; 64], 4, 2, 8).is_none());
        assert!(to_rgba(&[0; 64], 0, 2, 8).is_none());
    }
}
