use super::boxes::{BoxInput, FloatPlace, clear_of_float_tables, layout_box};
use super::ctx::{Ctx, with_pct_base};
use super::floats::{AreaKind, WrapArea, align_in, body_wraps, float_rect, leaves_cell, measured_down_the_page, rel_exclusions};
use super::flow::{again, drops_space_after};
use super::headers::{begins_section, header_areas, header_items_cap, header_table_areas, keeps_body_clear, placed_cost};
use super::kept_rows::KeptTable;
use super::merge_flow::{self, MergeFlow};
use super::notes::{NoteBox, keep_table_notes, measure_table_notes, table_notes};
use super::page::{PageBuilder, PageFrame, margin_y, page_frame};
use super::para::block_spans;
use super::placed::Placed;
use super::reuse::{Noting, Place};
use super::{Anchor, Arc, Block, HeightRule, Path, Rect, StoryRef, TableFloat, ViewMode, WrapText, table};

/// What the page's footer keeps the body clear of: its page tables wrap only the intersecting
/// body lines, which resume below them, and so do its floating objects.
pub(crate) fn footer_table_wraps(ctx: &mut Ctx, pb: &PageBuilder) -> Vec<WrapArea> {
    if pb.web || ctx.opts.view == ViewMode::Read {
        return Vec::new();
    }
    let Some(page) = pb.pages.last() else { return Vec::new() };
    let hf = Arc::clone(&ctx.hf);
    let first = begins_section(&hf.sections, pb.pages.iter().rev().nth(1), page);
    let key = (page.section, page.number, first);
    if let Some(areas) = ctx.footer_wraps.get(&key) {
        return areas.clone();
    }
    let body = page.body;
    ctx.footer_wraps.insert(key, Vec::new());
    let doc = ctx.doc;
    let Some((_, sect)) = hf.sections.get(page.section) else { return Vec::new() };
    if sect.text_direction.is_turned() {
        return Vec::new();
    }
    let set = hf.feet.set(page.section);
    let id = if sect.title_page && first {
        set.first
    } else if doc.settings.even_odd_headers && page.number.is_multiple_of(2) {
        set.even.or(set.default)
    } else {
        set.default
    };
    let Some(id) = id else { return Vec::new() };
    let Some(part) = doc.parts.get(&id) else { return Vec::new() };
    let blocks = part.blocks.clone();
    let x = sect.margin_left + sect.gutter;
    let base = hf.defining_width(true, page.section, Some(id));
    let counters = std::mem::take(&mut ctx.counters);
    let boxes = std::mem::take(&mut ctx.boxes);
    let chains = std::mem::take(&mut ctx.chains);
    let fields = ctx.fields.clone();
    let grid = std::mem::take(&mut ctx.grid);
    let track = std::mem::replace(&mut ctx.track_totals, false);
    ctx.fields.page = page.number;
    let areas = again(ctx, 0, |ctx| {
        with_pct_base(ctx, base, |ctx| {
            let story = StoryRef::Part(id);
            let h = layout_box(ctx, BoxInput::other(story, &blocks, sect.text_width(), 0, None)).height;
            let y = sect.page_h - sect.footer - h;
            let frame = PageFrame { sect, margin_area: None, origin: (x, y), number: page.number, mirror: ctx.mirror };
            let laid = layout_box(ctx, BoxInput::other(story, &blocks, sect.text_width(), 0, Some(frame)));
            let at = |(rect, ..): &mut WrapArea| {
                rect.x += x;
                rect.y += y;
            };
            let (mut areas, mut objects) = (laid.page_table_wraps, laid.wraps);
            areas.iter_mut().chain(&mut objects).for_each(at);
            objects.retain(|area| keeps_body_clear(area, (x, x + sect.text_width()), body));
            areas.extend(objects);
            areas
        })
    });
    ctx.counters = counters;
    ctx.boxes = boxes;
    ctx.chains = chains;
    ctx.fields = fields;
    ctx.grid = grid;
    ctx.track_totals = track;
    ctx.footer_wraps.insert(key, areas.clone());
    areas
}

/// The room a table in the text needs to start after a paragraph: its own space above, its repeated
/// header rows and the room its first row can start in (whole, or the part that splits off). A paragraph kept
/// with the table goes over with it when that much is not left, as in Word.
/// Before Word 2013 layout (compatibility mode 15) the header rows may stay alone at the foot of a
/// page, so the paragraph keeps with them only.
pub(crate) fn table_start_need(ctx: &mut Ctx, t: &wordcraft_doc::Table, block: usize, width: f32, page: f32) -> StartNeed {
    let headers = t.rows.iter().take_while(|r| r.props.header).count();
    let legacy_headers_only = headers > 0 && ctx.doc.settings.effective_compat_mode() < wordcraft_doc::COMPAT_MODE_CURRENT;
    let prefix = if legacy_headers_only {
        headers
    } else if let Some(row) = t.rows.get(headers) {
        let extra = if can_split_body_row(row) { table::merge_rows_after(t, headers) } else { 0 };
        let kept = t.rows.iter().skip(headers).take(MAX_KEPT_ROWS).take_while(|r| model_keeps_next(ctx.doc, r)).count();
        headers + 1 + extra.max(kept)
    } else {
        headers
    };
    // A look ahead: list and equation numbers in the cells don't count yet.
    let (counters, eq_count) = (ctx.counters.clone(), ctx.eq_count);
    let tl = table::layout_table_prefix(ctx, StoryRef::Body, t, &[block as u32], width, 1, prefix);
    (ctx.counters, ctx.eq_count) = (counters, eq_count);
    start_need_from_layout(ctx.doc, t, &tl, headers, legacy_headers_only, page)
}

/// The room a table needs to start on a page: that of its header rows and the start of its first
/// row (`least`), and with the rows that keep with the next, up to where the one after them can
/// start (`whole`). `through` is the height of the whole table, when all its rows keep with the next
/// and the last with what follows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct StartNeed {
    pub(crate) least: f32,
    pub(crate) whole: f32,
    pub(crate) through: Option<f32>,
}

/// Most rows of a table looked at ahead of placing it for those that keep with the next.
const MAX_KEPT_ROWS: usize = 128;

/// [`row_keeps_next`] before the row is laid out.
fn model_keeps_next(doc: &wordcraft_doc::Document, row: &wordcraft_doc::Row) -> bool {
    match row.cells.first().and_then(|c| c.blocks.first()).map(|b| &**b) {
        Some(wordcraft_doc::Block::Para(p)) => doc.styles.resolve_para(&p.props).keep_next,
        // The first paragraph of a table that starts the cell (from the page breaks Word saved).
        Some(wordcraft_doc::Block::Table(t)) => t.rows.first().is_some_and(|r| model_keeps_next(doc, r)),
        None => false,
    }
}

fn table_page_break_before(doc: &wordcraft_doc::Document, t: &wordcraft_doc::Table) -> bool {
    row_page_break_before(doc, t, 0)
}

/// Whether row `ri` starts a page: the first paragraph of its first cell has Page Break Before.
/// Word heeds it on any row, but not on the paragraphs of the other cells, nor a page break
/// character in a cell (from the page breaks it saved).
fn row_page_break_before(doc: &wordcraft_doc::Document, t: &wordcraft_doc::Table, ri: usize) -> bool {
    t.rows
        .get(ri)
        .and_then(|r| r.cells.first())
        .and_then(|c| c.blocks.first())
        .and_then(|b| b.as_para())
        .is_some_and(|p| doc.styles.resolve_para(&p.props).page_break_before)
}

fn start_need_from_layout(
    doc: &wordcraft_doc::Document,
    t: &wordcraft_doc::Table,
    tl: &table::TableLayout,
    headers: usize,
    legacy_headers_only: bool,
    page: f32,
) -> StartNeed {
    let same = |need: f32| StartNeed { least: need, whole: need, through: None };
    // A table forced onto a new page by a page break before its first cell always starts on a
    // later page than any preceding kept paragraph, so the paragraph reserves no room (#11068, #11452).
    if table_page_break_before(doc, t) {
        return same(0.0);
    }
    // The kept paragraph precedes the table, so the table isn't at the top of the page (#8395).
    let head = table_space(t.props.space_before) + tl.rows.iter().take(headers).map(|r| r.height).sum::<f32>();
    if legacy_headers_only {
        // With the border below the last of them, as `place_table` places them.
        return same(head + tl.rows.get(headers - 1).map_or(0.0, |r| r.edge));
    }
    // The header rows go with a first body row that starts a page.
    if row_page_break_before(doc, t, headers) {
        return same(0.0);
    }
    let least = head + row_start_need(doc, t, tl, headers);
    // The rows that keep with the next move together, as `place_table` moves them.
    let (mut end, mut kept) = (headers, 0.0);
    while let Some(row) =
        tl.rows.get(end).filter(|r| end + 1 < t.rows.len() && row_keeps_next(doc, t, end, r) && !row_page_break_before(doc, t, end + 1))
    {
        kept += row.height;
        end += 1;
    }
    let whole = if end == headers || end >= tl.rows.len() {
        least
    } else if head + kept > page + 0.01 {
        f32::INFINITY
    } else {
        head + kept + row_start_need(doc, t, tl, end)
    };
    // The last row keeps with what follows the table.
    let last = tl.rows.get(end).filter(|r| end + 1 == t.rows.len() && t.props.float.is_none() && row_keeps_next(doc, t, end, r));
    let through = last.map(|r| head + kept + r.height + r.edge).filter(|h| *h <= page);
    StartNeed { least, whole, through }
}

