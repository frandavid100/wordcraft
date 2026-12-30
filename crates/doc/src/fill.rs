//! Shape fills: what paints a shape's, text box's or canvas's interior, and a shape outline's
//! gradient (DrawingML `a:solidFill` / `a:gradFill` / `a:pattFill`, ECMA-376 §20.1.8.54, §20.1.8.33 and §20.1.8.47; VML
//! `v:fill`).
//!
//! A gradient is kept as the file states it (stops, linear angle or path focus, tile rectangle,
//! `rotWithShape`, flip) so saving writes it back; drawing approximates rectangular and
//! shape-following paths as circular. Transparencies are percent (0 = opaque); rectangles are
//! percent insets (left, top, right, bottom) from the shape's edges.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::Arc;

use crate::props::Rgb;
#[cfg(test)]
use crate::wordart::MAX_STOPS;
use crate::wordart::{GradStop, clamp, sanitized_stops};

/// A shape's fill. In `.json` documents an opaque solid fill is written `[r, g, b]` as before
/// fills had transparency or gradients; the rest are tagged (`{"type": "gradient", ...}`).
#[derive(Clone, Debug, PartialEq)]
pub enum Fill {
    Solid { color: Rgb, transparency: f32 },
    Gradient(Arc<Gradient>),
    Pattern(Arc<Pattern>),
}

/// A two-colour pattern (`a:pattFill`, ECMA-376 §20.1.8.47): Word's preset `preset` in colour
/// `fg` over `bg`, each with its transparency (percent).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pattern {
    /// One of [`PATTERNS`].
    pub preset: String,
    pub fg: Rgb,
    #[serde(default)]
    pub fg_transparency: f32,
    pub bg: Rgb,
    #[serde(default)]
    pub bg_transparency: f32,
}

/// The preset patterns (`ST_PresetPatternVal`, ECMA-376 §20.1.10.51).
pub const PATTERNS: [&str; 54] = [
    "pct5",
    "pct10",
    "pct20",
    "pct25",
    "pct30",
    "pct40",
    "pct50",
    "pct60",
    "pct70",
    "pct75",
    "pct80",
    "pct90",
    "horz",
    "vert",
    "ltHorz",
    "ltVert",
    "dkHorz",
    "dkVert",
    "narHorz",
    "narVert",
    "dashHorz",
    "dashVert",
    "cross",
    "dnDiag",
    "upDiag",
    "ltDnDiag",
    "ltUpDiag",
    "dkDnDiag",
    "dkUpDiag",
    "wdDnDiag",
    "wdUpDiag",
    "dashDnDiag",
    "dashUpDiag",
    "diagCross",
    "smCheck",
    "lgCheck",
    "smGrid",
    "lgGrid",
    "dotGrid",
    "smConfetti",
    "lgConfetti",
    "horzBrick",
    "diagBrick",
    "solidDmnd",
    "openDmnd",
    "dotDmnd",
    "plaid",
    "sphere",
    "weave",
    "divot",
    "shingle",
    "wave",
    "trellis",
    "zigZag",
];

/// A gradient fill.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Gradient {
    pub stops: Vec<GradStop>,
    pub kind: GradientKind,
    /// `a:tileRect`: where the gradient's area sits relative to the shape (percent insets).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tile: Option<[f32; 4]>,
    /// Turns with the shape (`rotWithShape`).
    #[serde(default)]
    pub rot_with_shape: bool,
    #[serde(default, skip_serializing_if = "GradientFlip::is_none")]
    pub flip: GradientFlip,
}

impl Pattern {
    /// The pattern's 8 × 8 cells, a byte a row, the leftmost cell in the highest bit; set cells
    /// are the foreground. `ltVert`, `dkVert`, `pct50` and `wdUpDiag` are as in the bitmaps Word
    /// saves beside them; the others follow from their names.
    pub fn rows(&self) -> [u8; 8] {
        let mut rows = [0u8; 8];
        for (y, row) in (0..).zip(rows.iter_mut()) {
            for x in 0..8 {
                if pattern_cell(&self.preset, x, y) {
                    *row |= 0x80 >> x;
                }
            }
        }
        rows
    }
    /// The part of the area the foreground covers, 0 to 1.
    pub fn coverage(&self) -> f32 {
        self.rows().iter().map(|r| r.count_ones() as f32).sum::<f32>() / 64.0
    }
}

