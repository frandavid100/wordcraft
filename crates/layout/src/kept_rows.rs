//! What the rows of the body's long tables were laid out from, and the room they took. A table is
//! one block, so a letter in one of its cells would lay out and place all its pages again: with
//! this the next layout finds the rows that changed, and goes on from the one that started the page
//! before them ([`crate::reuse`]).
//!
//! Only for plain tables: each row's place depends on the rows above and on its own text. One with
//! lists, fields, drawings, notes, merged rows, nested tables or rows kept together is laid out whole.

use std::ops::Range;
use std::sync::Arc;

use wordcraft_doc::props::{RowProps, TableProps, VMerge};
use wordcraft_doc::{Block, Cells, Document, Paragraph, Row, Table};

use super::ctx::Ctx;
use super::para::Grid;
use super::table::{RowLayout, RowSize, TableFrame, TableLayout, TableParts};

/// Shorter tables are soon laid out whole.
const MIN_ROWS: usize = 24;

struct KeptRow {
    props: RowProps,
    cells: Cells,
    size: RowSize,
}

/// A table as it was laid out.
#[derive(Clone)]
pub(crate) struct KeptTable {
    pub(crate) block: usize,
    props: TableProps,
    frame: TableFrame,
    grid: Grid,
    border_bounds: (f32, f32),
    rows: Vec<Arc<KeptRow>>,
}

/// Whether nothing but its own properties and text, and the borders of the row above, decides how
/// `row` is laid out, and nothing but the room left on the page, where it is placed.
fn is_plain(doc: &Document, row: &Row) -> bool {
    let plain = |p: &Paragraph| {
        let rp = doc.styles.resolve_para(&p.props);
        p.objects.is_empty()
            && p.section.is_none()
            && !rp.keep_next
            && !rp.page_break_before
            && p.props.numbering.or(rp.numbering).is_none_or(|n| n.num == 0)
    };
    row.cells.iter().all(|c| {
        c.props.vmerge == VMerge::None
            && !c.props.text_direction.is_turned()
            && c.blocks.iter().all(|b| match &**b {
                Block::Para(p) => plain(p),
                Block::Table(_) => false,
            })
    })
}

impl KeptTable {
    /// Body table `t`, just laid out whole as `laid`. `None` unless it is long and plain.
    pub(crate) fn of(ctx: &Ctx, block: usize, t: &Table, parts: &TableParts, laid: &TableLayout) -> Option<Self> {
        if t.rows.len() < MIN_ROWS || t.rows.len() != laid.rows.len() || t.props.float.is_some() {
            return None;
        }
        if !t.rows.iter().all(|row| is_plain(ctx.doc, row)) {
            return None;
        }
        let keep = |(row, laid): (&Row, &RowLayout)| KeptRow { props: row.props.clone(), cells: row.cells.clone(), size: RowSize::of(laid) };
        Some(KeptTable {
            block,
            props: t.props.clone(),
            frame: parts.frame.clone(),
            grid: ctx.grid,
            border_bounds: laid.border_bounds,
            rows: t.rows.iter().zip(&laid.rows).map(|row| Arc::new(keep(row))).collect(),
        })
    }

    /// Past its last row.
    pub(crate) fn end(&self) -> usize {
        self.rows.len()
    }

    /// The rows of `t` that changed since it was laid out, from the first to the last, `also` among
    /// them. `None` when it has to be laid out whole: not only their text did.
    pub(crate) fn changed_rows(&self, doc: &Document, t: &Table, also: impl Iterator<Item = usize>) -> Option<Range<usize>> {
        if t.props != self.props || t.rows.len() != self.rows.len() {
            return None;
        }
        let same_props = |k: &KeptRow, row: &Row| k.cells.len() == row.cells.len() && k.cells.iter().zip(&row.cells).all(|(a, b)| a.props == b.props);
        let mut changed: Option<Range<usize>> = None;
        let mut add = |ri: usize| changed = Some(changed.take().map_or(ri..ri + 1, |c| c.start.min(ri)..c.end.max(ri + 1)));
        for (ri, (k, row)) in self.rows.iter().zip(&t.rows).enumerate() {
            if k.props != row.props {
                return None;
            }
            if k.cells.same_as(&row.cells) {
                continue;
            }
            if !same_props(k, row) || !is_plain(doc, row) {
                return None;
            }
            add(ri);
        }
        also.filter(|ri| *ri < t.rows.len()).for_each(add);
        Some(changed.unwrap_or(t.rows.len()..t.rows.len()))
    }

    /// Table `t` as it is now that its rows `changed`, with only those rows, its `headers` and the
    /// row after them laid out: the others have their size. `None` when its columns aren't the same any more.
    pub(crate) fn again(
        &self,
        ctx: &mut Ctx,
        t: &Table,
        parts: &TableParts,
        (headers, changed): (usize, Range<usize>),
    ) -> Option<(TableLayout, KeptTable)> {
        if parts.frame != self.frame || ctx.grid != self.grid {
            return None;
        }
        let mut now = self.clone();
        let mut laid = parts.outline(self.border_bounds, self.rows.iter().map(|k| k.size));
        for range in [0..(headers + 1).min(t.rows.len()), changed] {
            let rows = parts.layout(ctx, (super::StoryRef::Body, t, &[self.block as u32]), 1, range.clone()).rows;
            for (ri, row) in range.zip(rows) {
                if let (Some(k), Some(model)) = (now.rows.get_mut(ri), t.rows.get(ri)) {
                    *k = Arc::new(KeptRow { props: model.props.clone(), cells: model.cells.clone(), size: RowSize::of(&row) });
                }
                if let Some(slot) = laid.rows.get_mut(ri) {
                    *slot = row;
                }
            }
        }
        Some((laid, now))
    }
}
