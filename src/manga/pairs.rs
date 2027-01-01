//! Which pages of a manga show side by side.

use image::RgbaImage;

/// How much of the page's edges is looked at, in rows.
const ROWS: u32 = 200;
/// Darker than this is ink.
const PAPER: u32 = 235;

/// What a page's picture tells about it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PageLook {
    /// Width over height.
    pub ratio: f32,
    /// Where its art runs off the page: above 0 the left edge, below 0 the
    /// right one, 0 both or neither. In print that's the outer edge, so a
    /// page whose art runs off on the left is the left one of two.
    pub edge: f32,
    /// A low strip with an ad or credits: left out of the pages.
    pub is_banner: bool,
}

impl PageLook {
    pub fn at(picture: &RgbaImage) -> Self {
        let (width, height) = picture.dimensions();
        let ratio = width as f32 / height.max(1) as f32;
        let mut edge = 0.0;
        if ratio <= 1.0 && width >= 8 {
            // Just inside the picture's own border.
            let inset = (width as f32 * 0.004).round() as u32 + 1;
            let difference = ink(picture, inset) - ink(picture, width - 1 - inset);
            if difference.abs() >= 0.1 {
                edge = difference;
            }
        }
        Self {
            ratio,
            edge,
            is_banner: ratio > 2.5 && height < 600,
        }
    }

    /// A strip rather than a page: a slice of one (some sites cut pages up),
    /// a banner, or a webtoon's long picture.
    pub fn is_strip(&self) -> bool {
        self.ratio > 2.5 || self.ratio < 0.4
    }

    /// Wider than it's tall: two pages already.
    fn is_wide(&self) -> bool {
        self.ratio > 1.0
    }
}

/// How much of a column is ink, 0 to 1.
fn ink(picture: &RgbaImage, x: u32) -> f32 {
    let height = picture.height();
    let is_inked = |row: &u32| {
        let start = row * height / ROWS;
        let end = ((row + 1) * height / ROWS).clamp(start + 1, height.max(start + 1));
        let green = (start..end).map(|y| u32::from(picture.get_pixel(x, y.min(height - 1))[1]));
        green.sum::<u32>() / (end - start) < PAPER
    };
    (0..ROWS).filter(is_inked).count() as f32 / ROWS as f32
}

/// Pairs pages like the printed book. A page wider than it's tall stays
/// alone, and so does the first one (the cover). What's between is paired so
/// that art running off a page does so on the outside: a credits page or a
/// colour page put in by whoever scanned it would shift every pair after it
/// by one, and split art drawn across two pages. Without such art to tell, a
/// page left over is the first after the cover or a wide page, since the one
/// before a wide page is always a second.
///
/// `ids` are the pages' numbers, and `look` what's known of each by now.
/// `is_shifted` pairs them the other way round, for when that's wrong.
pub fn pair_up(
    ids: &[usize],
    look: impl Fn(usize) -> Option<PageLook>,
    is_rtl: bool,
    is_shifted: bool,
) -> Vec<Vec<usize>> {
    let count = ids.len();
    let looks: Vec<PageLook> = ids.iter().map(|id| look(*id).unwrap_or_default()).collect();
    let is_wide = |k: usize| looks.get(k).is_some_and(PageLook::is_wide);
    // Above 0: the second page of a pair; below 0: the first.
    let second = |k: usize| looks[k].edge * if is_rtl { 1.0 } else { -1.0 };
    let starts = |k: usize| k == 0 || is_wide(k - 1);
    // What it costs to leave a page alone, and to pair it with the next.
    let alone = |k: usize| {
        if is_wide(k) || k == 0 || k == count - 1 {
            0.0
        } else if k == 1 || starts(k) {
            0.3
        } else {
            1.5
        }
    };
    let paired = |k: usize| {
        if k + 1 >= count || is_wide(k) || is_wide(k + 1) {
            return f32::INFINITY;
        }
        let covers = if k == 0 && second(0) >= 0.0 { 0.4 } else { 0.0 };
        covers + second(k).max(0.0) + (-second(k + 1)).max(0.0)
    };
    // The least all pages from `k` on cost, from the last to the first.
    let mut best = vec![0.0_f32; count + 2];
    let mut is_pair = vec![false; count];
    for k in (0..count).rev() {
        let (one, two) = (alone(k) + best[k + 1], paired(k) + best[k + 2]);
        is_pair[k] = two <= one;
        best[k] = one.min(two);
    }

    let mut spreads = Vec::with_capacity(count);
    // Where the pages since the last wide one start, and whether by a pair.
    let (mut start, mut by_pair) = (0, false);
    let mut k = 0;
    while k < count {
        if starts(k) {
            (start, by_pair) = (k, is_pair[k]);
        }
        let takes_two = if is_shifted {
            let can_pair = !is_wide(k) && k + 1 < count && !is_wide(k + 1);
            can_pair && (k > start || !by_pair)
        } else {
            is_pair[k]
        };
        let end = if takes_two { k + 2 } else { k + 1 };
        spreads.push(ids[k..end].to_vec());
        k = end;
    }
    spreads
}

