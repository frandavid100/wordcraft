//! Which part of a page an edit changed, and drawing only that part.
//!
//! A key usually changes one line, so a window that keeps a page's raster only needs that line
//! again, or the end of it. [`PageDraws`] keeps what a page draws; [`PageDraws::changed_since`]
//! compares it with what the page drew before and gives the part to draw again with [`render_part`].

use super::*;
use std::sync::Arc;

/// Everything a page draws, as the renderer takes it.
#[derive(Clone, Debug)]
pub struct PageDraws {
    pub(crate) layers: [(f32, Vec<Draw>); 2],
    /// The page's size and text area, which place the background picture and the watermark.
    frame: [f32; 7],
    /// The paper and what is drawn on it under the layers.
    paper: Rgb,
    page_picture: Option<wordcraft_doc::PagePicture>,
    watermark: Option<wordcraft_doc::Watermark>,
    /// The document's pictures: one replaced under its old name draws differently.
    media: Vec<Arc<Vec<u8>>>,
}

/// What differs between two drawings of a page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PageChange {
    /// Nothing: a raster of the old one still shows the page.
    None,
    /// Only what lies in this rectangle (page points). It is as high as the lines that change,
    /// whichever their letters are.
    Part(wordcraft_geom::Rect),
    /// Anything: the page has to be drawn whole.
    All,
}

impl PageDraws {
    pub fn of(doc: &Document, page: &Page, opts: &RenderOptions) -> Self {
        let b = page.body;
        Self {
            layers: page_layers(doc, page, &opts.display),
            frame: [page.w, page.h, page.markup, b.x, b.y, b.w, b.h],
            paper: opts.paper_of(doc),
            page_picture: doc.settings.page_picture.clone(),
            watermark: doc.settings.watermark.clone(),
            media: doc.media.values().cloned().collect(),
        }
    }

    /// Let go of the decoded pictures of `doc` that none of the `shown` pages draws: tens of
    /// megabytes after going through a document with photos. They are decoded again when drawn.
    /// For an app that has had nothing to draw for a while.
    pub fn keep_only_pictures_of<'a>(doc: &Document, shown: impl Iterator<Item = &'a PageDraws>) {
        let draws = shown.flat_map(|page| page.layers.iter().flat_map(|(_, draws)| draws));
        crate::media::keep_pictures(doc, draws, doc.settings.page_picture.as_ref().map(|p| p.media.as_str()));
    }

    /// What `self` draws differently from `old`. Both must come from the same document with the
    /// same options.
    pub fn changed_since(&self, old: &PageDraws) -> PageChange {
        if self.frame != old.frame || self.paper != old.paper || self.page_picture != old.page_picture || self.watermark != old.watermark {
            return PageChange::All;
        }
        if self.media.len() != old.media.len() || !self.media.iter().zip(&old.media).all(|(a, b)| Arc::ptr_eq(a, b)) {
            return PageChange::All;
        }
        let mut part: Option<kurbo::Rect> = None;
        for ((alpha, new), (old_alpha, old)) in self.layers.iter().zip(&old.layers) {
            if alpha != old_alpha {
                return PageChange::All;
            }
            // What comes before and after the edit is drawn as it was, in the same order.
            let first = new.iter().zip(old).take_while(|(a, b)| a == b).count();
            let (new, old) = (new.get(first..).unwrap_or_default(), old.get(first..).unwrap_or_default());
            let last = new.iter().rev().zip(old.iter().rev()).take_while(|(a, b)| a == b).count();
            let ends = [new, old].map(|d| d.get(..d.len() - last).unwrap_or_default());
            // The first of them is often the same text with more letters, or others, at its end.
            let kept = match ends {
                [[a, ..], [b, ..]] => glyphs_kept(a, b),
                _ => 0,
            };
            for draws in ends {
                for (i, d) in draws.iter().enumerate() {
                    let Some(place) = drawn_part(d, if i == 0 { kept } else { 0 }) else { return PageChange::All };
                    if place.y0 < place.y1 {
                        part = Some(part.map_or(place, |p| p.union(place)));
                    }
                }
            }
        }
        match part {
            None => PageChange::None,
            Some(p) if p.is_finite() => PageChange::Part(wordcraft_geom::Rect::new(p.x0 as f32, p.y0 as f32, p.width() as f32, p.height() as f32)),
            Some(_) => PageChange::All,
        }
    }
}