/// The least room row `ri` starts in.
fn row_start_need(doc: &wordcraft_doc::Document, t: &wordcraft_doc::Table, tl: &table::TableLayout, ri: usize) -> f32 {
    let (Some(row), Some(laid)) = (t.rows.get(ri), tl.rows.get(ri)) else { return 0.0 };
    // ponytail: bisection assumes starting a row gets no harder with more room.
    // Narrowed to well inside the placement checks' 0.01 pt slack, so the need never runs past
    // what placing the row takes (#8449); the cap stops it where f32 can't halve the range further.
    let (mut lo, mut hi) = (0.0f32, laid.height + laid.edge);
    for _ in 0..40 {
        if hi - lo <= 0.004 {
            break;
        }
        let mid = (lo + hi) / 2.0;
        if row_can_start(doc, row, laid, mid, f32::MAX, false) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    // `row_can_start` already takes the fit checks' 0.01 pt of slack, and the kept paragraph's
    // check takes it again against this need: added back, so the paragraph stays only where the
    // row starts under it.
    hi + 0.01
}

fn row_keeps_next(doc: &wordcraft_doc::Document, t: &wordcraft_doc::Table, ri: usize, row: &table::RowLayout) -> bool {
    // The paragraph of a cell merged into the one above isn't laid out, and still counts.
    if let Some(r) = t.rows.get(ri).filter(|r| {
        r.cells.first().is_some_and(|c| {
            c.props.vmerge == wordcraft_doc::props::VMerge::Continue || matches!(c.blocks.first().map(|b| &**b), Some(wordcraft_doc::Block::Table(_)))
        })
    }) {
        return model_keeps_next(doc, r);
    }
    let Some(items) = row.cells.first().and_then(|cell| row.items.get(cell.items.clone())) else { return false };
    let Some((depth, story)) = items
        .iter()
        .filter_map(|item| match item {
            Placed::Cell { table, story, .. } => Some((table.0.len() + 3, *story)),
            _ => None,
        })
        .min_by_key(|(depth, _)| *depth)
    else {
        return false;
    };
    // Word takes the row's keep flag from the first paragraph of its first cell.
    items
        .iter()
        .find_map(|item| match item {
            Placed::Lines { path, story: own, para, .. } if path.0.len() == depth && path.0.last() == Some(&0) && *own == story => {
                Some(para.rp.keep_next)
            }
            _ => None,
        })
        .unwrap_or(false)
}

/// The cut that leaves every row of a nested table marked "can't split" whole: just below the
/// top of the highest such row the cut at `room` runs through, moved up again while it runs
/// through another one (Word moves such a row on with the rest of the outer row, observed in the
/// docxide-pdf `nested-first-row-*-cant1` cases). Like the split itself, a row "runs through"
/// the cut when it ends below the room left for text there, above the row's bottom band; the cut
/// goes that band below the row's top, so the text and rows ending at its top stay.
/// shortcut: the moved row's side borders and shading keep that band's height on the page, and
/// on the next page its cell area and shading start that band less its top margin below its
/// first line (clicks there miss the cell). Only an explicit bottom cell margin or a thick outer
/// border shows it, never Word's defaults; upgrade with a separate drawing cut in split_row that
/// moves a nested cell starting between the limit and the cut whole from its top.
fn nested_keep_cut(doc: &wordcraft_doc::Document, row: &table::RowLayout, room: f32) -> f32 {
    let own = row.items.iter().filter_map(|it| if let Placed::Cell { table, .. } = it { Some(table.0.len()) } else { None }).min();
    // Each nested row's top and bottom when it can't split. A vertically merged cell runs past
    // its own row, so a row ends where its shortest cell does.
    let mut bands: std::collections::BTreeMap<(StoryRef, &[u32], usize), Option<(f32, f32)>> = std::collections::BTreeMap::new();
    // The split runs a cell aligned to the middle or bottom from its top: so do its bands.
    let mut shift = vec![0.0f32; row.items.len()];
    for cell in &row.cells {
        if let Some(al) = &cell.align {
            shift.get_mut(cell.content.clone()).into_iter().flatten().for_each(|d| *d = al.dy);
        }
    }
    for (it, &dy) in row.items.iter().zip(&shift) {
        let Placed::Cell { rect, table, row: r, story, .. } = it else { continue };
        if Some(table.0.len()) <= own {
            continue;
        }
        let rect = Rect { y: rect.y - dy, ..*rect };
        let band = bands
            .entry((*story, table.0.as_slice(), *r))
            .or_insert_with(|| doc.table(*story, table).and_then(|t| t.rows.get(*r)).filter(|r| r.props.cant_split).map(|_| (rect.y, rect.bottom())));
        if let Some((top, bottom)) = band {
            *top = top.min(rect.y);
            *bottom = bottom.min(rect.bottom());
        }
    }
    let below = row.bottom.clamp(0.0, room.max(0.0));
    let mut bands: Vec<(f32, f32)> = bands.into_values().flatten().collect();
    // From the lowest top up: once the cut moves up to a row, the rows starting below it are
    // wholly under it, and a row the old cut ran through still runs through the new one.
    bands.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut cut = room;
    for (top, bottom) in bands {
        let limit = cut - below;
        if top < limit && bottom > limit + 0.01 {
            cut = top + below;
        }
    }
    cut
}

/// [`table::split_row_keeping_cells`] that doesn't split a nested "can't split" row either.
fn split_keeping_nested(doc: &wordcraft_doc::Document, row: &table::RowLayout, room: f32) -> Option<(table::RowLayout, table::RowLayout)> {
    table::split_row_keeping_cells(row, nested_keep_cut(doc, row, room))
}

/// The extent of content that paints with the restart row, including ink outside the row box.
fn merged_content_span(row: &table::RowLayout, unaligned: bool) -> (f32, f32) {
    row.cells
        .iter()
        .filter_map(|cell| {
            let items = row.items.get(cell.items.clone())?;
            let Placed::Cell { rect, covered: false, .. } = items.last()? else { return None };
            let dy = if unaligned { cell.align.as_ref().map_or(0.0, |align| align.dy) } else { 0.0 };
            let content = row.items.get(cell.content.clone())?;
            (rect.h > row.height + 0.01).then_some((content, dy))
        })
        .flat_map(|(content, dy)| content.iter().filter_map(painted_content_span).map(move |(top, bottom)| (top - dy, bottom - dy)))
        .fold((0.0f32, 0.0f32), |(top, bottom), (a, b)| (top.min(a), bottom.max(b)))
}

fn merged_content_bottom(row: &table::RowLayout, unaligned: bool) -> f32 {
    merged_content_span(row, unaligned).1
}

fn painted_content_span(item: &Placed) -> Option<(f32, f32)> {
    match item {
        Placed::Cell { .. } | Placed::Object { .. } => None,
        Placed::Rule { x0, y0, x1, y1, border } => {
            let (dx, dy) = (x1 - x0, y1 - y0);
            let length = dx.hypot(dy);
            (length > 0.0 && border.is_visible()).then(|| {
                let outset = table::border_axis_outset(border, dx.abs() / length);
                (y0.min(*y1) - outset, y0.max(*y1) + outset)
            })
        }
        Placed::Image { rect, spin, .. }
        | Placed::Shape { rect, spin, .. }
        | Placed::Graphic { rect, spin, .. }
        | Placed::Clip { rect, spin, .. } => {
            let bounds = spin.bounds(*rect);
            Some((bounds.y, bounds.bottom()))
        }
        Placed::Lines { .. } | Placed::Fill { .. } => Some(item.vertical_span()),
    }
}

fn is_exact_height(row: &wordcraft_doc::Row) -> bool {
    row.props.height_rule == HeightRule::Exact && row.props.height.is_some_and(|height| height > 0.0)
}

fn can_split_body_row(row: &wordcraft_doc::Row) -> bool {
    !row.props.cant_split && !is_exact_height(row)
}

fn row_can_start(
    doc: &wordcraft_doc::Document,
    row: &wordcraft_doc::Row,
    laid: &table::RowLayout,
    room: f32,
    page_height: f32,
    fit_merge_content: bool,
) -> bool {
    if fit_merge_content && merged_content_bottom(laid, true) > room + 0.01 {
        return false;
    }
    // Whole, the row needs the border below it too, as `place_table` places it.
    if laid.height + laid.edge <= room + 0.01 {
        return true;
    }
    if row.props.header || !can_split_body_row(row) {
        return false;
    }
    if row.props.height_rule == HeightRule::AtLeast && row.props.height.is_some_and(|h| h > room + 0.01 && h <= page_height + 0.01) {
        return false;
    }
    split_keeping_nested(doc, laid, room - laid.close).is_some()
}

/// The row and all earlier columns must leave the new notes above the actual page footer. The row
/// itself also ends above `end`, which a drawing can put higher than the page's bottom.
fn row_fits_notes(pb: &PageBuilder, end: f32, row: &table::RowLayout, notes: &[NoteBox], continuation: bool) -> bool {
    let sep = if pb.notes.is_empty() && !notes.is_empty() { pb.seps.sep_h(false) } else { 0.0 };
    let height: f32 = notes.iter().map(|n| n.h).sum();
    let extra = if continuation {
        let Some(last) = notes.last() else { return false };
        height - last.h + last.first_piece() + pb.seps.notice_h()
    } else {
        height
    };
    let limit = pb.bottom - sep - extra;
    let bottom = pb.y + row.height + row.edge;
    bottom <= end + 0.01 && (notes.is_empty() || pb.body_floor().max(bottom) <= limit + 0.01)
}

/// Split against the notes of the retained lines, not notes whose references move on.
fn split_noted_row(
    ctx: &mut Ctx,
    pb: &PageBuilder,
    end: f32,
    row: &table::RowLayout,
    notes: &[NoteBox],
    whole_cells: bool,
) -> Option<(table::RowLayout, table::RowLayout)> {
    let doc = ctx.doc;
    // The table closes at the page's end: that border needs its room below the lines that stay (as
    // measured for storytold/wordcraft#6640).
    let room = end - pb.y - row.close;
    // Rows without new notes take main's existing path, including its fresh-page escape for
    // a nested row taller than the page. Note fitting must not weaken that keep policy.
    let split = |cut| {
        if whole_cells {
            split_keeping_nested(doc, row, cut)
        } else {
            table::split_row(row, nested_keep_cut(doc, row, cut)).or_else(|| table::split_row(row, cut))
        }
    };
    if notes.is_empty() {
        return split(room);
    }
    if let Some((a, b)) = split(room)
        && row_fits_notes(pb, end, &a, &measure_table_notes(ctx, pb, &a.items), false)
    {
        return Some((a, b));
    }
    let kept = nested_keep_cut(doc, row, room);
    // Keep the fresh-page escape only when the full available room cannot split above the
    // nested row. A smaller trial cut must not make a normally fitting kept row splittable.
    let oversized = !whole_cells && kept < room - 0.01 && table::split_row(row, kept).is_none();
    let keep_cut = |cut| if oversized { cut } else { nested_keep_cut(doc, row, cut) };
    let before = |mut cut| {
        for _ in 0..=row.cells.len() {
            let (a, b, used) = table::split_row_before(row, keep_cut(cut), whole_cells)?;
            let kept = keep_cut(used);
            if kept >= used - 0.01 {
                return Some((a, b, used));
            }
            // Skipping a first-line interval can retreat into another nested kept row.
            // Reapply its boundary before accepting the fragment; each retry moves up.
            cut = kept;
        }
        None
    };
    // Prefixes only gain reference lines as they grow. Skip invalid cut intervals before
    // testing note clearance, so a cut through another cell's first line can't hide a fit.
    // The bounded search avoids scanning every possible cut of a tall cell.
    let (mut lo, mut hi) = (0.0, room.min(row.height - 0.02));
    let mut best = None;
    for _ in 0..24 {
        if hi - lo <= 0.02 {
            break;
        }
        let cut = (lo + hi) * 0.5;
        match before(cut) {
            None => lo = cut,
            Some((a, b, _)) if row_fits_notes(pb, end, &a, &measure_table_notes(ctx, pb, &a.items), false) => {
                lo = cut;
                best = Some((a, b));
            }
            Some((_, _, used)) => hi = used,
        }
    }
    best
}

/// A body table laid out to be placed.
struct Laid {
    table: table::TableLayout,
    /// Whether later layouts can go on from it.
    plain: bool,
    /// Whether only its changed rows were laid out: the others have their sizes only.
    partly: bool,
}

/// Lay out body table `t`, only the rows that changed since the layout `rec` goes on from when it
/// can. `None` when the document has to be laid out whole.
fn lay_out_rows(ctx: &mut Ctx, t: &wordcraft_doc::Table, block: usize, parts: &table::TableParts, rec: &mut Option<Noting<'_, '_>>) -> Option<Laid> {
    let going_on = rec.as_ref().and_then(|(rec, _)| rec.go_on_in(block));
    let inside = going_on.as_ref().is_some_and(|(_, _, row)| row.is_some());
    let headers = t.rows.iter().take_while(|r| r.props.header).count();
    let again = going_on.and_then(|(was, changed, _)| was.again(ctx, t, parts, (headers, changed)));
    let partly = again.is_some();
    if !partly && inside {
        if let Some((rec, _)) = rec {
            rec.lost = true;
        }
        return None;
    }
    let (table, kept) = match again {
        Some((table, kept)) => (table, Some(kept)),
        None => {
            let table = parts.layout(ctx, (StoryRef::Body, t, &[block as u32]), 1, 0..t.rows.len());
            let kept = rec.as_ref().filter(|(rec, _)| rec.is_on()).and_then(|_| KeptTable::of(ctx, block, t, parts, &table));
            (table, kept)
        }
    };
    let plain = kept.is_some();
    if let (Some(kept), Some((rec, _))) = (kept, rec) {
        rec.keep_table(kept);
    }
    Some(Laid { table, plain, partly })
}

/// A page break before the first row's paragraph moves the whole table to a new page, as
/// Word does (and as an ODT table starting a page opens). Before the table is laid out, so
/// its cells' fields (PAGE) are those of the page it lands on.
fn break_page_before(ctx: &mut Ctx, pb: &mut PageBuilder, t: &wordcraft_doc::Table, at: Place) {
    if at.row.is_none() && t.props.float.is_none() && !pb.at_top() && !pb.web && table_page_break_before(ctx.doc, t) {
        pb.new_page(at.block, at.body_top);
        ctx.fields.page = pb.number;
    }
}

/// Notes the state at a row. Whether the layout before was the same from there on.
fn note_row(ctx: &Ctx, pb: &PageBuilder, at: Place, rec: &mut Option<Noting<'_, '_>>) -> bool {
    rec.as_mut().is_some_and(|(rec, endnotes)| rec.at(ctx, pb, at, endnotes))
}

/// Place body table `t`. With `rec` it notes the state where rows start pages, can go on from one
/// of those rows, and stops at one that is reached as in the layout before.
pub(crate) fn place_table(
    ctx: &mut Ctx,
    pb: &mut PageBuilder,
    t: &wordcraft_doc::Table,
    block: usize,
    body_top: f32,
    mut rec: Option<Noting<'_, '_>>,
) {
    let from = rec.as_ref().and_then(|(rec, _)| rec.go_on_in(block)).and_then(|(_, _, row)| row);
    // A floating table stands in no paragraph's way: those around it keep their spacing.
    if t.props.float.is_none() || pb.web {
        pb.prev = None;
    }
    break_page_before(ctx, pb, t, Place { block, row: from, section: pb.sect_idx, body_top });
    let width = pb.col_w();
    let parts = table::TableParts::of(ctx, t, width, 1, false);
    let Some(Laid { table: mut tl, plain, partly }) = lay_out_rows(ctx, t, block, &parts, &mut rec) else { return };
    // One too tall for a page that keeps its vertical offset, and whether it stands there.
    let mut tall: Option<TableFloat> = None;
    let mut at_offset = false;
    // The left edge of one placed on the page or its margins, which is the same in every column.
    let mut page_x = None;
    if let Some(f) = t.props.float.filter(|_| !pb.web) {
        // Before Word 2013 layout (compatibility mode 15) an offset places the first cell's text,
        // so the edge sits a cell margin further out (and the indent further); from it the edge,
        // half its border in.
        let place = FloatPlace::of(ctx, t);
        let h: f32 = tl.rows.iter().map(|r| r.height).sum();
        // Against a whole page, though a continuous section starts partway down this one; and one
        // raised above its paragraph stands that much higher at the top of a page too.
        let raised = if f.v_rel == Anchor::Paragraph && f.v_align.is_none() { (-f.y).clamp(0.0, pb.page_top) } else { 0.0 };
        if h <= pb.uncapped_bottom() - pb.page_top + raised + 0.01 {
            let column = (pb.pages.len(), pb.col);
            let placed = place_floating_table(ctx, pb, (t, &tl), &f, place, block, body_top);
            // Moved on, it leaves the paragraph above it behind.
            if (pb.pages.len(), pb.col) != column {
                pb.prev = None;
            }
            let Some((x, top)) = placed else { return };
            // Running on, it starts where it stands: at its own top (its vertical offset kept),
            // never above the text before it, and at the left edge clearing the floating tables
            // before it gave it.
            pb.y = pb.y.max(top);
            tl.x = x - pb.col_x();
        } else {
            // Too tall for a page: Word lets it run across pages like a table in the text, from
            // its own left edge and top.
            tall = Some(f).filter(|f| f.v_align.is_none());
            at_offset = tall.is_some_and(|f| start_tall_float(ctx, pb, (t, &tl), &f, block, body_top));
            tl.x = float_table_x(pb, tl.width, &f, place, ctx.mirror) - pb.col_x();
        }
        page_x = matches!(f.h_rel, Anchor::Page | Anchor::Margin).then(|| pb.col_x() + tl.x);
        pb.prev = None;
    }
    // Its own space above (ODT), not at the top of a page. One at its offset has it already.
    if from.is_none() && !at_offset && !pb.at_top() {
        pb.y += table_space(t.props.space_before);
    }
    let inline = t.props.float.is_none() && !pb.web;
    let mut remaining: f64 = tl.rows.iter().map(|r| f64::from(r.height)).sum();
    let bound = |remaining: f64| remaining as f32 + tl.rows.last().map_or(0.0, |r| r.edge);
    let (mut x, mut fragment_bottom) = if inline && from.is_none() {
        let first = tl.rows.first().map_or((0.0, 0.0), |row| (row.height + row.edge, -merged_content_span(row, true).0));
        inline_fragment(ctx, pb, (&tl, block), bound(remaining), first, true)
    } else {
        None
    }
    .unwrap_or_else(|| {
        let x = pb.col_x() + tl.x;
        below_floats(ctx, pb, x, x + tl.width, tl.rows.first().map_or(0.0, |r| r.height));
        (x, f32::INFINITY)
    });
    let header_rows: Vec<usize> = (0..t.rows.len()).take_while(|r| t.rows.get(*r).is_some_and(|row| row.props.header)).collect();
    // What one more repeat of the header rows costs (see `MAX_HEADER_ITEMS`; the items repeated
    // so far are counted in the whole layout).
    let header_cap = header_items_cap();
    let header_cost = header_rows
        .iter()
        .filter_map(|i| tl.rows.get(*i))
        .map(|r| r.items.iter().map(|it| placed_cost(it, header_cap)).fold(0, usize::saturating_add).max(1))
        .fold(0, usize::saturating_add);
    // Resolve kept chains once; nested paragraphs cannot keep their enclosing row.
    let mut kept: Vec<(usize, f32)> = (0..tl.rows.len()).map(|i| (i, 0.0)).collect();
    for i in (0..tl.rows.len().saturating_sub(1)).rev() {
        let Some(row) = tl.rows.get(i) else { continue };
        // A row that starts a page can't be kept with.
        if i < header_rows.len() || !row_keeps_next(ctx.doc, t, i, row) || row_page_break_before(ctx.doc, t, i + 1) {
            continue;
        }
        let Some((end, height)) = kept.get(i + 1).copied() else { continue };
        if let Some(group) = kept.get_mut(i) {
            *group = (end, row.height + height);
        }
    }
    // The last row keeps with what follows the table, as far as its rows lead there.
    let (tail, holds_tail) =
        if inline && tl.rows.len() > header_rows.len() && tl.rows.last().is_some_and(|r| row_keeps_next(ctx.doc, t, tl.rows.len() - 1, r)) {
            super::flow::room_below_table(ctx, block, width, pb)
        } else {
            (0.0, false)
        };
    let (repeated_height, header_content_top, header_content_bottom) =
        tl.rows.iter().take(header_rows.len()).fold((0.0f32, 0.0f32, 0.0f32), |(y, top, bottom), row| {
            let (a, b) = merged_content_span(row, false);
            (y + row.height, top.min(y + a), bottom.max(y + b))
        });
    let doc = ctx.doc;
    // A paragraph above that keeps with the table has already moved to where all of it fits, if it
    // does: here the rows break where the page ends, rather than leave that paragraph on its own.
    let above = block.checked_sub(1).and_then(|b| doc.body.get(b)).and_then(|b| b.as_para());
    let led = above.is_some_and(|p| doc.styles.resolve_para(&p.props).keep_next);
    let kept_next_cannot_start = |ri: usize, room: f32, page_height: f32, fit_merge_content: bool| {
        if led && ri == header_rows.len() {
            return false;
        }
        if ri.checked_sub(1).and_then(|prev| kept.get(prev)).is_some_and(|&(end, _)| end >= ri) {
            return false;
        }
        kept.get(ri).is_some_and(|&(end, height)| {
            let below = if tail > 0.0 && end + 1 == t.rows.len() { tl.rows.last().map_or(0.0, |r| r.height + r.edge) + tail } else { 0.0 };
            if end == ri && below == 0.0 {
                return false;
            }
            // Rows that no page holds together still start on one of their own, as in Word, and
            // break where it ends.
            if height + below > page_height + 0.01 {
                return inline && !fit_merge_content && room < page_height - 0.01;
            }
            if below > 0.0 {
                return height + below > room + 0.01;
            }
            let (Some(next), Some(laid)) = (t.rows.get(end), tl.rows.get(end)) else { return false };
            !row_can_start(doc, next, laid, room - height, page_height, fit_merge_content)
        })
    };
    // Whether row `ri` keeps with the next one, or the last with what follows the table: it isn't
    // split where the page ends, but starts the next page with what it is kept with (from the page
    // breaks Word saved).
    let keeps = |ri: usize, page_height: f32| {
        let last = tl.rows.get(ri).filter(|_| holds_tail && tail > 0.0 && ri + 1 == t.rows.len());
        last.is_some_and(|r| r.height + r.edge + tail <= page_height + 0.01) || kept.get(ri).is_some_and(|&(end, _)| end > ri)
    };
    let first_painted_row = |row: &table::RowLayout, headers: f32| {
        let (content_top, content_bottom) = merged_content_span(row, true);
        let (header_top, header_bottom) = if headers > 0.0 { (header_content_top, header_content_bottom) } else { (0.0, 0.0) };
        let leading = f32::max(-header_top, -headers - content_top);
        let first = (headers + (row.height + row.edge).max(content_bottom)).max(header_bottom);
        ((first, leading), header_bottom)
    };
    let resume_here =
        |ctx: &mut Ctx, pb: &PageBuilder, (boundary, x): (f32, f32), (ri, row): (usize, &table::RowLayout), remaining: f32, headers: f32| {
            if boundary >= pb.bottom {
                return None;
            }
            let ((first, leading), header_bottom) = first_painted_row(row, headers);
            let top = boundary.max(pb.y);
            let start = fit_inline_fragment(ctx, pb, (&tl, block), (remaining + headers).max(first), (first, leading), (top, Some(x)), false)?;
            let room = pb.bottom.min(start.bottom) - start.top - headers;
            // A band that reaches the page bottom still has to hold the painted content.
            (header_bottom <= headers + room + 0.01 && row_can_start(ctx.doc, t.rows.get(ri)?, row, room, pb.bottom - pb.top - headers, true))
                .then_some(start)
        };
    // `to_page`: to the next page, past the columns left on this one.
    let advance_fragment =
        |ctx: &mut Ctx, pb: &mut PageBuilder, (ri, row): (usize, &table::RowLayout), remaining: f32, headers: f32, to_page: bool| {
            // A drawing can leave too little room even after a column advance. Allow the remaining
            // columns and a new page before leaving the oversized-row behavior to the row placer.
            let mut advances_left = pb.cols.len().max(1);
            loop {
                if to_page && advances_left == pb.cols.len().max(1) {
                    pb.new_page(block, body_top);
                } else {
                    pb.advance(block, body_top);
                }
                let x = page_x.unwrap_or_else(|| pb.col_x() + tl.x);
                if inline {
                    below_header_objects(ctx, pb, x, x + tl.width);
                }
                let top = pb.y;
                let ((first, leading), header_bottom) = first_painted_row(row, headers);
                let (x, bottom) =
                    if inline { inline_fragment(ctx, pb, (&tl, block), (remaining + headers).max(first), (first, leading), false) } else { None }
                        .unwrap_or_else(|| (x, f32::INFINITY));
                let room = pb.bottom.min(bottom) - pb.y - headers;
                // At an unobstructed region's top, retain the ordinary oversized-row fallback.
                // If a drawing shortened or moved the band, check the content and repeated headers.
                let unobstructed_top = bottom >= pb.bottom && pb.y <= top;
                let fits_band = || {
                    header_bottom <= headers + room + 0.01
                        && t.rows.get(ri).is_some_and(|r| row_can_start(ctx.doc, r, row, room, pb.bottom - top - headers, true))
                        && !kept_next_cannot_start(ri, room, pb.bottom - top - headers, true)
                };
                if advances_left == 0 || unobstructed_top || fits_band() {
                    return (x, bottom);
                }
                advances_left -= 1;
            }
        };
    // Moved to another page or column before any of its rows is placed, a tall floating table
    // has its offset there too, where its first rows can start and stay with those they keep.
    let back_to_offset = |ctx: &mut Ctx, pb: &mut PageBuilder, headers: f32| {
        if let Some(top) = tall.as_ref().and_then(|f| tall_float_start(ctx, pb, (t, &tl), f, pb.y, body_top))
            && !kept_next_cannot_start(header_rows.len(), pb.bottom - top - headers, pb.next_room(body_top) - headers, false)
        {
            pb.y = top;
        }
    };
    // The preceding fragment of a merge closes at its last row. Reset this when a gap
    // in the same column starts the next fragment, just as on a page or column break.
    let last_region = std::cell::Cell::new(None);
    // Where the items of this table's current fragment start; none before a body row is placed.
    let page_from = std::cell::Cell::new(None::<usize>);
    let pending_end: std::cell::RefCell<Vec<Placed>> = std::cell::RefCell::new(Vec::new());
    let pending_spans: std::cell::RefCell<Vec<(f32, f32)>> = std::cell::RefCell::new(Vec::new());
    let in_spans = |spans: &[(f32, f32)], rect: &Rect| spans.iter().any(|&(sx, sw)| (rect.x - sx).abs() < 0.01 && (rect.w - sw).abs() < 0.01);
    let (doc, mirror) = (ctx.doc, ctx.mirror);
    let place = |pb: &mut PageBuilder, row: &table::RowLayout, (x, bottom): (f32, f32), body: bool| {
        let y = pb.y;
        let from = pb.pages.last().map_or(0, |pg| pg.items.len());
        let limit = pb.bottom.min(bottom).max(y + row.height);
        // A merged cell runs over the pages of its rows: on each its area is the rows there.
        let region = Some((pb.number, pb.col));
        let starts_fragment = body && last_region.get() != region;
        if body {
            last_region.set(region);
            *pending_end.borrow_mut() = row
                .merge
                .end
                .iter()
                .map(|it| {
                    let mut it = it.clone();
                    it.translate(x, y);
                    it
                })
                .collect();
            *pending_spans.borrow_mut() = row.merge.spans.iter().map(|&(mx, mw)| (x + mx, mw)).collect();
        }
        if let Some(pg) = pb.page() {
            if starts_fragment {
                page_from.set(Some(pg.items.len()));
            }
            // Continuing shading and pictures go under the row's content and borders.
            // The merge's opening border still goes above the row.
            let top = if starts_fragment { row.merge.top.as_slice() } else { &[] };
            let is_background = |it: &&Placed| matches!(it, Placed::Fill { .. } | Placed::Clip { .. });
            let backgrounds = top.iter().filter(is_background);
            let rules = top.iter().filter(|it| !is_background(it));
            for it in backgrounds.chain(&row.items).chain(rules) {
                let mut it = it.clone();
                let is_merge = match &it {
                    Placed::Fill { rect, .. } | Placed::Clip { rect, .. } | Placed::Cell { rect, .. } => in_spans(&row.merge.spans, rect),
                    _ => false,
                };
                it.translate(x, y);
                // The merged cell's area ends at this page's bottom, #8872 / #9191.
                if is_merge
                    && let Placed::Fill { rect, .. } | Placed::Clip { rect, .. } | Placed::Cell { rect, .. } = &mut it
                    && rect.bottom() > limit
                {
                    rect.h = (limit - rect.y).max(0.0);
                }
                pg.items.push(it);
            }
        }
        place_outside_cells(doc, pb, mirror, from);
        pb.y += row.height;
        pb.content_bottom = pb.content_bottom.max(pb.y);
    };
    // The fragment ends here: close the merges that run on.
    // Their text can end below the last row, at `bottom`: they close there.
    let close_merges = |pb: &mut PageBuilder, bottom: f32| {
        let mut end = std::mem::take(&mut *pending_end.borrow_mut());
        let spans = std::mem::take(&mut *pending_spans.borrow_mut());
        let rows_end = pb.y;
        if bottom > rows_end {
            end.iter_mut().for_each(|it| it.translate(0.0, bottom - rows_end));
            pb.content_bottom = pb.content_bottom.max(bottom);
        }
        if let Some(pg) = pb.page() {
            // Only merged cell areas end with the last row of this fragment (#9191).
            for it in pg.items.iter_mut().skip(page_from.get().unwrap_or(usize::MAX)) {
                if let Placed::Fill { rect, .. } | Placed::Clip { rect, .. } | Placed::Cell { rect, .. } = it
                    && in_spans(&spans, rect)
                    && rect.y < bottom
                    && rect.bottom() > bottom
                {
                    rect.h = bottom - rect.y;
                }
                // The sides of a merge that closes below the rows reach its end.
                if bottom > rows_end
                    && let Placed::Rule { x0, x1, y1, .. } = it
                    && (*x0 - *x1).abs() < 0.01
                    && (*y1 - rows_end).abs() < 0.01
                    && spans.iter().any(|&(sx, sw)| (*x0 - sx).abs() < 1.0 || (*x0 - sx - sw).abs() < 1.0)
                {
                    *y1 = bottom;
                }
            }
            pg.items.extend(end);
        }
        page_from.set(None);
        last_region.set(None);
    };
    // Measured in Word: an at-least row's minimum height is reserved, not split. Where less room
    // than that is left on a page that already holds something, the row starts the next page
    // whole; a row taller than a page then splits from the top of that page.
    let next_page = pb.next_room(body_top);
    let short_of_min = |ri: usize, room: f32| {
        // One at the offset of a tall floating table can't be whole on the next page either: it
        // splits here.
        let page = next_page - repeated_height;
        let split_at_offset = |h: f32| tall.is_some() && ri == header_rows.len() && h > page + 0.01;
        t.rows
            .get(ri)
            .is_some_and(|r| r.props.height_rule == HeightRule::AtLeast && r.props.height.is_some_and(|h| h > room + 0.01 && !split_at_offset(h)))
    };
    let align_merge = |ctx: &mut Ctx, ri, room: f32| tl.align_row_in(ctx, t, &[block as u32], ri, room.max(0.0));
    // Like Word, repeated header rows don't stay alone at the bottom of a page: when the first row
    // after them can't start under them there, or starts there but moves on with the rows it is
    // kept with (#6870), the table starts on the next page. Before Word 2013 layout
    // (compatibility mode 15) they do (measured in modes 12 and 14).
    let first = header_rows.len();
    if from.is_none()
        && !header_rows.is_empty()
        && ctx.doc.settings.effective_compat_mode() >= wordcraft_doc::COMPAT_MODE_CURRENT
        && (!pb.at_top() || fragment_bottom < pb.bottom)
        && let Some(row) = tl.rows.get(first)
    {
        let room = pb.bottom.min(fragment_bottom) - pb.y - repeated_height;
        let splittable = t.rows.get(first).is_some_and(can_split_body_row);
        // The body row's merge can need more room than its row box. Use the same
        // alignment and the same drawing boundary as the row placement below.
        let merge_overflows = fragment_bottom < pb.bottom && {
            let aligned = align_merge(ctx, first, room);
            merged_content_bottom(aligned.as_ref().unwrap_or(row), false) > room + 0.01
        };
        let row_cannot_start =
            row.height + row.edge > room + 0.01 && (short_of_min(first, room) || !(splittable && split_keeping_nested(ctx.doc, row, room).is_some()));
        let kept_rows_move_on = !pb.web
            && (row.height + row.edge <= room + 0.01 || keeps(first, pb.bottom - body_top - repeated_height))
            && kept_next_cannot_start(first, room, pb.bottom - body_top - repeated_height, fragment_bottom < pb.bottom);
        // The body row starts a page: its header rows go there with it.
        let to_page = !pb.web && row_page_break_before(ctx.doc, t, first);
        if merge_overflows || row_cannot_start || kept_rows_move_on || to_page {
            let height = bound(remaining) - repeated_height;
            let resumed = resume_here(ctx, pb, (fragment_bottom, x), (first, row), height, repeated_height).filter(|start| {
                let room = pb.bottom.min(start.bottom) - start.top - repeated_height;
                !to_page && !kept_next_cannot_start(first, room, pb.bottom - body_top - repeated_height, true)
            });
            if let Some(start) = resumed {
                pb.y = start.top;
                fragment_bottom = start.bottom;
            } else {
                (x, fragment_bottom) = advance_fragment(ctx, pb, (first, row), height, repeated_height, to_page);
                back_to_offset(ctx, pb, repeated_height);
            }
        }
    }
    // For the move-on rule, the table's own header rows at the top of a page leave it empty.
    let table_at_top = pb.at_top();
    // A row with Page Break Before starts a page, unless its header rows have just done so.
    let (web, started) = (pb.web, pb.at_page_top());
    let starts_page =
        |doc: &wordcraft_doc::Document, ri: usize| ri > 0 && ri >= first && !web && !(ri == first && started) && row_page_break_before(doc, t, ri);
    // The room a merge starting in row `ri` has on a page with `room` left: down to the bottom of
    // the last of its rows placed there (#8529), or to the page's bottom where a row splits. The
    // rows placed are those that fit whole and stay with the rows they are kept with, up to a row
    // that can't start in the room left: that row moves on whole.
    let merge_room = |doc: &wordcraft_doc::Document, ri: usize, room: f32, page_height: f32, (web, obstructed): (bool, bool)| {
        let mut used = 0.0f32;
        for (rj, r) in tl.rows.iter().enumerate().skip(ri) {
            if used > 0.0 && starts_page(doc, rj) {
                return used;
            }
            if used + r.height + r.edge <= room + 0.01 {
                // A fitting row kept with rows that can't start below it moves on with them,
                // as does one whose own merge's content overflows an obstructed band.
                let defer_kept = used > 0.0
                    && !web
                    && rj.checked_sub(1).and_then(|prev| kept.get(prev)).is_none_or(|&(end, _)| end < rj)
                    && kept_next_cannot_start(rj, room - used, page_height, obstructed);
                let defer_merge = used > 0.0 && obstructed && used + merged_content_bottom(r, true) > room + 0.01;
                if defer_kept || defer_merge {
                    return used;
                }
                used += r.height;
                continue;
            }
            let starts = t.rows.get(rj).is_some_and(|next| row_can_start(doc, next, r, room - used, page_height, obstructed));
            return if !starts && used > 0.0 { used } else { room };
        }
        room
    };
    // The text of merged cells still to place, beside the rows they run on over.
    let mut flows: Vec<MergeFlow> = Vec::new();
    for (ri, row) in tl.rows.iter().enumerate().skip(from.unwrap_or(0)) {
        let at_margin = fragment_bottom == f32::INFINITY && x == pb.col_x() + tl.x && pb.excl.is_empty() && pb.cols.len() == 1;
        let reached = Place { block, row: Some(ri), section: pb.sect_idx, body_top };
        if plain && ri > header_rows.len() && at_margin && note_row(ctx, pb, reached, &mut rec) {
            return;
        }
        // One that is as it was has only its size so far.
        let unmade = partly && row.cells.is_empty();
        let now = unmade.then(|| parts.layout(ctx, (StoryRef::Body, t, &[block as u32]), 1, ri..ri + 1).rows.pop()).flatten();
        let row = now.as_ref().unwrap_or(row);
        // Word never splits a row of an exact height: it moves on whole.
        let splittable = ri >= header_rows.len() && t.rows.get(ri).is_some_and(can_split_body_row);
        // A Can't Split row (not an exact one) that is taller than a page splits where the page
        // ends, as in Word (measured with synthetic documents): it moves to a new page first
        // when it fits there, and only on a page it still doesn't fit does it break.
        let splits_when_too_tall = ri >= header_rows.len() && t.rows.get(ri).is_some_and(|r| r.props.cant_split && !is_exact_height(r));
        let mut rest: Option<table::RowLayout> = None;
        // The row adjusted for where it lands, when a merge starting in it runs past the
        // end of that page (its text is drawn with this row, so it can't be aligned below it).
        let mut aligned: Option<table::RowLayout> = None;
        // The row with what is left of the text of the merges that end in it.
        let mut held: Option<table::RowLayout> = None;
        let grown = tl.grown.get(ri).copied().unwrap_or(0.0);
        let has_merge = tl.has_adjustable_merge(ri);
        // On a new page holding only the repeated header rows.
        let mut fresh = false;
        // Nothing but this table's header rows above it on a page it started at the top of.
        let under_top_headers = ri == first && table_at_top;
        let page_break = starts_page(ctx.doc, ri);
        // Each pass places the part of the row that fits, then breaks the page.
        for _ in 0..1000 {
            let bottom = pb.bottom.min(fragment_bottom);
            let obstructed = bottom < pb.bottom;
            if rest.is_none() && has_merge {
                let room = merge_room(ctx.doc, ri, (bottom - pb.y).max(0.0), pb.bottom - body_top - repeated_height, (pb.web, obstructed));
                aligned = align_merge(ctx, ri, room);
            }
            if rest.is_none() {
                held = merge_flow::hold(aligned.as_ref().unwrap_or(row), &flows, ri, pb.y, grown);
            }
            let cur = rest.as_ref().or(held.as_ref()).or(aligned.as_ref()).unwrap_or(row);
            // Move the restart row with its content if only the row box fits above the drawing.
            // The merge's background can be split, but the restart paints its whole content.
            let defer_merge = obstructed && pb.y + merged_content_bottom(cur, false) > bottom + 0.01;
            let notes = measure_table_notes(ctx, pb, &cur.items);
            // A fitting kept row follows the next row when that row cannot start below it.
            // Move only the prefix's start; an oversized follower cannot separate its kept rows.
            let to_page = page_break && rest.is_none() && !pb.at_page_top() && !fresh;
            let defer_kept = to_page
                || ((pb.y + cur.height <= bottom + 0.01 || keeps(ri, pb.bottom - body_top - repeated_height))
                    && !pb.web
                    && (obstructed || (!pb.at_top() && !fresh))
                    && rest.is_none()
                    && kept_next_cannot_start(ri, bottom - pb.y, pb.bottom - body_top - repeated_height, obstructed));
            // A row another row follows needs room for the border below it too (measured in Word).
            if row_fits_notes(pb, bottom, cur, &notes, false) && !(defer_kept || defer_merge) {
                break;
            }
            // An at-least row with less room than its minimum moves on whole, unless nothing
            // is above it on this page (moving on would gain nothing).
            let room = bottom - pb.y;
            // Its first part on a page that already holds something leaves no cell empty
            // (#4272): moving on can give the cell room there.
            let first_part = rest.is_none() && (obstructed || (!pb.at_top() && !fresh && !under_top_headers));
            let moves_on = first_part && short_of_min(ri, room);
            // A row that fits the room but for the border below it is still placed whole.
            let too_tall_to_keep = splits_when_too_tall && !first_part && cur.height > room + 0.01;
            let split = match ((splittable || too_tall_to_keep) && !(moves_on || defer_kept || defer_merge), first_part) {
                (false, _) => None,
                (true, first) => split_noted_row(ctx, pb, bottom, cur, &notes, first).or_else(|| {
                    let whole_page = !first && !obstructed && (pb.at_top() || fresh);
                    if whole_page { table::split_after_tall_line(cur, room) } else { None }
                }),
            };
            match split {
                Some((a, b)) => {
                    let notes = table_notes(ctx, pb, &a.items);
                    place(pb, &a, (x, fragment_bottom), true);
                    keep_table_notes(pb, notes);
                    rest = Some(b);
                    flows.retain(|f| f.end != ri);
                }
                // An indivisible reference line may keep the first piece of a long note;
                // flush_notes carries the remainder, just as it does for body paragraphs.
                None if !(defer_kept || defer_merge) && row_fits_notes(pb, bottom, cur, &notes, true) => break,
                // Like Word, a row that does not fit on an empty page, or under the header rows
                // repeated there, can run into the bottom margin. A drawing boundary requires
                // another fragment before the rest of the row can be placed.
                None if !obstructed && (pb.at_top() || fresh) => break,
                None => {}
            }
            let next = rest.as_ref().unwrap_or(row);
            let height = bound(remaining - f64::from(row.height) + f64::from(next.height));
            // Keep the table's x in this column. Close and reopen merges around the gap without
            // repeating the header unless the table actually moves to another region.
            let foot = pb.bottom.min(fragment_bottom);
            if !to_page
                && let Some(start) = resume_here(ctx, pb, (fragment_bottom, x), (ri, next), height, 0.0)
                && (rest.is_some()
                    || !kept_next_cannot_start(ri, pb.bottom.min(start.bottom) - start.top, pb.bottom - body_top - repeated_height, true))
            {
                let end = merge_flow::cut(ctx, pb, &mut flows, x, foot);
                close_merges(pb, end);
                pb.y = start.top;
                flows.iter_mut().for_each(|f| f.top = pb.y);
                fragment_bottom = start.bottom;
                fresh = false;
                continue;
            }
            let end = merge_flow::cut(ctx, pb, &mut flows, x, foot);
            close_merges(pb, end);
            // Size and position the next fragment with its repeated headers, before drawing them.
            let repeat = ri >= header_rows.len() && ctx.header_repeats.saturating_add(header_cost) <= header_cap;
            let headers = if repeat { repeated_height } else { 0.0 };
            (x, fragment_bottom) = advance_fragment(ctx, pb, (ri, next), height, headers, to_page);
            if ri == 0 && rest.is_none() {
                back_to_offset(ctx, pb, 0.0);
            }
            if repeat {
                ctx.header_repeats = ctx.header_repeats.saturating_add(header_cost);
                for h in header_rows.iter().filter_map(|hr| tl.rows.get(*hr)) {
                    place(pb, h, (x, fragment_bottom), false);
                }
            }
            flows.iter_mut().for_each(|f| f.top = pb.y);
            fresh = true;
        }
        let last = rest.as_ref().or(held.as_ref()).or(aligned.as_ref()).unwrap_or(row);
        flows.retain(|f| f.end != ri);
        // Its merged cells whose text ends below the foot of the page go on on the next one.
        let bottom = pb.bottom.min(fragment_bottom);
        let flowing = if ri < header_rows.len() || bottom < pb.bottom { None } else { merge_flow::take(t, last, ri, pb.y, bottom - pb.y) };
        let last = match &flowing {
            Some((row, _)) => row,
            None => last,
        };
        let notes = table_notes(ctx, pb, &last.items);
        place(pb, last, (x, fragment_bottom), true);
        keep_table_notes(pb, notes);
        flows.extend(flowing.into_iter().flat_map(|(_, f)| f));
        remaining -= f64::from(row.height);
    }
    // Its own space below (ODT).
    pb.y += table_space(t.props.space_after);
}

/// The most space a table's own space above or below can add, points (22 inches, Word's
/// largest paragraph spacing).
const MAX_TABLE_SPACE: f32 = 1584.0;

fn table_space(space: Option<f32>) -> f32 {
    space.filter(|s| s.is_finite() && *s > 0.0).map_or(0.0, |s| s.min(MAX_TABLE_SPACE))
}

// A body block is either a paragraph or a table, so this cannot collide with a paragraph's
// object index in the early-float map.
const FLOATING_TABLE_OBJECT: usize = usize::MAX;

/// Where the page's wrap areas hold floating table `block`, known from the page's start.
fn seeded_table(pb: &PageBuilder, block: usize) -> Option<usize> {
    let early = pb.early.get(&pb.pages.len().saturating_sub(1))?;
    early.iter().position(|(b, k, _)| (*b, *k) == (block, FLOATING_TABLE_OBJECT)).filter(|k| *k < pb.seeded)
}

/// Remember a floating table which intersects earlier text. Like a floating drawing, it must
/// be known before that text is laid out on the next pass. Keep an existing seed after the text
/// moves clear of it, and replace that seed's exclusion instead of appending it twice.
fn remember_floating_table(ctx: &mut Ctx, pb: &mut PageBuilder, block: usize, area: WrapArea, covers_text: bool) {
    let page = pb.pages.len().saturating_sub(1);
    let key = (block, FLOATING_TABLE_OBJECT);
    let seed = seeded_table(pb, block);
    let above = (area.0.y < pb.y - 0.5 && (covers_text || seed.is_some())).then(|| (page, area.clone()));
    ctx.floats_above.insert(key, above);
    if let Some(slot) = seed.and_then(|k| pb.excl.get_mut(k)) {
        *slot = area.clone();
    } else {
        pb.excl.push(area.clone());
    }
    pb.float_tables.push(area.0);
}

/// Where a floating table's top is measured from: a start and a height on the page. One anchored
/// to the text is measured from where the next paragraph starts.
fn float_table_v_area(pb: &PageBuilder, f: &TableFloat, text_y: f32) -> (f32, f32) {
    match f.v_rel {
        Anchor::Page => (0.0, pb.sect.page_h),
        Anchor::Margin => margin_y(&page_frame(pb, false)),
        _ => (text_y, 0.0),
    }
}

/// Where the paragraph that floating table `block` is anchored to starts: the next one in the text.
/// It takes away the space after of the paragraph above the table when it would without the table
/// between them (contextual spacing), and the table's offset counts from there.
fn anchor_top(ctx: &Ctx, pb: &PageBuilder, block: usize) -> f32 {
    let Some(above) = pb.prev.as_ref().filter(|above| above.2 > 0.0 && !pb.at_top()) else { return pb.y };
    let mut after = ctx.doc.body.get(block + 1..).unwrap_or_default().iter();
    let anchor = after.find(|b| !matches!(&***b, Block::Table(t) if t.props.float.is_some()));
    let drops = anchor.and_then(|b| b.as_para()).is_some_and(|p| drops_space_after(above, &ctx.doc.styles.resolve_para(&p.props), ctx.list_of(p)));
    if drops { pb.y - above.2 } else { pb.y }
}

/// Move `pb.y` to the top of floating table `tl`, too tall for a page, which runs across pages in
/// the text: its vertical offset holds on the page it starts on, as in Word, but never takes it
/// above the text before it. Where its first rows can't start there, it starts on the next page,
/// at its offset again. Returns whether it stands at its offset.
fn start_tall_float(
    ctx: &mut Ctx,
    pb: &mut PageBuilder,
    (t, tl): (&wordcraft_doc::Table, &table::TableLayout),
    f: &TableFloat,
    block: usize,
    body_top: f32,
) -> bool {
    for attempt in 0..2 {
        if let Some(top) = tall_float_start(ctx, pb, (t, tl), f, anchor_top(ctx, pb, block), body_top) {
            pb.y = top;
            return true;
        }
        if attempt > 0 || pb.at_page_top() {
            break;
        }
        pb.advance(block, body_top);
    }
    false
}

/// Where floating table `tl`, too tall for a page, starts on this one by its vertical offset and
/// its own space above (ODT); `None` where its header rows and the first row after them can't.
fn tall_float_start(
    ctx: &Ctx,
    pb: &PageBuilder,
    (t, tl): (&wordcraft_doc::Table, &table::TableLayout),
    f: &TableFloat,
    text_y: f32,
    body_top: f32,
) -> Option<f32> {
    let top = float_table_v_area(pb, f, text_y).0 + f.y;
    // Nothing stands above one at the top of a page, which can start in the top margin.
    let top = if pb.at_page_top() && f.v_rel != Anchor::Paragraph { top.max(0.0) } else { top.max(text_y) };
    let top = if top > pb.top + 0.01 { top + table_space(t.props.space_before) } else { top };
    // Before Word 2013 layout header rows can stay alone at the foot of a page.
    let together = ctx.doc.settings.effective_compat_mode() >= wordcraft_doc::COMPAT_MODE_CURRENT;
    let mut headers = 0.0;
    for (row, laid) in t.rows.iter().zip(&tl.rows) {
        if !row_can_start(ctx.doc, row, laid, pb.bottom - top - headers, pb.next_room(body_top) - headers, false) {
            return None;
        }
        if !(row.props.header && together) {
            break;
        }
        headers += laid.height;
    }
    Some(top)
}

/// The room beside a floating table, points, below which one that runs off the page goes on across
/// the pages in the text: an inch (by the breaks and page counts Word saved in published
/// documents, those with less run on and those with more mostly move whole).
const RUNS_ON_BESIDE: f32 = 72.0;

/// Place floating table `tl` (`w:tblpPr`): at its own position, which takes no room in the text
/// flow; the text it meets before and after it wraps around it. `None` once placed; for a table
/// placed relative to the paragraph that would run off the page and leaves no usable width beside
/// it, nothing is placed and its left edge and top are returned: the caller runs it on in the
/// text from there.
fn place_floating_table(
    ctx: &mut Ctx,
    pb: &mut PageBuilder,
    (t, tl): (&wordcraft_doc::Table, &table::TableLayout),
    f: &TableFloat,
    place: FloatPlace,
    block: usize,
    body_top: f32,
) -> Option<(f32, f32)> {
    let h: f32 = tl.rows.iter().map(|r| r.height).sum::<f32>().clamp(0.0, 100_000.0);
    let w = tl.width.clamp(1.0, 100_000.0);
    let [dl, dt, dr, db] = f.dist_from_text();
    for attempt in 0..2 {
        let h_area = float_table_h_area(pb, f, ctx.mirror);
        // The text a table anchored to it stands in: where the next paragraph starts.
        let v_area = float_table_v_area(pb, f, anchor_top(ctx, pb, block));
        let x = float_table_x(pb, w, f, place, ctx.mirror);
        let mut obstacles = if f.overlap { Vec::new() } else { header_table_areas(ctx, pb) };
        obstacles.extend_from_slice(&pb.float_tables);
        // Moved below another, it keeps its distance from the text's edge, half its border in.
        let r = clear_of_float_tables(
            Rect::new(x, align_in(v_area, f.y, h, f.v_align), w, h),
            f,
            ctx.doc.settings.effective_compat_mode() >= 15,
            h_area.0 - place.out(None),
            &obstacles,
        );
        let r = if f.overlap && f.v_rel == Anchor::Paragraph { below_tables_before(r, dt, &pb.float_table_boxes) } else { r };
        // Known from the page's start, a raised table stays where the text before it made room:
        // moving with its paragraph, which that room pushed down, it would leave the gap empty.
        let raised = f.v_rel == Anchor::Paragraph && f.v_align.is_none() && f.y < 0.0;
        let seed = raised.then(|| seeded_table(pb, block)).flatten().and_then(|k| pb.excl.get(k)).map(|(area, ..)| area.y + dt);
        let r = seed.map_or(r, |y| Rect { y, ..r });
        // Raised past the paper's edge it would not be seen at all.
        let r = if f.v_rel == Anchor::Paragraph && r.y < 0.0 { Rect { y: pb.top, ..r } } else { r };
        let area = r.inset(-dl, -dt, -dr, -db);
        // A table placed relative to the paragraph that would run off the page runs on across the
        // pages in the text from where it stands when it leaves no usable width beside it, as Word
        // does (#2359). Narrower ones keep the move-to-the-next-page rule until split pieces can
        // float, so the following text still wraps beside them. One placed on the page or margin
        // moves to the next page with its anchor, like Word, when it would cover the text already
        // on the page and doesn't fit below it.
        // Floating tables take no room in the text, so a page can hold some and still be at its top.
        let moved_on = !pb.at_page_top() || (f.v_rel == Anchor::Paragraph && !pb.float_table_boxes.is_empty());
        if attempt == 0 && moved_on {
            if f.v_rel == Anchor::Paragraph {
                if r.bottom() > pb.bottom + 0.01 {
                    let col_left = pb.col_x();
                    let col_right = col_left + pb.col_w();
                    let side_room = (area.x.min(col_right) - col_left).max(col_right - area.right().max(col_left));
                    // One placed above where its paragraph starts never splits: Word moves it whole
                    // (all 50 such tables in 5,000 published documents, by the breaks Word saved).
                    // Nor does one whose first row can't start here: the table then stands at its
                    // offset on the next page, floating.
                    let raised = f.y < 0.0 && f.v_align.is_none();
                    let starts = || {
                        t.rows
                            .first()
                            .zip(tl.rows.first())
                            .is_some_and(|(row, laid)| row_can_start(ctx.doc, row, laid, pb.bottom - r.y, pb.bottom - body_top, false))
                    };
                    if side_room < RUNS_ON_BESIDE && !raised && starts() {
                        return Some((r.x, r.y));
                    }
                    // No column of a section that starts too far down this page has the room.
                    if f.y.min(0.0) + h > pb.bottom - pb.top + 0.01 {
                        pb.new_page(block, body_top);
                    } else {
                        pb.advance(block, body_top);
                    }
                    continue;
                }
            } else if pb.y + h > pb.bottom + 0.01 && covers_text(pb, |item| placed_intersects(item, &r)) {
                pb.advance(block, body_top);
                continue;
            }
        }
        // The text before a table placed on the page or margin keeps clear of it. One raised above
        // its paragraph, however little, pushes the paragraphs it meets below it too, as in Word, but
        // not a table: pushing one down can take the anchor, and the raised table with it, to
        // another page.
        let rewrap = covers_text(pb, |item| match f.v_rel {
            Anchor::Page | Anchor::Margin => placed_intersects(item, &area) || empty_line_in(item, &area),
            _ => raised && matches!(item, Placed::Lines { path, .. } if path.0.len() == 1) && placed_intersects(item, &area),
        });
        if let Some(pg) = pb.page() {
            let (mut y, from) = (r.y, pg.items.len());
            for row in &tl.rows {
                for it in &row.items {
                    let mut it = it.clone();
                    it.translate(r.x, y);
                    pg.items.push(it);
                }
                y += row.height;
            }
            pg.float_tables.push(Path::top(block));
            place_outside_cells(ctx.doc, pb, ctx.mirror, from);
        }
        remember_floating_table(ctx, pb, block, (area, false, None, WrapText::BothSides, AreaKind::Table), rewrap);
        pb.float_table_boxes.push(r);
        return None;
    }
    None
}

/// Put the objects that leave their table cell ([`leaves_cell`]) in the items placed from `from` on
/// where their offsets count from the page and the text's column, not from the cell: a line across
/// the page drawn from its last column's cell, the logos of a letterhead laid out in a table. The
/// text of their boxes goes with them.
fn place_outside_cells(doc: &wordcraft_doc::Document, pb: &mut PageBuilder, mirror: bool, from: usize) {
    if doc.settings.effective_compat_mode() >= wordcraft_doc::COMPAT_MODE_CURRENT {
        return;
    }
    let (frame, col) = (page_frame(pb, mirror), (pb.col_x(), pb.col_w()));
    let Some(items) = pb.pages.last_mut().and_then(|pg| pg.items.get_mut(from..)) else { return };
    // What moves: each object, and the stories its boxes show.
    let mut objects: Vec<(Path, usize, f32, f32)> = Vec::new();
    let mut texts: Vec<(u32, f32, f32)> = Vec::new();
    for it in items.iter() {
        let Placed::Object { rect, story: StoryRef::Body, path, off, text_box, group_boxes, .. } = it else { continue };
        let Some((_, _, float)) = doc.para(StoryRef::Body, path).and_then(|p| p.object_at(*off)).and_then(|o| o.frame()) else { continue };
        if !leaves_cell(doc, float) {
            continue;
        }
        let at = float_rect(Some(frame), col, rect.y, rect.w, rect.h, float);
        let dx = if float.h_rel == Anchor::Character { 0.0 } else { at.x - rect.x };
        let dy = if measured_down_the_page(float) { at.y - rect.y } else { 0.0 };
        objects.push((path.clone(), *off, dx, dy));
        texts.extend(text_box.iter().copied().chain(group_boxes.iter().map(|(_, id)| *id)).map(|id| (id, dx, dy)));
    }
    if objects.is_empty() {
        return;
    }
    for it in items {
        let by = match drawn_for(it) {
            Some((StoryRef::Body, path, off)) => objects.iter().find(|(p, o, ..)| *o == off && p == path).map(|(_, _, dx, dy)| (*dx, *dy)),
            _ => None,
        };
        let by = by.or_else(|| match it {
            Placed::Lines { story: StoryRef::Part(part), .. }
            | Placed::Object { story: StoryRef::Part(part), .. }
            | Placed::Image { story: StoryRef::Part(part), .. }
            | Placed::Cell { story: StoryRef::Part(part), .. } => texts.iter().find(|(id, ..)| id == part).map(|(_, dx, dy)| (*dx, *dy)),
            _ => None,
        });
        if let Some((dx, dy)) = by {
            it.translate(dx, dy);
        }
    }
}

/// The object `it` draws or is the area of: its story, paragraph and offset.
pub(crate) fn drawn_for(it: &Placed) -> Option<(StoryRef, &Path, usize)> {
    match it {
        Placed::Object { story, path, off, .. } | Placed::Image { story, path, off, .. } | Placed::Graphic { story, path, off, .. } => {
            Some((*story, path, *off))
        }
        Placed::Shape { object: Some(o), .. } => Some((o.story, &o.path, o.off)),
        Placed::Clip { items, .. } => items.iter().find_map(drawn_for),
        _ => None,
    }
}

/// How far two floating tables side by side can reach into each other, points.
const SHARED_EDGE: f32 = 1.5;

/// `r`, the place of a table anchored to the text that may overlap others, moved below the
/// floating tables before it on the page that it would cover: tables one after another in the
/// text, with only empty or hidden paragraphs between them, follow each other as in Word.
/// Touching or standing side by side is not covering, nor is it when their edges share the room of
/// a border ([`SHARED_EDGE`]), as when one was dragged up to the other.
pub(crate) fn below_tables_before(mut r: Rect, dist_top: f32, boxes: &[Rect]) -> Rect {
    for _ in 0..64 {
        let covered = boxes.iter().filter(|b| b.inset(SHARED_EDGE, 0.5, SHARED_EDGE, 0.5).intersects(&r));
        let Some(below) = covered.map(|b| b.bottom()).reduce(f32::max) else { break };
        r.y = below + dist_top;
    }
    r
}

/// Whether `meets` something of the text on the page: not its borders, which its items start with.
fn covers_text(pb: &mut PageBuilder, meets: impl Fn(&Placed) -> bool) -> bool {
    let borders = pb.page_items_start;
    pb.page().is_some_and(|page| page.items.iter().skip(borders).any(meets))
}

/// Whether `item` is an empty body paragraph whose line starts inside `rect`: Word moves its
/// mark clear of a floating table as it does text.
fn empty_line_in(item: &Placed, rect: &Rect) -> bool {
    let Placed::Lines { path, para, l0, l1, x, y, .. } = item else { return false };
    path.0.len() == 1
        && para.clusters.is_empty()
        && para.lines.get(*l0..*l1).is_some_and(|lines| lines.iter().any(|l| Rect::new(x + l.left, y + l.top, 1.0, l.height).intersects(rect)))
}

pub(crate) fn placed_intersects(item: &Placed, rect: &Rect) -> bool {
    match item {
        Placed::Lines { para, l0, l1, x, y, .. } => para.lines.get(*l0..*l1).is_some_and(|lines| {
            lines.iter().enumerate().any(|(offset, line)| {
                if para.label.is_some() && *l0 + offset == 0 {
                    return Rect::new(x + line.left, y + line.top, line.right - line.left, line.height).intersects(rect);
                }
                para.clusters.get(line.c0..line.c1).is_some_and(|clusters| {
                    clusters.iter().enumerate().any(|(index, cluster)| {
                        if !matches!(
                            cluster.kind(),
                            crate::para::ClKind::Text | crate::para::ClKind::Space | crate::para::ClKind::Tab | crate::para::ClKind::Object(_)
                        ) {
                            return false;
                        }
                        let ci = line.c0 + index;
                        let Some(left) = line.cl_left(ci) else { return false };
                        let Some(right) = line.cl_right(ci) else { return false };
                        Rect::new(x + left, y + line.top, right - left, line.height).intersects(rect)
                    })
                })
            })
        }),
        Placed::Fill { rect: bounds, .. }
        | Placed::Image { rect: bounds, .. }
        | Placed::Shape { rect: bounds, .. }
        | Placed::Graphic { rect: bounds, .. }
        | Placed::Cell { rect: bounds, .. }
        | Placed::Object { rect: bounds, .. }
        | Placed::Clip { rect: bounds, .. } => bounds.intersects(rect),
        Placed::Rule { x0, y0, x1, y1, .. } => Rect::new(x0.min(*x1), y0.min(*y1), (x1 - x0).abs(), (y1 - y0).abs()).intersects(rect),
    }
}

/// The area a floating table's `x` is measured in: its start and width on the page, as laid out
/// before an even page is mirrored (see [`float_rect`]).
fn float_table_h_area(pb: &PageBuilder, f: &TableFloat, mirror: bool) -> (f32, f32) {
    let s = pb.sect;
    let (left, _, shift) = page_frame(pb, mirror).sides();
    match f.h_rel {
        Anchor::Page => (-shift, s.page_w),
        Anchor::Margin => (left - shift, s.text_width()),
        _ => (pb.col_x(), pb.col_w()),
    }
}

/// A floating table's left edge on the page (`place`: how it stands from an offset).
fn float_table_x(pb: &PageBuilder, w: f32, f: &TableFloat, place: FloatPlace, mirror: bool) -> f32 {
    let align = PageFrame::h_align(Some(&page_frame(pb, mirror)), f.h_align);
    align_in(float_table_h_area(pb, f, mirror), f.x, w, align) - place.out(align)
}

/// Limit extra fit checks for complex contours, independently of the rectangular fallback.
const MAX_CONTOUR_PROBES: usize = 16;

struct FragmentStart {
    x: f32,
    top: f32,
    bottom: f32,
}

/// Place a fragment beside body drawings, returning its x and a lower boundary if a later
/// obstruction shortens it. All rows and repeated headers in the fragment share this x.
fn inline_fragment(
    ctx: &mut Ctx,
    pb: &mut PageBuilder,
    table: (&table::TableLayout, usize),
    remaining: f32,
    first: (f32, f32),
    table_start: bool,
) -> Option<(f32, f32)> {
    let start = fit_inline_fragment(ctx, pb, table, remaining, first, (pb.y, None), table_start)?;
    pb.y = start.top;
    Some((start.x, start.bottom))
}

/// Find space from a proposed start. Continuing in the same region requires the existing x.
fn fit_inline_fragment(
    ctx: &mut Ctx,
    pb: &PageBuilder,
    (table, block): (&table::TableLayout, usize),
    remaining: f32,
    (first, leading): (f32, f32),
    (start_y, fixed_x): (f32, Option<f32>),
    table_start: bool,
) -> Option<FragmentStart> {
    let left = pb.col_x();
    let right = left + pb.col_w();
    let preferred = fixed_x.unwrap_or(left + table.x);
    // The ordinary position can have a legacy outdent or extend past the column. A new position
    // selected to fit beside the drawing must fit inside the column itself.
    let (paint_left, paint_right) = table.border_bounds;
    let (preferred_left, preferred_right) = (preferred + paint_left, preferred + paint_right);
    let bounds = (left.min(preferred_left), right.max(preferred_right));
    let bottom = pb.bottom;
    // Search using the full painted band after a drawing boundary. Keep the ordinary row
    // origin at the top of an unobstructed column, including the oversized-row fallback.
    let clearance_at = |y| if fixed_x.is_some() || y > start_y { leading } else { 0.0 };
    let height_at = |y: f32| {
        let clearance = clearance_at(y);
        (remaining + clearance).min((bottom - y).max(first + clearance)).max(0.01)
    };
    let mut y = start_y;
    let reaches_column = |r: &Rect| r.right() > bounds.0 && r.x < bounds.1;
    let hits = |r: &Rect, y: f32, height: f32| reaches_column(r) && r.bottom() > y && r.y < y + height;
    let drawing = |kind: AreaKind| matches!(kind, AreaKind::Object | AreaKind::Tight);
    // A drawing anchored after the table, known early because it reaches above its anchor, only
    // moves the table where it already covers the top of the table's first start. After a page,
    // column or drawing break the table's rows stay put: moving them would push the anchor down,
    // and the drawing with it.
    let early = pb.early.get(&pb.pages.len().saturating_sub(1)).map_or(&[][..], Vec::as_slice);
    let applies =
        |i: usize, r: &Rect, y: f32| i >= pb.seeded || (table_start && r.y <= y + 0.01) || early.get(i).is_none_or(|(anchor, ..)| *anchor <= block);
    if fixed_x.is_none() && !pb.excl.iter().enumerate().any(|(i, (r, _, _, _, kind))| drawing(*kind) && applies(i, r, y) && hits(r, y, height_at(y)))
    {
        return None;
    }

    let page_wraps = body_wraps(ctx, pb);
    let fixed_count = page_wraps.len() - pb.excl.len();
    let mut all: Vec<WrapArea> = Vec::new();
    let mut contour_edges = None;
    let (mut prefix_probes, mut resume_probes) = (MAX_CONTOUR_PROBES, MAX_CONTOUR_PROBES);
    for _ in 0..64 {
        if fixed_x.is_some() && y >= bottom {
            return None;
        }
        // `y` only moves down, so areas only join the ones that apply.
        let known = all.len();
        all.clear();
        all.extend(
            page_wraps.iter().enumerate().filter(|(i, (r, ..))| i.checked_sub(fixed_count).is_none_or(|k| applies(k, r, y))).map(|(_, a)| a.clone()),
        );
        if all.len() != known {
            contour_edges = None;
        }
        // Head and foot areas precede the builder's body exclusions. Keep the established downward
        // fallback if a fixed exclusion obstructs the ordinary start, but subtract fixed areas from
        // the side spans too: their near edge can block a position without blocking the entire span.
        let (other, body) = all.split_at(fixed_count);
        let fixed = other.iter().chain(body.iter().filter(|(_, _, _, _, kind)| !drawing(*kind)));
        let height = height_at(y);
        let row_top = y + clearance_at(y);
        let fixed_blocks = |height: f32| {
            fixed.clone().any(|(r, top_bottom, ..)| hits(r, y, height) && (*top_bottom || (r.right() > preferred_left && r.x < preferred_right)))
        };
        // Fixed head and foot areas cut rectangular holes in a side span. Preserve the
        // drawing's own contour and wrap side for the areas from the body.
        let mut exclusions = rel_exclusions(other, 0.0, y, 0.0);
        for area in &mut exclusions {
            area.contour = None;
            area.side = WrapText::BothSides;
        }
        exclusions.extend(rel_exclusions(body, 0.0, y, 0.0));
        let fit = |height: f32| {
            if fixed_x.is_none() && fixed_blocks(height) {
                return None;
            }
            let spans = block_spans(&exclusions, height, bounds).ok()?;
            if spans.iter().any(|&(a, b)| a <= preferred_left && preferred_right <= b) {
                return Some(preferred);
            }
            if fixed_x.is_some() {
                return None;
            }
            spans
                .into_iter()
                .filter_map(|(a, b)| {
                    let lo = a.max(left) - paint_left;
                    let hi = b.min(right) - paint_right;
                    (lo <= hi).then(|| preferred.clamp(lo, hi))
                })
                .min_by(|a, b| (a - preferred).abs().total_cmp(&(b - preferred).abs()))
        };
        if let Some(x) = fit(height) {
            return Some(FragmentStart { x, top: row_top, bottom: f32::INFINITY });
        }

        // If a lower obstruction rules out the whole band, keep the largest usable prefix
        // above it. The row placer treats that boundary like the end of a column.
        let min_height = (first + clearance_at(y)).min(height);
        if fixed_x.is_none() && fixed_blocks(min_height) {
            return None;
        }
        let mut boundaries: Vec<f32> =
            all.iter().filter(|(r, ..)| reaches_column(r) && r.y > y && r.y - y >= min_height && r.y - y < height).map(|(r, ..)| r.y).collect();
        boundaries.sort_by(|a, b| b.total_cmp(a));
        boundaries.dedup();
        let rectangular_prefix = boundaries.into_iter().find_map(|boundary| fit(boundary - y).map(|x| (x, boundary)));
        // Unlike a rectangle, an outline can start blocking usable width partway down.
        // Test its geometric edge with the same span and side rules. Leave the row-fit
        // tolerance between the cut and the inclusive contour edge.
        let (cuts, resumes) = contour_edges.get_or_insert_with(|| contour_fragment_edges(body, bounds));
        let contour_prefix = cuts
            .iter()
            .rev()
            .copied()
            .filter(|&cut| cut - y >= min_height && cut - y < height && rectangular_prefix.is_none_or(|(_, end)| cut > end))
            .take(prefix_probes)
            .find_map(|cut| {
                prefix_probes -= 1;
                fit(cut - y).map(|x| (x, cut))
            });
        if let Some((x, boundary)) = contour_prefix.or(rectangular_prefix) {
            return Some(FragmentStart { x, top: row_top, bottom: boundary });
        }

        // Try the first edge that can return space. An outline can narrow within its
        // bounding box, so a same-column continuation can fit there at its existing x.
        let areas = if fixed_x.is_some() { all.as_slice() } else { body };
        let rectangular_resume = areas
            .iter()
            .filter(|(r, _, _, _, kind)| (fixed_x.is_some() || drawing(*kind)) && hits(r, y, height))
            .map(|(r, ..)| r.bottom())
            .reduce(f32::min);
        let contour_resume = resumes.get(resumes.partition_point(|&edge| edge <= y)).copied();
        if let Some(edge) = contour_resume.filter(|&edge| resume_probes > 0 && rectangular_resume.is_some_and(|end| edge < end)) {
            resume_probes -= 1;
            y = edge;
        } else {
            y = rectangular_resume?;
        }
    }
    None
}

/// Candidate ends and starts inside body contours. Header/footer contours are treated
/// as rectangles by the span calculation, so only body exclusions supply interior edges.
fn contour_fragment_edges(body: &[WrapArea], (left, right): (f32, f32)) -> (Vec<f32>, Vec<f32>) {
    let (mut cuts, mut resumes): (Vec<_>, Vec<_>) = body
        .iter()
        .filter(|(r, ..)| r.right() > left && r.x < right)
        .filter_map(|(r, _, contour, _, _)| contour.as_deref().map(|c| (r, c)))
        .flat_map(|(r, c)| c.band_edges(r.y).map(move |(cut, resume)| ((cut - 0.01).max(r.y), (resume + 0.01).min(r.bottom()))))
        .unzip();
    cuts.sort_by(f32::total_cmp);
    cuts.dedup();
    resumes.sort_by(f32::total_cmp);
    resumes.dedup();
    (cuts, resumes)
}

/// Move `pb.y` below the floating objects in the way of something spanning `x0..x1`, `height`
/// tall, that starts there (a table in the text flow doesn't wrap around them). Only the part
/// of `height` that fits on the page counts: a taller first row splits at the bottom of the
/// body, so a floating table in the footer below it isn't in its way.
fn below_floats(ctx: &mut Ctx, pb: &mut PageBuilder, x0: f32, x1: f32, height: f32) {
    let height = height.min(pb.bottom - pb.y);
    pb.y = below(&body_wraps(ctx, pb), pb.y, x0, x1, height);
}

/// Move `pb.y` below the floating objects of the page's header in the way of a table there.
fn below_header_objects(ctx: &mut Ctx, pb: &mut PageBuilder, x0: f32, x1: f32) {
    pb.y = below(&header_areas(ctx, pb).1, pb.y, x0, x1, 0.0);
}

/// `y`, moved below the wrap areas in `excl` in the way of something spanning `x0..x1`, `height`
/// tall (a table's first row), that starts there. A floating table is in the way when that row
/// would run into it, even one a twip below `y` (`w:tblpY="1"`, #3282); other floats only when
/// they start at `y`: a footer's empty page-number frame a twip lower (`w:framePr w:y="1"`)
/// doesn't push the footer's table down.
pub(crate) fn below(excl: &[WrapArea], mut y: f32, x0: f32, x1: f32, height: f32) -> f32 {
    for _ in 0..64 {
        let in_the_way = excl.iter().filter(|(r, _, _, _, kind)| {
            let starts = if *kind == AreaKind::Table { r.y < y + height.max(0.01) } else { r.y <= y + 0.01 };
            starts && r.bottom() > y && r.x < x1 && r.right() > x0
        });
        let Some(bottom) = in_the_way.map(|(r, ..)| r.bottom()).reduce(f32::max) else { break };
        y = bottom;
    }
    y
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Document, Paragraph, work};
    use wordcraft_doc::Table;
    use wordcraft_doc::props::{Border, BorderStyle, Borders, VAlign, VMerge};

    fn full_table_start_need(ctx: &mut Ctx, t: &wordcraft_doc::Table, block: usize, width: f32) -> f32 {
        let headers = t.rows.iter().take_while(|r| r.props.header).count();
        let legacy_headers_only = headers > 0 && ctx.doc.settings.effective_compat_mode() < wordcraft_doc::COMPAT_MODE_CURRENT;
        let (counters, eq_count) = (ctx.counters.clone(), ctx.eq_count);
        let tl = table::layout_table(ctx, StoryRef::Body, t, &[block as u32], width, 1, false);
        (ctx.counters, ctx.eq_count) = (counters, eq_count);
        start_need_from_layout(ctx.doc, t, &tl, headers, legacy_headers_only, 648.0).whole
    }

    fn make_long_table(rows: usize, headers: usize, fixed: bool) -> Table {
        let mut t = Table::new(rows, 1, 468.0);
        t.props.fixed = fixed;
        let b = Some(Border { style: BorderStyle::Single, width: 1.0, color: None, space: 0.0 });
        t.props.borders = Some(Borders { top: b, bottom: b, left: b, right: b, between: b, inside_v: b });
        for (ri, row) in t.rows.iter_mut().enumerate() {
            row.props.header = ri < headers;
            let text = if ri < headers { format!("Header {ri}") } else { format!("Row {ri} {}", "word ".repeat(30)) };
            row.cells[0].blocks = vec![wordcraft_doc::para_block(Paragraph::with_text(&text, Default::default()))];
        }
        t
    }

    /// `table_start_need` lays out only the rows it inspects instead of assembling every row of
    /// a long table (#8304).
    #[test]
    fn table_start_need_lays_out_only_needed_rows() {
        crate::test_fonts();
        for fixed in [true, false] {
            let mut doc = Document::new();
            let t = make_long_table(200, 1, fixed);
            doc.body = vec![wordcraft_doc::para_block(Paragraph::with_text("Heading", Default::default())), Arc::new(wordcraft_doc::Block::Table(t))];
            let Some(wordcraft_doc::Block::Table(t)) = doc.body.get(1).map(|b| &**b) else { panic!("no table") };

            let (mut need, mut need_steps, mut cached_paras) = (0.0, 0, 0);
            crate::pass::with_flow_page(&doc, |ctx, _| {
                need_steps = work::count(|| need = table_start_need(ctx, t, 1, 468.0, 648.0).whole);
                cached_paras = ctx.cache.paras.len();
            });
            assert_eq!(cached_paras, 2, "fixed={fixed}: expected only header + first body row laid out, cached {cached_paras} paras");

            let (mut full, mut full_steps) = (0.0, 0);
            crate::pass::with_flow_page(&doc, |ctx, _| {
                full_steps = work::count(|| full = full_table_start_need(ctx, t, 1, 468.0));
            });
            assert!((need - full).abs() < 0.01, "fixed={fixed}: need={need}, full={full}");
            assert!(need_steps * 5 < full_steps, "fixed={fixed}: prefix look-ahead took {need_steps} steps vs full {full_steps}");
        }
    }

    /// Prefix table layout matches full-table layout across header counts, compatibility modes,
    /// bottom borders, and vertical merges spanning past the first body row.
    #[test]
    fn table_start_need_matches_full_layout_on_edge_cases() {
        crate::test_fonts();
        let cases: Vec<(u32, Table)> = vec![
            (wordcraft_doc::COMPAT_MODE_CURRENT, make_long_table(0, 0, true)),
            (wordcraft_doc::COMPAT_MODE_CURRENT, make_long_table(2, 2, true)),
            (wordcraft_doc::COMPAT_MODE_CURRENT, make_long_table(6, 0, false)),
            (wordcraft_doc::COMPAT_MODE_CURRENT, make_long_table(6, 2, false)),
            (wordcraft_doc::LEGACY_COMPAT_MODE, make_long_table(6, 2, true)),
            (wordcraft_doc::LEGACY_COMPAT_MODE, make_long_table(6, 0, true)),
            {
                // Tall vertical merge starting in a header row and ending past the prefix: must
                // not inflate the prefix's last row.
                let mut t = make_long_table(5, 1, true);
                t.rows[0].cells[0].props.vmerge = VMerge::Restart;
                t.rows[0].cells[0].blocks = vec![wordcraft_doc::para_block(Paragraph::with_text(&"line\n".repeat(12), Default::default()))];
                t.rows[1].cells[0].props.vmerge = VMerge::Continue;
                t.rows[2].cells[0].props.vmerge = VMerge::Continue;
                (wordcraft_doc::COMPAT_MODE_CURRENT, t)
            },
            {
                // First body row starts a bottom-aligned vertical merge across later rows.
                let mut t = make_long_table(5, 1, true);
                t.rows[1].cells[0].props.vmerge = VMerge::Restart;
                t.rows[1].cells[0].props.valign = Some(VAlign::Bottom);
                t.rows[1].cells[0].blocks = vec![wordcraft_doc::para_block(Paragraph::with_text(&"word ".repeat(50), Default::default()))];
                t.rows[2].cells[0].props.vmerge = VMerge::Continue;
                t.rows[3].cells[0].props.vmerge = VMerge::Continue;
                (wordcraft_doc::COMPAT_MODE_CURRENT, t)
            },
        ];

        for (i, (compat, t)) in cases.into_iter().enumerate() {
            let mut doc = Document::new();
            doc.settings.compat_mode = Some(compat);
            doc.body = vec![wordcraft_doc::para_block(Paragraph::with_text("Heading", Default::default())), Arc::new(wordcraft_doc::Block::Table(t))];
            let Some(wordcraft_doc::Block::Table(t)) = doc.body.get(1).map(|b| &**b) else { panic!("no table") };

            let mut got = 0.0;
            crate::pass::with_flow_page(&doc, |ctx, _| got = table_start_need(ctx, t, 1, 468.0, 648.0).whole);
            let mut want = 0.0;
            crate::pass::with_flow_page(&doc, |ctx, _| want = full_table_start_need(ctx, t, 1, 468.0));
            assert!((got - want).abs() < 0.001, "case {i}: got={got}, want={want}");
        }
    }

    /// The room a first row that splits needs is the least it can start in, within the placement
    /// checks' slack: the row starts in the room the kept paragraph's check leaves it (the need
    /// less that check's 0.01 pt of slack), and not in a little less, so a paragraph kept with the
    /// table goes over only when the table couldn't have started under it (#8449).
    #[test]
    fn table_start_need_of_split_row_is_the_least_room_it_starts_in() {
        crate::test_fonts();
        for words in (300..=900).step_by(60) {
            let mut t = make_long_table(2, 0, true);
            t.rows[0].cells[0].blocks = vec![wordcraft_doc::para_block(Paragraph::with_text(&"word ".repeat(words), Default::default()))];
            let mut doc = Document::new();
            doc.body = vec![wordcraft_doc::para_block(Paragraph::with_text("Caption", Default::default())), Arc::new(wordcraft_doc::Block::Table(t))];
            let Some(wordcraft_doc::Block::Table(t)) = doc.body.get(1).map(|b| &**b) else { panic!("no table") };

            let (mut need, mut starts_at, mut starts_below) = (0.0, false, true);
            crate::pass::with_flow_page(&doc, |ctx, _| {
                need = table_start_need(ctx, t, 1, 468.0, 648.0).whole;
                let tl = table::layout_table(ctx, StoryRef::Body, t, &[1], 468.0, 1, false);
                let laid = tl.rows.first().expect("a first row");
                assert!(need < laid.height, "{words} words: the row should split, need {need} of {}", laid.height);
                starts_at = row_can_start(ctx.doc, &t.rows[0], laid, need - 0.01, f32::MAX, false);
                starts_below = row_can_start(ctx.doc, &t.rows[0], laid, need - 0.015, f32::MAX, false);
            });
            assert!(starts_at, "{words} words: the row can't start in the room a kept paragraph leaves it, {need}");
            assert!(!starts_below, "{words} words: the row starts in less room than its need, {need}");
        }
    }
}