#[cfg(test)]
mod tests {
    use image::Rgba;

    use super::*;

    const PAGE: PageLook = PageLook {
        ratio: 0.7,
        edge: 0.0,
        is_banner: false,
    };
    const WIDE: PageLook = PageLook { ratio: 1.4, ..PAGE };
    const LEFT: PageLook = PageLook { edge: 0.8, ..PAGE };
    const RIGHT: PageLook = PageLook { edge: -0.8, ..PAGE };

    fn spreads(looks: &[PageLook], is_rtl: bool, is_shifted: bool) -> Vec<Vec<usize>> {
        let ids: Vec<usize> = (0..looks.len()).collect();
        pair_up(&ids, |i| Some(looks[i]), is_rtl, is_shifted)
    }

    #[test]
    fn keeps_the_cover_alone() {
        assert_eq!(
            spreads(&[PAGE; 6], true, false),
            [vec![0], vec![1, 2], vec![3, 4], vec![5]]
        );
        assert_eq!(
            spreads(&[PAGE; 5], true, true),
            [vec![0, 1], vec![2, 3], vec![4]]
        );
        assert!(spreads(&[], true, false).is_empty());
    }

    #[test]
    fn keeps_wide_pages_alone() {
        // The page left over is the one after the cover, not before the wide.
        let pages = [PAGE, PAGE, PAGE, PAGE, WIDE, PAGE, PAGE];
        assert_eq!(
            spreads(&pages, true, false),
            [vec![0], vec![1], vec![2, 3], vec![4], vec![5, 6]]
        );
    }

    #[test]
    fn art_runs_off_on_the_outside() {
        // A page put in after the cover: right to left, the first of a pair
        // is on the right.
        let pages = [PAGE, PAGE, RIGHT, LEFT, RIGHT, LEFT];
        let expected = [vec![0], vec![1], vec![2, 3], vec![4, 5]];
        assert_eq!(spreads(&pages, true, false), expected);
        // Left to right it's the other way round.
        let pages = [PAGE, PAGE, LEFT, RIGHT, LEFT, RIGHT];
        assert_eq!(spreads(&pages, false, false), expected);
    }

    #[test]
    fn sees_where_art_runs_off() {
        let page = |x: std::ops::Range<u32>| {
            RgbaImage::from_fn(700, 1000, |at, _| {
                let is_ink = x.contains(&at);
                Rgba([if is_ink { 20 } else { 255 }; 4])
            })
        };
        assert!(PageLook::at(&page(0..300)).edge > 0.9);
        assert!(PageLook::at(&page(400..700)).edge < -0.9);
        assert_eq!(PageLook::at(&page(100..600)).edge, 0.0);
        assert_eq!(PageLook::at(&page(0..700)).edge, 0.0);
        assert!(PageLook::at(&RgbaImage::new(1200, 300)).is_banner);
        assert!(PageLook::at(&RgbaImage::new(800, 9000)).is_strip());
        assert_eq!(PageLook::at(&RgbaImage::new(1, 1)).ratio, 1.0);
    }
}