/// Whether cell (`x`, `y`), each 0 to 7, of pattern `name` is the foreground.
fn pattern_cell(name: &str, x: i32, y: i32) -> bool {
    // Up (from bottom left to top right) and down diagonals.
    let (up, down) = (x + y, x + 8 - y);
    if let Some(pct) = name.strip_prefix("pct").and_then(|p| p.parse::<i32>().ok()) {
        // Ordered dithering (Bayer's 8 × 8 matrix).
        let level = (0..3).fold(0, |v, bit| {
            let (bx, by) = (x >> bit & 1, y >> bit & 1);
            v * 4 + (bx ^ by) * 2 + by
        });
        return level * 100 < pct * 64;
    }
    match name {
        "horz" => y == 0,
        "vert" => x == 0,
        "ltHorz" => y % 4 == 0,
        "ltVert" => x % 4 == 0,
        "dkHorz" => y % 4 < 2,
        "dkVert" => x % 4 < 2,
        "narHorz" => y % 2 == 0,
        "narVert" => x % 2 == 0,
        "dashHorz" => y == 0 && x < 4 || y == 4 && x >= 4,
        "dashVert" => x == 0 && y < 4 || x == 4 && y >= 4,
        "cross" | "lgGrid" => x == 0 || y == 0,
        "smGrid" => x % 4 == 0 || y % 4 == 0,
        "dotGrid" => x == 0 && y % 2 == 0 || y == 0 && x % 2 == 0,
        "upDiag" => up % 8 == 0,
        "dnDiag" => down % 8 == 0,
        "ltUpDiag" => up % 4 == 0,
        "ltDnDiag" => down % 4 == 0,
        "dkUpDiag" => up % 4 < 2,
        "dkDnDiag" => down % 4 < 2,
        "wdUpDiag" => (up + 2) % 8 < 3,
        "wdDnDiag" => (down + 1) % 8 < 3,
        "dashUpDiag" => up % 4 == 0 && y < 4,
        "dashDnDiag" => down % 4 == 0 && y < 4,
        "diagCross" | "openDmnd" => up % 8 == 0 || down % 8 == 0,
        "dotDmnd" => (up % 8 == 0 || down % 8 == 0) && y % 2 == 0,
        "solidDmnd" => x.abs_diff(4) + y.abs_diff(4) < 4,
        "smCheck" => (x / 2 + y / 2) % 2 == 0,
        "lgCheck" => (x / 4 + y / 4) % 2 == 0,
        "smConfetti" => x == [0, 4, 1, 6, 3, 7, 2, 5][y as usize % 8],
        "lgConfetti" => matches!((x / 2, y / 2), (0, 0) | (2, 1) | (1, 2) | (3, 3)),
        "horzBrick" => y % 4 == 0 || x == y / 4 * 4,
        "diagBrick" => up % 8 == 7 || x == y && y >= 4,
        "plaid" => {
            if y < 4 {
                up % 2 == 0
            } else {
                x < 4
            }
        }
        "sphere" => matches!(x.abs_diff(3).pow(2) + y.abs_diff(3).pow(2), 5..=9),
        "weave" => up % 8 == 0 || down % 8 == 0 || up % 8 == 4 && x < 4,
        "divot" => matches!((x, y), (3, 0) | (4, 1) | (3, 2) | (0, 4) | (7, 5) | (0, 6)),
        "shingle" => up % 8 == 7 || x == y && y < 4,
        "wave" => y % 4 == [1, 0, 0, 1, 2, 3, 3, 2][x as usize % 8],
        "trellis" => y % 2 == 0 || (x + y / 2 * 2) % 4 < 2,
        "zigZag" => y % 4 == x.min(7 - x),
        _ => false,
    }
}

/// How a gradient runs.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum GradientKind {
    /// Along a line at `angle` degrees (0 = left to right, 90 = top to bottom). `scaled`: the
    /// angle is scaled with the shape's aspect ratio.
    Linear {
        angle: f32,
        #[serde(default)]
        scaled: bool,
    },
    /// Outwards from `focus` (percent insets from the shape's edges, `a:fillToRect`).
    Path { shape: PathShape, focus: [f32; 4] },
}

/// A path gradient's outline (`a:path/@path`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PathShape {
    Circle,
    Rect,
    Shape,
}

/// How the gradient's tile is mirrored when tiled (`a:gradFill/@flip`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GradientFlip {
    #[default]
    None,
    X,
    Y,
    Xy,
}

impl GradientFlip {
    pub fn is_none(&self) -> bool {
        *self == GradientFlip::None
    }
}

/// Largest rectangle inset kept, percent (hostile files).
const MAX_INSET: f32 = 1000.0;

fn rect(r: [f32; 4]) -> [f32; 4] {
    r.map(|v| clamp(v, -MAX_INSET, MAX_INSET, 0.0))
}

