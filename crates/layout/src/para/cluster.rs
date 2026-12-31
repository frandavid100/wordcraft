//! A paragraph's clusters and glyphs, as they are kept.
//!
//! A document keeps one [`Cluster`] a letter and nearly always one glyph with it, so what those
//! take is most of what a long document's layout takes. What few letters have goes aside: a
//! cluster's object, its heights and the numbers too large for a byte in [`Rare`], and the places
//! of the glyphs of a paragraph where any is moved inside its cluster in [`Glyphs::Placed`].

use super::{ClKind, Glyph};

/// One drawing segment of a grapheme cluster (or object, tab, break).
/// Font/style changes may split its drawing; paragraph edit/wrap boundaries keep it atomic.
#[derive(Clone, Debug)]
pub struct Cluster {
    start: u32,
    /// Glyph range in `ParaLayout::glyphs`.
    pub g0: u32,
    pub adv: f32,
    /// The kerning between this cluster and the next (part of `adv`, usually negative): a line
    /// that ends between them lays the cluster out without it.
    pub kern: f32,
    /// Index into `ParaLayout::styles`.
    pub style: u32,
    /// A line may break after this cluster.
    pub break_after: bool,
    /// The bytes of its text; this, `glyphs` and `notice` don't count when there is `rare`.
    len: u8,
    /// How many glyphs it has, times 16, and its [`Tag`], with [`DOT`] added.
    glyphs_tag: u8,
    /// Its font notice: [`TABLE`] marks an index, as in a whole one.
    notice: u8,
    rare: Option<Box<Rare>>,
}

/// In [`Cluster::glyphs_tag`]: the cluster is a decimal separator (decimal tabs align on it).
const DOT: u8 = 8;
const TABLE: u8 = 0x80;
/// The same in a whole notice.
const TABLE_BIT: u32 = 1 << 31;

/// [`ClKind`] without its object, which [`Rare`] has.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tag {
    Text = 0,
    Space,
    Tab,
    LineBreak,
    PageBreak,
    ColumnBreak,
    Object,
    Marker,
}

/// What few clusters have.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Rare {
    object: usize,
    obj_h: f32,
    obj_d: f32,
    run_h: f32,
    len: u32,
    glyphs: u32,
    font_notice: u32,
}

/// All a [`Cluster`] is made of.
pub(crate) struct ClusterParts {
    pub start: usize,
    pub end: usize,
    pub adv: f32,
    pub kind: ClKind,
    pub style: u32,
    pub g0: u32,
    pub g1: u32,
    pub break_after: bool,
    pub obj_h: f32,
    pub obj_d: f32,
    pub run_h: f32,
    pub dot: bool,
    pub kern: f32,
    /// Inline substitution mask or index into the paragraph's font notice table.
    pub font_notice: u32,
}

impl From<ClusterParts> for Cluster {
    fn from(p: ClusterParts) -> Self {
        let (tag, object) = match p.kind {
            ClKind::Text => (Tag::Text, 0),
            ClKind::Space => (Tag::Space, 0),
            ClKind::Tab => (Tag::Tab, 0),
            ClKind::LineBreak => (Tag::LineBreak, 0),
            ClKind::PageBreak => (Tag::PageBreak, 0),
            ClKind::ColumnBreak => (Tag::ColumnBreak, 0),
            ClKind::Object(i) => (Tag::Object, i),
            ClKind::Marker => (Tag::Marker, 0),
        };
        let (len, glyphs) = (small(p.end.saturating_sub(p.start)), p.g1.saturating_sub(p.g0));
        let few = u8::try_from(glyphs).ok().filter(|n| *n < 16);
        let bytes = u8::try_from(len).ok().zip(few).zip(short_notice(p.font_notice));
        let plain = tag != Tag::Object && p.obj_h == 0.0 && p.obj_d == 0.0 && p.run_h == 0.0 && bytes.is_some();
        let ((short, few), notice) = bytes.unwrap_or_default();
        let rare = Rare { object, obj_h: p.obj_h, obj_d: p.obj_d, run_h: p.run_h, len, glyphs, font_notice: p.font_notice };
        Cluster {
            start: small(p.start),
            g0: p.g0,
            adv: p.adv,
            kern: p.kern,
            style: p.style,
            break_after: p.break_after,
            len: short,
            glyphs_tag: few << 4 | tag as u8 | if p.dot { DOT } else { 0 },
            notice,
            rare: (!plain).then(|| Box::new(rare)),
        }
    }
}

