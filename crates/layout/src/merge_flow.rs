//! The text of a vertically merged cell that runs past the rows left on its page.
//!
//! Rows are laid out before they meet a page, and a merged cell's text is drawn with the row it
//! starts in. Where the rows of the merge go on on the next page, so does its text, as in Word: the
//! page keeps the lines that fit beside the rows placed there, and the last row of the merge, which
//! grew to hold the text, splits with it.

use super::ctx::Ctx;
use super::notes::{keep_table_notes, table_notes};
use super::page::PageBuilder;
use super::placed::Placed;
use super::table::{self, CellPart, MergeEdges, RowLayout};

/// What is left to place of a merged cell's text.
pub(crate) struct MergeFlow {
    /// The last row of the merge, and its covered cell there.
    pub end: usize,
    cell: usize,
    /// The top of what is left on the page, once it is known.
    pub top: f32,
    /// What is left, as a row of its own.
    part: RowLayout,
}

/// Take out of `row`, about to be placed whole as the last part of row `ri`, the text of the merged
/// cells that start in it and end below `room`, what the merge can use of the page.
pub(crate) fn take(t: &wordcraft_doc::Table, row: &RowLayout, ri: usize, top: f32, room: f32) -> Option<(RowLayout, Vec<MergeFlow>)> {
    let mut flows = Vec::new();
    let (mut items, mut cells) = (Vec::with_capacity(row.items.len()), Vec::with_capacity(row.cells.len()));
    for part in &row.cells {
        let start = items.len();
        let own = row.items.get(part.items.clone())?;
        let flow = (|| {
            let end = part.end? - part.align.as_ref().map_or(0.0, |a| a.dy);
            let ci = row.items.get(part.content.end..part.items.end)?.iter().find_map(|it| match it {
                Placed::Cell { rect, covered: false, cell, .. } if rect.h > row.height + 0.01 => Some(*cell),
                _ => None,
            })?;
            let last = ri + table::merge_rows_of(t, ri, ci);
            if last == ri || part.content.is_empty() || end + row.bottom <= room + 0.01 {
                return None;
            }
            let dy = part.align.as_ref().map_or(0.0, |a| a.dy);
            let mut text = row.items.get(part.content.clone())?.to_vec();
            text.iter_mut().for_each(|it| it.translate(0.0, -dy));
            let n = text.len();
            let whole = CellPart { top: part.top, items: 0..n, content: 0..n, end: Some(end), align: None };
            let part = RowLayout {
                height: end + row.bottom,
                items: text,
                bottom: row.bottom,
                edge: 0.0,
                close: 0.0,
                cells: vec![whole],
                merge: MergeEdges::default(),
            };
            Some(MergeFlow { end: last, cell: t.cell_at_grid(last, t.grid_col(ri, ci))?, top, part })
        })();
        let content = start + (part.content.start - part.items.start);
        if let Some(flow) = flow {
            items.extend(row.items.get(part.items.start..part.content.start)?.iter().cloned());
            items.extend(row.items.get(part.content.end..part.items.end)?.iter().cloned());
            cells.push(CellPart { top: part.top, items: start..items.len(), content: content..content, end: None, align: None });
            flows.push(flow);
        } else {
            items.extend(own.iter().cloned());
            cells.push(CellPart { items: start..items.len(), content: content..content + part.content.len(), ..part.clone() });
        }
    }
    let row = RowLayout { height: row.height, items, bottom: row.bottom, edge: row.edge, close: row.close, cells, merge: row.merge.clone() };
    (!flows.is_empty()).then_some((row, flows))
}

/// Row `ri` at `y`, the last of the merges in `flows` that end there, holding what is left of their
/// text. It grew by `grown` for the whole text: it keeps what the rest needs.
pub(crate) fn hold(row: &RowLayout, flows: &[MergeFlow], ri: usize, y: f32, grown: f32) -> Option<RowLayout> {
    let mut held = flows.iter().filter(|f| f.end == ri).peekable();
    held.peek()?;
    let mut need = 0.0f32;
    let (mut items, mut cells) = (Vec::with_capacity(row.items.len()), row.cells.clone());
    let mut texts: Vec<Option<(&MergeFlow, f32)>> = cells.iter().map(|_| None).collect();
    for f in held {
        let dy = f.top - y;
        if let (Some(slot), Some(part)) = (texts.get_mut(f.cell), f.part.cells.first()) {
            *slot = Some((f, dy));
            need = need.max(part.end.unwrap_or(0.0) + dy + row.bottom);
        }
    }
    let mut by = need - row.height;
    if by < 0.0 {
        by = if cells.iter().any(|c| c.align.is_some()) { 0.0 } else { by.max(-grown) };
    }
    for (part, text) in cells.iter_mut().zip(texts) {
        let start = items.len();
        let (before, after) = (part.items.start..part.content.start, part.content.end..part.items.end);
        items.extend(row.items.get(before)?.iter().map(|it| taller(it, row.height, by)));
        let content = items.len();
        items.extend(row.items.get(part.content.clone())?.iter().cloned());
        if let Some((f, dy)) = text {
            items.extend(f.part.items.iter().cloned().map(|mut it| {
                it.translate(0.0, dy);
                it
            }));
            part.end = f.part.cells.first().and_then(|c| c.end).map(|e| e + dy);
        }
        let content = content..items.len();
        items.extend(row.items.get(after)?.iter().map(|it| taller(it, row.height, by)));
        (part.items, part.content) = (start..items.len(), content);
    }
    let edges = |edge: &[Placed]| edge.iter().map(|it| taller(it, row.height, by)).collect();
    let merge = MergeEdges { top: edges(&row.merge.top), end: edges(&row.merge.end), ..row.merge.clone() };
    Some(RowLayout { height: row.height + by, items, bottom: row.bottom, edge: row.edge, close: row.close, cells, merge })
}

/// A cell's shading, border or area in a row of height `h` made `by` taller.
fn taller(it: &Placed, h: f32, by: f32) -> Placed {
    let mut it = it.clone();
    match &mut it {
        Placed::Fill { rect, .. } | Placed::Clip { rect, .. } | Placed::Cell { rect, .. } if rect.bottom() >= h - 0.01 => {
            rect.h = (rect.h + by).max(0.0)
        }
        Placed::Rule { y0, y1, .. } => {
            for y in [y0, y1] {
                if *y >= h - 0.01 {
                    *y += by;
                }
            }
        }
        _ => {}
    }
    it
}

/// The page's part of the table ends at `pb.y`: place the text that fits above the page's `foot`,
/// the table being at `x`. Returns where the merges end there.
pub(crate) fn cut(ctx: &mut Ctx, pb: &mut PageBuilder, flows: &mut [MergeFlow], x: f32, foot: f32) -> f32 {
    let mut end = pb.y;
    for f in flows {
        let room = foot - f.top;
        let whole = room >= f.part.height - 0.01;
        let here = if whole {
            end = end.max(f.top + f.part.height);
            f.part.height = 0.0;
            f.part.cells.iter_mut().for_each(|c| (c.items, c.content, c.end) = (0..0, 0..0, None));
            std::mem::take(&mut f.part.items)
        } else if let Some((a, b)) = table::split_row(&f.part, room) {
            f.part = b;
            end = end.max(f.top + a.height);
            a.items
        } else {
            continue;
        };
        let notes = table_notes(ctx, pb, &here);
        if let Some(page) = pb.page() {
            page.items.extend(here.into_iter().map(|mut it| {
                it.translate(x, f.top);
                it
            }));
        }
        keep_table_notes(pb, notes);
    }
    end.min(foot).max(pb.y)
}
