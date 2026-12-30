//! Which part of a page an edit changed, and drawing only that part.
//!
//! A key usually changes one line, so a window that keeps a page's raster only needs that line
//! again. [`PageDraws`] keeps what a page draws; [`PageDraws::changed_since`] compares it with
//! what the page drew before and gives the rows to draw again with [`render_rows`].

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
    /// Only what lies between these heights (points from the page's top).
    Rows(f32, f32),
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

    /// What `self` draws differently from `old`. Both must come from the same document with the
    /// same options.
    pub fn changed_since(&self, old: &PageDraws) -> PageChange {
        if self.frame != old.frame || self.paper != old.paper || self.page_picture != old.page_picture || self.watermark != old.watermark {
            return PageChange::All;
        }
        if self.media.len() != old.media.len() || !self.media.iter().zip(&old.media).all(|(a, b)| Arc::ptr_eq(a, b)) {
            return PageChange::All;
        }
        let mut rows: Option<(f64, f64)> = None;
        for ((alpha, new), (old_alpha, old)) in self.layers.iter().zip(&old.layers) {
            if alpha != old_alpha {
                return PageChange::All;
            }
            // What comes before and after the edit is drawn as it was, in the same order.
            let first = new.iter().zip(old).take_while(|(a, b)| a == b).count();
            let (new, old) = (new.get(first..).unwrap_or_default(), old.get(first..).unwrap_or_default());
            let last = new.iter().rev().zip(old.iter().rev()).take_while(|(a, b)| a == b).count();
            let ends = [new, old].map(|d| d.get(..d.len() - last).unwrap_or_default());
            for d in ends.into_iter().flatten() {
                let Some((top, bottom)) = drawn_rows(d) else { return PageChange::All };
                if top < bottom {
                    rows = Some(rows.map_or((top, bottom), |(a, b)| (a.min(top), b.max(bottom))));
                }
            }
        }
        match rows {
            None => PageChange::None,
            Some((a, b)) if a.is_finite() && b.is_finite() => PageChange::Rows(a as f32, b as f32),
            Some(_) => PageChange::All,
        }
    }
}

/// The heights between which `it` leaves ink, with room to spare; `None` when only the renderer
/// can tell (effects, turned and clipped content).
fn drawn_rows(it: &Draw) -> Option<(f64, f64)> {
    match it {
        Draw::Glyphs { face, size, glyphs, .. } => {
            let size = f64::from(*size);
            // Bold and smoothing thicken an outline, and a baseline moves to a whole pixel.
            let room = size * 0.1 + 1.0;
            let k = size / face.upem.max(1.0);
            let colour = face.has_color_glyphs();
            let db = FontDb::global();
            let mut rows = (f64::INFINITY, f64::NEG_INFINITY);
            let mut last = None;
            for &(gid, _, y) in glyphs {
                let y = f64::from(y);
                if last == Some((gid, y)) {
                    continue;
                }
                last = Some((gid, y));
                let (up, down) = if colour {
                    (size * 2.0, size * 2.0)
                } else {
                    let o = db.outline(face, gid);
                    if o.elements().is_empty() {
                        continue;
                    }
                    // Outlines are already the right way up for the page: down is positive.
                    let b = kurbo::Shape::bounding_box(&*o);
                    (-b.y0 * k, b.y1 * k)
                };
                rows = (rows.0.min(y - up - room), rows.1.max(y + down + room));
            }
            // Text without ink, such as spaces, changes nothing.
            Some(if rows.0 < rows.1 { rows } else { (0.0, 0.0) })
        }
        Draw::Fill { rect, .. } => Some((f64::from(rect.y) - 1.0, f64::from(rect.bottom()) + 1.0)),
        Draw::Line { y0, y1, width, .. } => {
            let room = f64::from(*width).abs() * 4.0 + 2.0;
            Some((f64::from(y0.min(*y1)) - room, f64::from(y0.max(*y1)) + room))
        }
        Draw::Mark { baseline, size, .. } | Draw::MarkText { baseline, size, .. } => {
            let (y, room) = (f64::from(*baseline), f64::from(*size) * 2.0 + 1.0);
            Some((y - room, y + room))
        }
        _ => None,
    }
}

/// The pixel rows of a page raster ([`render_page`] at `scale`) that `top..bottom` points cover.
/// They start on a multiple of 8, so that every edge falls on the pixels it does in the whole page.
pub fn pixel_rows(page: &Page, scale: f32, top: f32, bottom: f32) -> std::ops::Range<u32> {
    let (_, h) = page_pixels(page, scale);
    let px = |v: f32| (f64::from(v) * f64::from(scale)).clamp(0.0, f64::from(h));
    // Two pixels more each way, for what the renderer moves to the pixel grid.
    let first = (px(top).floor() as u32).saturating_sub(2) / 8 * 8;
    let end = (px(bottom).ceil() as u32 + 2).next_multiple_of(8).min(h);
    first..end.max(first)
}

/// Rows `rows` of the raster [`render_page`] gives for `page` at `scale`, from what the page
/// draws. `None` where the page is too large for a raster of its own size.
pub fn render_rows(doc: &Document, page: &Page, draws: &PageDraws, scale: f32, rows: std::ops::Range<u32>, opts: &RenderOptions) -> Option<Rendered> {
    let (w, h) = page_pixels(page, scale);
    let rows = rows.start..rows.end.min(h);
    if !(scale.is_finite() && scale > 0.0) || rows.is_empty() || wordcraft_geom::fit_pixels(w, h, wordcraft_geom::MAX_RASTER_PIXELS) != (w, h) {
        return None;
    }
    // Rules and baselines go to the nearest whole pixel, and one halfway above the first row
    // would go up instead of down, as halves do below zero. So the raster starts higher.
    let above = rows.start.min(8);
    let first = rows.start - above;
    let view = Affine::translate((0.0, -f64::from(first))) * Affine::scale(f64::from(scale));
    let mut part = render_layers(doc, page, &draws.layers, (w, rows.end - first), view, opts);
    part.pixels.drain(..above as usize * w as usize * 4);
    part.height -= above;
    Some(part)
}
