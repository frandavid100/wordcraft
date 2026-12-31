use super::{Rect, Rgb, ShapeKind};
use wordcraft_doc::effects::{EdgeBand, edge_bands};

/// How an area is painted: one colour or a gradient (page points), opacities 0..1.
#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    Solid(Rgb, f32),
    /// A linear gradient from `p0` to `p1`; stops are (offset 0..1, colour, opacity).
    Linear {
        p0: (f32, f32),
        p1: (f32, f32),
        stops: Vec<(f32, Rgb, f32)>,
    },
    /// A circular gradient out from `c` to radius `r`; stops as [`Paint::Linear`]'s.
    Radial {
        c: (f32, f32),
        r: f32,
        stops: Vec<(f32, Rgb, f32)>,
    },
    /// 8 × 8 cells of [`PATTERN_CELL`] points repeated from `origin`: a byte a row, the leftmost
    /// cell in the highest bit; set cells are `fg` (colour, opacity), the others `bg`.
    Pattern {
        rows: [u8; 8],
        fg: (Rgb, f32),
        bg: (Rgb, f32),
        origin: (f32, f32),
    },
}

/// The frame and outline of a shape of `kind` and `corner` in `rect` grown as `band` says.
pub fn grown(rect: &Rect, kind: ShapeKind, corner: Option<u32>, band: EdgeBand) -> (Rect, ShapeKind, Option<u32>) {
    let g = band.grow;
    let (kind, corner) = wordcraft_doc::connector::grown_outline(kind, corner, (rect.w, rect.h), g, band.round);
    (Rect::new(rect.x - g, rect.y - g, rect.w + 2.0 * g, rect.h + 2.0 * g), kind, corner)
}

/// What a picture in `rect` with a soft edge of `radius` points lets through: outlines with their
/// opacity, that overlaid are opaque in the middle and fade to nothing at its frame.
pub fn soft_mask(rect: &Rect, radius: f32) -> Vec<((Rect, ShapeKind, Option<u32>), f32)> {
    let radius = radius.min(rect.w.min(rect.h) / 2.0).max(0.0);
    let bands = edge_bands(-radius, 0.0, 1.0).into_iter();
    bands.map(|band| (grown(rect, ShapeKind::Rectangle, None, band), band.alpha)).filter(|((r, ..), _)| r.w > 0.0 && r.h > 0.0).collect()
}

/// The side of a pattern's cell, points: a pixel of a 96 dpi screen, as Word draws them.
pub const PATTERN_CELL: f32 = 0.75;

impl Paint {
    /// Opaque `c`.
    pub fn solid(c: Rgb) -> Paint {
        Paint::Solid(c, 1.0)
    }
    /// This paint with every opacity times `a` (soft edges' bands).
    pub fn faded(&self, a: f32) -> Paint {
        let fade = |s: &Vec<(f32, Rgb, f32)>| s.iter().map(|(o, c, x)| (*o, *c, x * a)).collect();
        match self {
            Paint::Solid(c, x) => Paint::Solid(*c, x * a),
            Paint::Linear { p0, p1, stops } => Paint::Linear { p0: *p0, p1: *p1, stops: fade(stops) },
            Paint::Radial { c, r, stops } => Paint::Radial { c: *c, r: *r, stops: fade(stops) },
            Paint::Pattern { rows, fg, bg, origin } => Paint::Pattern { rows: *rows, fg: (fg.0, fg.1 * a), bg: (bg.0, bg.1 * a), origin: *origin },
        }
    }
    /// Inset soft-edge paints, for [`grown`] outlines. Solid bands composite to the fill's target opacity.
    pub fn soft_bands(&self, radius: f32) -> Vec<(EdgeBand, Paint)> {
        match self {
            Paint::Solid(color, alpha) => {
                let alpha = if alpha.is_finite() { alpha.clamp(0.0, 1.0) } else { 1.0 };
                edge_bands(-radius, 0.0, alpha).into_iter().map(|band| (band, Paint::Solid(*color, band.alpha))).collect()
            }
            _ => edge_bands(-radius, 0.0, 1.0).into_iter().map(|band| (band, self.faded(band.alpha))).collect(),
        }
    }
    /// The colour and opacity this paint gives the point (`x`, `y`): stops blended, padded past
    /// the ends. A pattern gives its two colours mixed as far as each covers.
    pub fn at(&self, x: f32, y: f32) -> (Rgb, f32) {
        let (stops, t) = match self {
            Paint::Solid(c, a) => return (*c, *a),
            Paint::Linear { p0, p1, stops } => {
                let d = (p1.0 - p0.0, p1.1 - p0.1);
                (stops, ((x - p0.0) * d.0 + (y - p0.1) * d.1) / (d.0 * d.0 + d.1 * d.1).max(1e-6))
            }
            Paint::Pattern { rows, fg, bg, .. } => {
                let part = rows.iter().map(|r| r.count_ones() as f32).sum::<f32>() / 64.0;
                return (mixed(bg.0, fg.0, part), bg.1 + (fg.1 - bg.1) * part);
            }
            Paint::Radial { c, r, stops } => (stops, (x - c.0).hypot(y - c.1) / r.max(1e-6)),
        };
        let (Some(first), Some(last)) = (stops.first(), stops.last()) else { return (Rgb::BLACK, 0.0) };
        let t = if t.is_finite() { t } else { 0.0 };
        let Some(i) = stops.iter().position(|s| s.0 >= t) else { return (last.1, last.2) };
        let Some(a) = i.checked_sub(1).and_then(|j| stops.get(j)) else { return (first.1, first.2) };
        let b = &stops[i];
        let f = if b.0 > a.0 { (t - a.0) / (b.0 - a.0) } else { 0.0 };
        (mixed(a.1, b.1, f), a.2 + (b.2 - a.2) * f)
    }
}