impl Fill {
    /// An opaque solid fill.
    pub fn solid(color: Rgb) -> Fill {
        Fill::Solid { color, transparency: 0.0 }
    }
    /// The one colour standing for the fill where only one fits: the solid colour, a
    /// gradient's middle stop, or a pattern's foreground.
    pub fn main_color(&self) -> Rgb {
        match self {
            Fill::Solid { color, .. } => *color,
            Fill::Gradient(g) => g.stops.get(g.stops.len() / 2).map_or(Rgb::BLACK, |s| s.color),
            Fill::Pattern(p) => p.fg,
        }
    }
    /// Finite, in range: at most [`MAX_STOPS`] stops, in order, positions and transparencies
    /// 0–100%, angles 0–360°. A gradient with one stop is that stop's solid colour; with none,
    /// no fill (`None`). A pattern with an unknown name is its foreground colour.
    pub fn sanitized(&self) -> Option<Fill> {
        Some(match self {
            Fill::Solid { color, transparency } => Fill::Solid { color: *color, transparency: clamp(*transparency, 0.0, 100.0, 0.0) },
            Fill::Gradient(g) => {
                let stops = sanitized_stops(&g.stops);
                match stops[..] {
                    [] => return None,
                    [s] => return Some(Fill::Solid { color: s.color, transparency: s.transparency }),
                    _ => {}
                }
                let kind = match g.kind {
                    GradientKind::Linear { angle, scaled } => {
                        GradientKind::Linear { angle: clamp(angle, -1e6, 1e6, 0.0).rem_euclid(360.0) % 360.0, scaled }
                    }
                    GradientKind::Path { shape, focus } => GradientKind::Path { shape, focus: rect(focus) },
                };
                Fill::Gradient(Arc::new(Gradient { stops, kind, tile: g.tile.map(rect), rot_with_shape: g.rot_with_shape, flip: g.flip }))
            }
            Fill::Pattern(p) => {
                let pct = |v: f32| clamp(v, 0.0, 100.0, 0.0);
                let (fg_transparency, bg_transparency) = (pct(p.fg_transparency), pct(p.bg_transparency));
                if !PATTERNS.contains(&p.preset.as_str()) {
                    return Some(Fill::Solid { color: p.fg, transparency: fg_transparency });
                }
                Fill::Pattern(Arc::new(Pattern { fg_transparency, bg_transparency, ..Pattern::clone(p) }))
            }
        })
    }
}

/// The tagged `.json` form of fills other than opaque solid ones.
#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Tagged {
    Solid {
        color: Rgb,
        #[serde(default)]
        transparency: f32,
    },
    Gradient(Gradient),
    Pattern(Pattern),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum AnyForm {
    Plain(Rgb),
    Tagged(Tagged),
}

impl Serialize for Fill {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Fill::Solid { color, transparency: 0.0 } => color.serialize(s),
            Fill::Solid { color, transparency } => Tagged::Solid { color: *color, transparency: *transparency }.serialize(s),
            Fill::Gradient(g) => Tagged::Gradient(Gradient::clone(g)).serialize(s),
            Fill::Pattern(p) => Tagged::Pattern(Pattern::clone(p)).serialize(s),
        }
    }
}