/// A font notice in a byte, if it fits.
fn short_notice(notice: u32) -> Option<u8> {
    let value = u8::try_from(notice & !TABLE_BIT).ok().filter(|n| *n < TABLE)?;
    Some(if notice >= TABLE_BIT { value | TABLE } else { value })
}

fn small(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

impl Cluster {
    /// The bytes of the paragraph it stands for.
    pub fn start(&self) -> usize {
        self.start as usize
    }

    pub fn end(&self) -> usize {
        self.start() + self.rare.as_ref().map_or(usize::from(self.len), |r| r.len as usize)
    }

    /// Where its glyphs end in `ParaLayout::glyphs`.
    pub fn g1(&self) -> u32 {
        self.g0 + self.rare.as_ref().map_or(u32::from(self.glyphs_tag >> 4), |r| r.glyphs)
    }

    pub fn kind(&self) -> ClKind {
        match self.glyphs_tag & 7 {
            t if t == Tag::Text as u8 => ClKind::Text,
            t if t == Tag::Space as u8 => ClKind::Space,
            t if t == Tag::Tab as u8 => ClKind::Tab,
            t if t == Tag::LineBreak as u8 => ClKind::LineBreak,
            t if t == Tag::PageBreak as u8 => ClKind::PageBreak,
            t if t == Tag::ColumnBreak as u8 => ClKind::ColumnBreak,
            t if t == Tag::Object as u8 => ClKind::Object(self.rare.as_ref().map_or(0, |r| r.object)),
            _ => ClKind::Marker,
        }
    }

    /// The cluster is a decimal separator (decimal tabs align on it).
    pub fn dot(&self) -> bool {
        self.glyphs_tag & DOT != 0
    }

    /// Inline substitution mask or index into the paragraph's font notice table.
    pub(crate) fn font_notice(&self) -> u32 {
        let short = u32::from(self.notice & !TABLE) | if self.notice >= TABLE { TABLE_BIT } else { 0 };
        self.rare.as_ref().map_or(short, |r| r.font_notice)
    }

    /// Height above the baseline for objects (images), points.
    pub fn obj_h(&self) -> f32 {
        self.rare.as_ref().map_or(0.0, |r| r.obj_h)
    }

    /// Depth below the baseline for objects (equations), points.
    pub fn obj_d(&self) -> f32 {
        self.rare.as_ref().map_or(0.0, |r| r.obj_d)
    }

    /// Tallest individual component height inside a merged atomic text cluster, points (0 = use `a + d`).
    pub(crate) fn run_h(&self) -> f32 {
        self.rare.as_ref().map_or(0.0, |r| r.run_h)
    }

    /// A text cluster that takes no more than a space's part in the line.
    pub(crate) fn make_space(&mut self) {
        self.glyphs_tag = self.glyphs_tag & !7 | Tag::Space as u8;
    }

    /// Room above the text for what stands over it (ruby), and the notice of both's fonts.
    pub(crate) fn set_above(&mut self, obj_h: f32, font_notice: u32) {
        let (len, glyphs) = (small(self.end() - self.start()), self.g1() - self.g0);
        let rare = self.rare.get_or_insert_with(|| Box::new(Rare { len, glyphs, ..Rare::default() }));
        (rare.obj_h, rare.run_h, rare.font_notice) = (obj_h, 0.0, font_notice);
    }
}

/// A laid-out paragraph's glyphs.
#[derive(Clone, Debug)]
pub enum Glyphs {
    /// Glyph ids, each at its cluster's own place.
    Plain(Box<[u16]>),
    Placed(Box<[Glyph]>),
}

impl From<Vec<Glyph>> for Glyphs {
    fn from(glyphs: Vec<Glyph>) -> Self {
        // To the bit: -0.0 is a place of its own.
        let id = |g: &Glyph| u16::try_from(g.gid).ok().filter(|_| g.dx.to_bits() == 0 && g.dy.to_bits() == 0);
        match glyphs.iter().map(id).collect::<Option<Box<[u16]>>>() {
            Some(ids) => Glyphs::Plain(ids),
            None => Glyphs::Placed(glyphs.into_boxed_slice()),
        }
    }
}

impl Glyphs {
    pub fn len(&self) -> usize {
        match self {
            Glyphs::Plain(ids) => ids.len(),
            Glyphs::Placed(glyphs) => glyphs.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, k: usize) -> Option<Glyph> {
        match self {
            Glyphs::Plain(ids) => ids.get(k).map(|&gid| Glyph { gid: gid.into(), dx: 0.0, dy: 0.0 }),
            Glyphs::Placed(glyphs) => glyphs.get(k).copied(),
        }
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = Glyph> + '_ {
        (0..self.len()).map(|k| self.get(k).unwrap_or(Glyph { gid: 0, dx: 0.0, dy: 0.0 }))
    }

    /// The glyphs of a cluster of the paragraph.
    pub fn of(&self, c: &Cluster) -> impl ExactSizeIterator<Item = Glyph> + '_ {
        let end = (c.g1() as usize).min(self.len());
        (c.g0 as usize..end.max(c.g0 as usize)).map(|k| self.get(k).unwrap_or(Glyph { gid: 0, dx: 0.0, dy: 0.0 }))
    }

    /// The glyphs to move or change.
    pub fn to_vec(&self) -> Vec<Glyph> {
        self.iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What fits in the few bytes of a cluster and what goes aside read the same.
    #[test]
    fn clusters_and_glyphs_keep_what_they_are_given() {
        let kinds =
            [ClKind::Text, ClKind::Space, ClKind::Tab, ClKind::LineBreak, ClKind::PageBreak, ClKind::ColumnBreak, ClKind::Object(7), ClKind::Marker];
        for kind in kinds {
            for (len, glyphs, font_notice) in
                [(1, 1, 0), (255, 15, 127), (256, 1, 3), (1, 16, 3), (1, 1, 128), (3, 0, TABLE_BIT | 5), (3, 2, TABLE_BIT | 200)]
            {
                for (obj_h, dot) in [(0.0, true), (12.5, false)] {
                    let c = Cluster::from(ClusterParts {
                        start: 9,
                        end: 9 + len,
                        adv: 4.0,
                        kind,
                        style: 2,
                        g0: 6,
                        g1: 6 + glyphs,
                        break_after: false,
                        obj_h,
                        obj_d: 0.0,
                        run_h: 0.0,
                        dot,
                        kern: 0.0,
                        font_notice,
                    });
                    assert_eq!((c.start(), c.end(), c.g0, c.g1()), (9, 9 + len, 6, 6 + glyphs));
                    assert_eq!((c.kind(), c.dot(), c.font_notice(), c.obj_h()), (kind, dot, font_notice, obj_h));
                    let mut above = c.clone();
                    above.set_above(3.0, 1);
                    assert_eq!((above.end(), above.g1(), above.kind(), above.dot()), (c.end(), c.g1(), kind, dot));
                    assert_eq!((above.obj_h(), above.font_notice()), (3.0, 1));
                }
            }
        }
        for (gid, dx) in [(5, 0.0), (5, -0.0), (5, 1.5), (70_000, 0.0)] {
            let given = [Glyph { gid: 1, dx: 0.0, dy: 0.0 }, Glyph { gid, dx, dy: 0.0 }];
            let kept = Glyphs::from(given.to_vec()).to_vec();
            assert!(kept.iter().zip(&given).all(|(a, b)| (a.gid, a.dx.to_bits(), a.dy.to_bits()) == (b.gid, b.dx.to_bits(), b.dy.to_bits())));
        }
    }
}