/// `f` (0 to 1) of the way from colour `a` to colour `b`.
pub(crate) fn mixed(a: Rgb, b: Rgb, f: f32) -> Rgb {
    let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * f).round().clamp(0.0, 255.0) as u8;
    Rgb(mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

/// How shape fill `fill` paints the shape's frame `frame` (#1500). A linear gradient runs across
/// the frame at its angle (`scaled`: the angle of the frame squashed to a square); a path
/// gradient runs from the centre of its focus rectangle out to the farthest corner, drawn
/// circular whatever its outline (rectangular and shape-following ones are approximated).
/// `tileRect` and `flip` are kept but not drawn. `None` for no fill.
pub fn paint_for(fill: &wordcraft_doc::fill::Fill, frame: Rect) -> Option<Paint> {
    use wordcraft_doc::fill::{Fill, GradientKind};
    let g = match fill.sanitized()? {
        Fill::Solid { color, transparency } => return Some(Paint::Solid(color, 1.0 - transparency / 100.0)),
        Fill::Gradient(g) => g,
        Fill::Pattern(p) => {
            return Some(Paint::Pattern {
                rows: p.rows(),
                fg: (p.fg, 1.0 - p.fg_transparency / 100.0),
                bg: (p.bg, 1.0 - p.bg_transparency / 100.0),
                origin: (frame.x, frame.y),
            });
        }
    };
    let stops = g.stops.iter().map(|s| (s.pos / 100.0, s.color, 1.0 - s.transparency / 100.0)).collect();
    let (cx, cy) = (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
    Some(match g.kind {
        GradientKind::Linear { angle, scaled } => {
            let (s, c) = angle.to_radians().sin_cos();
            // Scaled: the isolines of the square's gradient stretched with the frame.
            let (dx, dy) = if scaled && frame.w > 0.0 && frame.h > 0.0 { (c / frame.w, s / frame.h) } else { (c, s) };
            let len = dx.hypot(dy);
            let (dx, dy) = if len > 0.0 && len.is_finite() { (dx / len, dy / len) } else { (1.0, 0.0) };
            let half = (frame.w * dx.abs() + frame.h * dy.abs()) / 2.0;
            Paint::Linear { p0: (cx - dx * half, cy - dy * half), p1: (cx + dx * half, cy + dy * half), stops }
        }
        GradientKind::Path { focus: [l, t, r, b], .. } => {
            let x0 = frame.x + frame.w * l / 100.0;
            let x1 = frame.right() - frame.w * r / 100.0;
            let y0 = frame.y + frame.h * t / 100.0;
            let y1 = frame.bottom() - frame.h * b / 100.0;
            let c = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            let corners = [(frame.x, frame.y), (frame.right(), frame.y), (frame.x, frame.bottom()), (frame.right(), frame.bottom())];
            let r = corners.iter().map(|(x, y)| (x - c.0).hypot(y - c.1)).fold(0.0f32, f32::max);
            Paint::Radial { c, r: r.max(0.01), stops }
        }
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stroke {
    Solid,
    Dotted,
    Dashed,
    Double,
    /// Three thin lines side by side (a `triple` border).
    Triple,
    Wave,
    /// Word's border patterns (paragraph, cell and table borders): dots one width on, one off;
    /// dashes three on, one off; dash and dot.
    BorderDotted,
    BorderDashed,
    BorderDotDash,
}

impl Stroke {
    /// Dash and gap lengths, alternately, in line widths; `None` for the strokes that aren't
    /// dashed.
    pub fn dashes(self) -> Option<&'static [f32]> {
        match self {
            Stroke::Dotted => Some(&[1.0, 2.0]),
            Stroke::Dashed => Some(&[4.0, 2.0]),
            Stroke::BorderDotted => Some(&[1.0, 1.0]),
            Stroke::BorderDashed => Some(&[3.0, 1.0]),
            Stroke::BorderDotDash => Some(&[3.0, 1.0, 1.0, 1.0]),
            Stroke::Solid | Stroke::Double | Stroke::Triple | Stroke::Wave => None,
        }
    }
}
