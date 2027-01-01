//! Drawing rules the page renderer and the PDF export share for metafile pictures and picture
//! crops, so the two outputs draw the same file the same way.

use std::borrow::Cow;

/// The picture of a metafile, or None when its bytes can't be read as one. Three shapes real files
/// have and the reader draws wrong are put in order first ([`mended`]).
pub fn read_metafile(bytes: &[u8]) -> Option<craft_metafile::Picture> {
    craft_metafile::parse(&mended(bytes)).ok()
}

/// `bytes` with what the reader misses put in order:
///
/// - A WMF without a placeable header that saves its state before it sets its window and restores
///   it at the end: the picture took the size of the window before, one unit. The save goes.
/// - A WMF without a placeable header whose window grows upwards or to the left, with no map mode:
///   Office plays it stretched to its picture, so the window counts, and without one it was drawn
///   upside down. The mode is added.
/// - A placeable WMF inside an EMF+ picture, with its 22-byte header padded to 24: its records
///   were read two bytes early. They move up.
fn mended(bytes: &[u8]) -> Cow<'_, [u8]> {
    if matches!(bytes, [1 | 2, 0, 9, 0, ..]) {
        let mended = save_before_window(bytes).map_or(Cow::Borrowed(bytes), |at| Cow::Owned([&bytes[..at], &bytes[at + 6..]].concat()));
        return if grows_backwards(&mended) { Cow::Owned([&mended[..18], &ANISOTROPIC, &mended[18..]].concat()) } else { mended };
    }
    if bytes.get(40..44) == Some(b" EMF") { without_padding(bytes) } else { Cow::Borrowed(bytes) }
}

fn u32_at(b: &[u8], at: usize) -> Option<usize> {
    usize::try_from(u32::from_le_bytes(*b.get(at..)?.first_chunk()?)).ok()
}

/// Where the record that saves the state (META_SAVEDC, 6 bytes) is, when it comes before the one
/// that sets the window's size (META_SETWINDOWEXT).
fn save_before_window(b: &[u8]) -> Option<usize> {
    let (mut at, mut save) = (18, None);
    loop {
        let size = u32_at(b, at)?.checked_mul(2).filter(|s| *s >= 6)?;
        match b.get(at + 4..at + 6)? {
            [0x1E, 0] if size == 6 => save = save.or(Some(at)),
            [0x0C, 2] => return save,
            _ => {}
        }
        at = at.checked_add(size)?;
    }
}

/// The record that stretches the window to the picture (META_SETMAPMODE, MM_ANISOTROPIC).
const ANISOTROPIC: [u8; 8] = [4, 0, 0, 0, 3, 1, 8, 0];

/// Whether a window of a WMF (a file can set it more than once) has a negative size before any map mode.
fn grows_backwards(b: &[u8]) -> bool {
    let mut at = 18;
    while let Some(size) = u32_at(b, at).and_then(|s| s.checked_mul(2)).filter(|s| *s >= 6) {
        match b.get(at + 4..at + 6) {
            Some([0x0C, 2]) if b.get(at + 6..at + 10).is_some_and(|e| e[1] & 0x80 != 0 || e[3] & 0x80 != 0) => return true,
            Some([3, 1]) | None => return false,
            _ => {}
        }
        let Some(next) = at.checked_add(size) else { return false };
        at = next;
    }
    false
}

/// An EMF whose placeable WMFs have their header (22 bytes) followed at once by their records.
fn without_padding(bytes: &[u8]) -> Cow<'_, [u8]> {
    const KEY: [u8; 4] = [0xD7, 0xCD, 0xC6, 0x9A];
    let mut out = Cow::Borrowed(bytes);
    let mut from = 0;
    while let Some(found) = bytes.get(from..).and_then(|b| b.windows(4).position(|w| w == KEY)) {
        let header = from + found + 22;
        from += found + 4;
        // The size the WMF gives itself, in words, is 6 bytes into its own header.
        if bytes.get(header..header + 6) == Some(&[0, 0, 1, 0, 9, 0])
            && let Some(end) = u32_at(bytes, header + 8).and_then(|words| words.checked_mul(2)?.checked_add(header + 2))
            && end <= bytes.len()
        {
            out.to_mut().copy_within(header + 2..end, header);
        }
    }
    out
}

/// Most dashes and gaps one metafile stroke is split into. A path that a pen's pattern would split
/// into more draws solid.
pub const MAX_METAFILE_DASHES: f64 = 100_000.0;

/// The crop sides a picture is drawn with: each side of `crop` (left, top, right, bottom fractions
/// of the source) at least 0. A negative side draws as no crop, not as padding around the source.
pub fn crop_sides(crop: [f32; 4]) -> [f32; 4] {
    crop.map(|v| if v.is_finite() { v.max(0.0) } else { 0.0 })
}

/// The part of a picture's source that `crop` keeps, as fractions of the source: [left, top,
/// width, height] (`craft_metafile::crop_window` of [`crop_sides`]).
pub fn crop_window(crop: [f32; 4]) -> [f64; 4] {
    craft_metafile::crop_window(crop_sides(crop))
}

/// The miter limit a metafile pen is drawn with: its own when it is finite and at least 1,
/// otherwise 10.
pub fn metafile_miter_limit(limit: f32) -> f32 {
    if limit.is_finite() && limit >= 1.0 { limit } else { 10.0 }
}