impl<'de> Deserialize<'de> for Fill {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Fill, D::Error> {
        Ok(match AnyForm::deserialize(d)? {
            AnyForm::Plain(color) => Fill::solid(color),
            AnyForm::Tagged(Tagged::Solid { color, transparency }) => Fill::Solid { color, transparency },
            AnyForm::Tagged(Tagged::Gradient(g)) => Fill::Gradient(Arc::new(g)),
            AnyForm::Tagged(Tagged::Pattern(p)) => Fill::Pattern(Arc::new(p)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stop(pos: f32, color: Rgb, transparency: f32) -> GradStop {
        GradStop { pos, color, transparency }
    }

    fn grad(stops: Vec<GradStop>, kind: GradientKind) -> Fill {
        Fill::Gradient(Arc::new(Gradient { stops, kind, tile: None, rot_with_shape: true, flip: GradientFlip::None }))
    }

    #[test]
    fn opaque_solid_fills_are_written_as_before_and_old_documents_load() {
        let f = Fill::solid(Rgb(1, 2, 3));
        assert_eq!(serde_json::to_string(&f).ok().as_deref(), Some("[1,2,3]"));
        assert_eq!(serde_json::from_str::<Fill>("[1,2,3]").ok(), Some(f));
    }

    #[test]
    fn transparent_and_gradient_fills_round_trip_tagged() {
        let fills = [
            Fill::Solid { color: Rgb::WHITE, transparency: 70.0 },
            grad(vec![stop(0.0, Rgb(9, 9, 9), 0.0), stop(100.0, Rgb::WHITE, 50.0)], GradientKind::Linear { angle: 90.0, scaled: true }),
            Fill::Gradient(Arc::new(Gradient {
                stops: vec![stop(0.0, Rgb::BLACK, 0.0), stop(100.0, Rgb::WHITE, 0.0)],
                kind: GradientKind::Path { shape: PathShape::Rect, focus: [50.0, 50.0, 50.0, 50.0] },
                tile: Some([-10.0, 0.0, 0.0, 0.0]),
                rot_with_shape: false,
                flip: GradientFlip::Xy,
            })),
        ];
        for f in fills {
            let json = serde_json::to_string(&f).unwrap_or_default();
            assert!(json.contains("\"type\""), "{json}");
            assert_eq!(serde_json::from_str::<Fill>(&json).ok(), Some(f), "{json}");
        }
    }

    #[test]
    fn hostile_fills_are_sanitized() {
        let many: Vec<GradStop> = (0..30).map(|i| stop(100.0 - i as f32, Rgb::BLACK, f32::NAN)).collect();
        let Some(Fill::Gradient(g)) = grad(many, GradientKind::Linear { angle: -450.0, scaled: false }).sanitized() else { panic!() };
        assert_eq!(g.stops.len(), MAX_STOPS);
        assert!(g.stops.windows(2).all(|w| w[0].pos <= w[1].pos) && g.stops.iter().all(|s| s.transparency == 0.0));
        assert_eq!(g.kind, GradientKind::Linear { angle: 270.0, scaled: false });
        let path = grad(
            vec![stop(150.0, Rgb::BLACK, 200.0), stop(-5.0, Rgb::WHITE, 0.0)],
            GradientKind::Path { shape: PathShape::Circle, focus: [f32::NAN, 1e9, -1e9, 5.0] },
        );
        let Some(Fill::Gradient(g)) = path.sanitized() else { panic!() };
        assert_eq!((g.stops[0].pos, g.stops[1].pos, g.stops[1].transparency), (0.0, 100.0, 100.0));
        assert_eq!(g.kind, GradientKind::Path { shape: PathShape::Circle, focus: [0.0, MAX_INSET, -MAX_INSET, 5.0] });
        assert_eq!(
            grad(vec![stop(0.0, Rgb::WHITE, 30.0)], GradientKind::Linear { angle: 0.0, scaled: false }).sanitized(),
            Some(Fill::Solid { color: Rgb::WHITE, transparency: 30.0 })
        );
        assert_eq!(grad(vec![], GradientKind::Linear { angle: 0.0, scaled: false }).sanitized(), None);
        assert_eq!(Fill::Solid { color: Rgb::BLACK, transparency: f32::NAN }.sanitized(), Some(Fill::solid(Rgb::BLACK)));
    }

    #[test]
    fn patterns_load_again_have_cells_and_unknown_ones_are_a_plain_colour() {
        let pattern = |preset: &str| Pattern { preset: preset.into(), fg: Rgb(1, 2, 3), fg_transparency: 20.0, bg: Rgb::WHITE, bg_transparency: 0.0 };
        for name in PATTERNS {
            let p = pattern(name);
            assert!(p.coverage() > 0.0 && p.coverage() < 1.0, "{name}");
            let fill = Fill::Pattern(Arc::new(p));
            assert_eq!(fill.sanitized().as_ref(), Some(&fill));
            let json = serde_json::to_string(&fill).unwrap_or_default();
            assert_eq!(serde_json::from_str::<Fill>(&json).ok(), Some(fill), "{json}");
        }
        // As Word's own bitmaps of them.
        assert_eq!(pattern("ltVert").rows(), [0x88; 8]);
        assert_eq!(pattern("dkVert").rows(), [0xCC; 8]);
        assert_eq!(pattern("pct50").rows(), [0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55]);
        assert_eq!(pattern("wdUpDiag").rows(), [0x83, 0x07, 0x0E, 0x1C, 0x38, 0x70, 0xE0, 0xC1]);
        let unknown = Fill::Pattern(Arc::new(pattern("nope")));
        assert_eq!(unknown.sanitized(), Some(Fill::Solid { color: Rgb(1, 2, 3), transparency: 20.0 }));
    }

    #[test]
    fn main_colour_is_the_middle_stop() {
        let g = grad(
            vec![stop(0.0, Rgb(1, 0, 0), 0.0), stop(50.0, Rgb(2, 0, 0), 0.0), stop(100.0, Rgb(3, 0, 0), 0.0)],
            GradientKind::Linear { angle: 0.0, scaled: false },
        );
        assert_eq!(g.main_color(), Rgb(2, 0, 0));
        assert_eq!(Fill::solid(Rgb::WHITE).main_color(), Rgb::WHITE);
    }
}