/// How many glyphs at the start of two runs of text are drawn the same.
fn glyphs_kept(a: &Draw, b: &Draw) -> usize {
    let (
        Draw::Glyphs { face, size, glyphs, color, alpha, synth_bold, synth_italic, text_bg, x_scale, .. },
        Draw::Glyphs {
            face: face_b,
            size: size_b,
            glyphs: glyphs_b,
            color: color_b,
            alpha: alpha_b,
            synth_bold: bold_b,
            synth_italic: italic_b,
            text_bg: text_bg_b,
            x_scale: x_scale_b,
            ..
        },
    ) = (a, b)
    else {
        return 0;
    };
    let alike = face == face_b
        && (size, alpha, x_scale) == (size_b, alpha_b, x_scale_b)
        && (color, text_bg) == (color_b, text_bg_b)
        && (synth_bold, synth_italic) == (bold_b, italic_b);
    if alike { glyphs.iter().zip(glyphs_b).take_while(|(a, b)| a == b).count() } else { 0 }
}

/// The box of a glyph's ink from its pen position, in font units with down positive; `None`
/// without ink. Kept, as a line has the same few letters again and again and each outline is
/// walked whole.
fn ink(face: &wordcraft_fonts::FaceRef, gid: u32) -> Option<kurbo::Rect> {
    /// More than the letters of a page in all its fonts.
    const KEPT: usize = 4096;
    type Inks = std::collections::HashMap<(u32, u32), Option<kurbo::Rect>>;
    thread_local! {
        static INKS: std::cell::RefCell<Inks> = std::cell::RefCell::default();
    }
    INKS.with_borrow_mut(|inks| {
        if inks.len() > KEPT {
            inks.clear();
        }
        *inks.entry((face.id(), gid)).or_insert_with(|| {
            let outline = FontDb::global().outline(face, gid);
            // Outlines are already the right way up for the page: down is positive.
            (!outline.elements().is_empty()).then(|| kurbo::Shape::bounding_box(&*outline))
        })
    })
}

/// Where `it` leaves ink, with room to spare: across, that of text only from glyph `kept` on.
/// `None` when only the renderer can tell (effects, turned and clipped content).
fn drawn_part(it: &Draw, kept: usize) -> Option<kurbo::Rect> {
    match it {
        Draw::Glyphs { face, size, glyphs, x_scale, .. } => {
            let size = f64::from(*size);
            // Bold and smoothing thicken an outline, a baseline moves to a whole pixel, and
            // slanted letters lean out of their place.
            let (room, lean) = (size * 0.1 + 1.0, size * 0.4 + 1.0);
            let k = size / face.upem.max(1.0);
            let stretch = f64::from(*x_scale).max(0.0);
            let colour = face.has_color_glyphs();
            let (mut across, mut rows) = ((f64::INFINITY, f64::NEG_INFINITY), (f64::INFINITY, f64::NEG_INFINITY));
            for (i, &(gid, x, y)) in glyphs.iter().enumerate() {
                let (x, y) = (f64::from(x), f64::from(y));
                let ink = if colour {
                    kurbo::Rect::new(-size * 2.0, -size * 2.0, size * 2.0, size * 2.0)
                } else {
                    let Some(b) = ink(face, gid) else { continue };
                    b.scale_from_origin(k)
                };
                rows = (rows.0.min(y + ink.y0 - room), rows.1.max(y + ink.y1 + room));
                if i >= kept {
                    across = (across.0.min(x + ink.x0 * stretch - lean), across.1.max(x + ink.x1 * stretch + lean));
                }
            }
            // Text without ink, such as spaces, changes nothing.
            if rows.0 >= rows.1 {
                return Some(kurbo::Rect::ZERO);
            }
            // Every letter is as it was, and nothing else can tell where: the end of the text.
            if across.0 >= across.1 {
                let end = glyphs.last().map_or(0.0, |g| f64::from(g.1));
                across = (end, end);
            }
            Some(kurbo::Rect::new(across.0, rows.0, across.1, rows.1))
        }
        Draw::Fill { rect, .. } => Some(kurbo_rect(rect).inflate(1.0, 1.0)),
        Draw::Line { x0, y0, x1, y1, width, .. } => {
            let room = f64::from(*width).abs() * 4.0 + 2.0;
            Some(kurbo::Rect::from_points((f64::from(*x0), f64::from(*y0)), (f64::from(*x1), f64::from(*y1))).inflate(room, room))
        }
        Draw::Mark { x, baseline, size, .. } | Draw::MarkText { x, baseline, size, .. } => {
            let (x, y, room) = (f64::from(*x), f64::from(*baseline), f64::from(*size) * 2.0 + 1.0);
            // Marks may hold several characters: to the end of the page.
            Some(kurbo::Rect::new(x - room, y - room, 1e6, y + room))
        }
        _ => None,
    }
}