/// The dash lengths (page points) a metafile pen draws a path `length` points long with, or None
/// for a solid line. `dash` is the placed pen's pattern (`craft_metafile::LineStyle::dash`, page
/// points) and `pixel` is one output pixel in points.
///
/// A cosmetic pen (`cosmetic`: width 0) has its pattern scaled so that its shortest dash or gap is
/// one pixel, at any zoom. A pattern with a negative or non-finite length draws solid, and so does
/// one whose period is shorter than a pixel or that would split the path into more than
/// [`MAX_METAFILE_DASHES`] dashes and gaps.
pub fn metafile_dashes(dash: &[f32], cosmetic: bool, pixel: f64, length: f64) -> Option<Vec<f64>> {
    if dash.is_empty() || !pixel.is_finite() || pixel <= 0.0 {
        return None;
    }
    let mut out: Vec<f64> = dash.iter().map(|d| f64::from(*d)).collect();
    if !out.iter().all(|d| d.is_finite() && *d >= 0.0) {
        return None;
    }
    if cosmetic {
        let shortest = out.iter().copied().filter(|d| *d > 0.0).fold(f64::INFINITY, f64::min);
        if !shortest.is_finite() {
            return None;
        }
        let k = pixel / shortest;
        out.iter_mut().for_each(|d| *d *= k);
    }
    let period: f64 = out.iter().sum();
    if !period.is_finite() || period < pixel {
        return None;
    }
    // Each length of the pattern starts a new dash or gap.
    let pieces = out.len() as f64 * if length.is_finite() { length.max(0.0) / period } else { f64::INFINITY };
    (pieces <= MAX_METAFILE_DASHES).then_some(out)
}

/// The alpha-weighted average color of straight RGBA pixels (transparent when there are none): a
/// metafile pattern fill whose tile is too small to show is filled with it.
pub fn metafile_average_color(px: &[u8]) -> [u8; 4] {
    let (mut r, mut g, mut b, mut a, mut n) = (0u64, 0u64, 0u64, 0u64, 0u64);
    for p in px.as_chunks::<4>().0 {
        let w = u64::from(p[3]);
        r += u64::from(p[0]) * w;
        g += u64::from(p[1]) * w;
        b += u64::from(p[2]) * w;
        a += w;
        n += 1;
    }
    if a == 0 || n == 0 {
        return [0; 4];
    }
    [(r / a) as u8, (g / a) as u8, (b / a) as u8, (a / n) as u8]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A WMF of `records` (function, parameters in words).
    fn wmf(records: &[(u16, &[u16])]) -> Vec<u8> {
        let mut words = Vec::new();
        for (function, params) in records {
            words.extend([params.len() as u16 + 3, 0, *function]);
            words.extend_from_slice(params);
        }
        words.extend([3, 0, 0]);
        let size = words.len() as u16 + 9;
        [&[1, 9, 0x300, size, 0, 1, 12, 0, 0][..], &words].concat().iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    #[test]
    fn a_wmf_that_saves_its_state_before_its_window_keeps_its_size() {
        let (window, restore, line): (_, _, (u16, &[u16])) = ((0x020C, &[50u16, 80][..]), (0x0127, &[0xFFFF][..]), (0x0213, &[40, 60]));
        let plain = read_metafile(&wmf(&[window, line])).expect("read");
        let saved = read_metafile(&wmf(&[(0x001E, &[]), window, line, restore])).expect("read");
        assert_eq!((saved.width, saved.height), (plain.width, plain.height));
        assert_eq!(saved.items.len(), plain.items.len());
    }

    #[test]
    fn a_wmf_whose_window_grows_upwards_is_not_upside_down() {
        let (window, lines): (_, [(u16, &[u16]); 2]) =
            ((0x020C, &[0u16.wrapping_sub(50), 80][..]), [(0x0214, &[0, 0]), (0x0213, &[0u16.wrapping_sub(10), 60])]);
        let with_mode = read_metafile(&wmf(&[(0x0103, &[8]), window, lines[0], lines[1]])).expect("read");
        let without = read_metafile(&wmf(&[window, lines[0], lines[1]])).expect("read");
        assert_eq!(format!("{without:?}"), format!("{with_mode:?}"));
        assert!(!without.items.is_empty());
    }

    #[test]
    fn a_padded_placeable_header_is_followed_by_its_records() {
        let inner = wmf(&[(0x020C, &[50, 80]), (0x0213, &[40, 60])]);
        let mut header = vec![0xD7, 0xCD, 0xC6, 0x9A];
        header.resize(22, 7);
        let mut emf = vec![0; 40];
        emf.extend(*b" EMF");
        emf.extend(&header);
        let close = [&emf[..], &inner, &[5, 5]].concat();
        let padded = [&emf[..], &[0, 0], &inner].concat();
        assert_eq!(*mended(&close), close[..]);
        let moved = mended(&padded);
        assert_eq!((moved.len(), &moved[..close.len() - 2]), (padded.len(), &close[..close.len() - 2]));
    }

    #[test]
    fn hostile_sizes_change_nothing() {
        let mut short = wmf(&[(0x001E, &[]), (0x020C, &[50, 80])]);
        short[18..22].fill(0xFF);
        assert_eq!(*mended(&short), short[..]);
        let mut emf = vec![0; 40];
        emf.extend(*b" EMF");
        emf.extend([0xD7, 0xCD, 0xC6, 0x9A]);
        emf.resize(emf.len() + 18, 0);
        emf.extend([0, 0, 1, 0, 9, 0, 0, 3, 0xFF, 0xFF, 0xFF, 0xFF]);
        assert_eq!(*mended(&emf), emf[..]);
    }
}