/// The pixel columns and rows of a page raster ([`render_page`] at `scale`) that `part` covers.
/// They start on a multiple of 8, so that every edge falls on the pixels it does in the whole page.
pub fn pixel_part(page: &Page, scale: f32, part: &wordcraft_geom::Rect) -> (std::ops::Range<u32>, std::ops::Range<u32>) {
    let (w, h) = page_pixels(page, scale);
    let side = |from: f32, to: f32, size: u32| {
        let px = |v: f32| (f64::from(v) * f64::from(scale)).clamp(0.0, f64::from(size));
        // Two pixels more each way, for what the renderer moves to the pixel grid.
        let first = (px(from).floor() as u32).saturating_sub(2) / 8 * 8;
        let end = (px(to).ceil() as u32 + 2).next_multiple_of(8).min(size);
        first..end.max(first)
    };
    (side(part.x, part.right(), w), side(part.y, part.bottom(), h))
}

/// Columns and rows `part` of the raster [`render_page`] gives for `page` at `scale`, from what
/// the page draws. `None` where the page is too large for a raster of its own size.
pub fn render_part(
    doc: &Document,
    page: &Page,
    draws: &PageDraws,
    scale: f32,
    part: (std::ops::Range<u32>, std::ops::Range<u32>),
    opts: &RenderOptions,
) -> Option<Rendered> {
    let (w, h) = page_pixels(page, scale);
    let (columns, rows) = part;
    let (columns, rows) = (columns.start..columns.end.min(w), rows.start..rows.end.min(h));
    if !(scale.is_finite() && scale > 0.0)
        || columns.is_empty()
        || rows.is_empty()
        || wordcraft_geom::fit_pixels(w, h, wordcraft_geom::MAX_RASTER_PIXELS) != (w, h)
    {
        return None;
    }
    // Rules and baselines go to the nearest whole pixel, and one halfway above the first row
    // would go up instead of down, as halves do below zero. So the raster starts higher, and
    // further left for the same reason.
    let (before, above) = (columns.start.min(8), rows.start.min(8));
    let (left, top) = (columns.start - before, rows.start - above);
    let view = Affine::translate((-f64::from(left), -f64::from(top))) * Affine::scale(f64::from(scale));
    let mut drawn = render_layers(doc, page, &draws.layers, (columns.end - left, rows.end - top), view, opts);
    let stride = drawn.width as usize * 4;
    drawn.pixels.drain(..above as usize * stride);
    if before > 0 {
        let skip = before as usize * 4;
        drawn.pixels = drawn.pixels.chunks_exact(stride).flat_map(|row| row.get(skip..).unwrap_or_default()).copied().collect();
    }
    drawn.width -= before;
    drawn.height -= above;
    Some(drawn)
}
