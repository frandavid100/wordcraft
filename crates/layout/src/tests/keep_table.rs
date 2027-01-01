//! Keep with next between a table's rows and the paragraphs around the table, as in the page
//! breaks Word saved in real documents.

use super::*;
use wordcraft_doc::para::Anchor;
use wordcraft_doc::props::{HeightRule, LineSpacing, TableFloat, VMerge};
use wordcraft_doc::{Document, Paragraph, Table, para_block};

/// A paragraph of one line 20 points high.
fn line(text: &str, keep: bool) -> Paragraph {
    let mut p = Paragraph::with_text(text, Default::default());
    p.props.line_spacing = Some(LineSpacing::Exactly(20.0));
    p.props.space_after = Some(0.0);
    p.props.keep_next = Some(keep);
    p
}

/// Rows `height` points high, each kept with the next one as `keeps` says.
fn rows(height: f32, keeps: &[bool]) -> Table {
    let mut t = Table::new(keeps.len(), 2, 300.0);
    for (i, (row, keep)) in t.rows.iter_mut().zip(keeps).enumerate() {
        (row.props.height, row.props.height_rule) = (Some(height), HeightRule::Exact);
        row.cells[0].blocks = vec![para_block(line(&format!("row {i}"), *keep))];
        row.cells[1].blocks = vec![para_block(line("beside", false))];
    }
    t
}

/// The page of each block's first text, below `above` lines.
fn pages(above: usize, blocks: Vec<Arc<Block>>) -> Vec<usize> {
    crate::test_fonts();
    let mut d = Document::from_text("");
    d.body = (0..above).map(|i| para_block(line(&format!("line {i}"), false))).chain(blocks).collect::<Vec<_>>().into_iter().collect();
    let l = lay(&d);
    let at = |i: usize| match &*d.body[i] {
        Block::Table(t) => (0..t.rows.len())
            .map(|r| l.caret(&Pos { story: StoryRef::Body, path: Path(vec![i as u32, r as u32, 1, 0]), off: 0 }).unwrap().page)
            .collect(),
        _ => vec![l.caret(&Pos::body(i, 0)).unwrap().page],
    };
    (above..d.body.len()).flat_map(at).collect()
}

fn table(t: Table) -> Arc<Block> {
    Arc::new(Block::Table(t))
}

/// Lines 20 points high that fit on the page.
const FULL: usize = 32;

#[test]
fn a_heading_goes_with_the_rows_kept_below_it() {
    // Room for the heading and one row more: the three rows move together, and it with them.
    let blocks = |keep| vec![para_block(line("Heading", true)), table(rows(20.0, &[keep, keep, false]))];
    assert_eq!(pages(FULL - 2, blocks(true)), [1, 1, 1, 1]);
    assert_eq!(pages(FULL - 2, blocks(false)), [0, 0, 1, 1]);
}

#[test]
fn a_heading_goes_with_rows_that_only_fit_a_page_without_it() {
    // The rows fill a page by themselves: they start below the heading, and break there.
    let blocks = vec![para_block(line("Heading", true)), table(rows(160.0, &[true, true, true, false]))];
    assert_eq!(pages(FULL / 2, blocks), [1, 1, 1, 1, 2]);
}

#[test]
fn the_last_row_keeps_with_the_paragraph_after_the_table() {
    let blocks = |keep| vec![table(rows(20.0, &[false, keep])), para_block(line("Below", false))];
    assert_eq!(pages(FULL - 2, blocks(true)), [0, 1, 1]);
    assert_eq!(pages(FULL - 2, blocks(false)), [0, 0, 1]);
}

#[test]
fn kept_rows_too_tall_for_a_page_start_on_one_of_their_own() {
    let blocks = |floating: bool| {
        let mut t = rows(160.0, &[true, true, true, true, true, false]);
        t.props.float = floating.then(|| TableFloat { h_rel: Anchor::Margin, v_rel: Anchor::Paragraph, ..Default::default() });
        vec![table(t), para_block(line("After", false))]
    };
    assert_eq!(pages(FULL / 2, blocks(false)), [1, 1, 1, 1, 2, 2, 2]);
    assert_eq!(pages(FULL / 2, blocks(true))[0], 0, "a floating table runs on from where it is");
}

#[test]
fn a_row_whose_first_cell_continues_a_merge_keeps_with_the_next_too() {
    let mut t = rows(20.0, &[true, true, false]);
    for (row, vmerge) in t.rows.iter_mut().zip([VMerge::Restart, VMerge::Continue]) {
        row.cells[0].props.vmerge = vmerge;
    }
    assert_eq!(pages(FULL - 2, vec![table(t)])[0], 1, "the three rows go together");
}

#[test]
fn a_kept_row_is_not_split_where_the_page_ends() {
    // The first row has six lines and room for four: it only breaks there when nothing keeps it.
    let split = |keep| {
        let mut t = rows(20.0, &[keep, false]);
        t.rows[0].props.height = None;
        t.rows[0].cells[0].blocks = (0..6).map(|i| para_block(line(&format!("text {i}"), keep))).collect();
        pages(FULL - 4, vec![table(t)])[0]
    };
    assert_eq!((split(false), split(true)), (0, 1));
}

#[test]
fn a_heading_goes_with_a_table_kept_with_what_follows_it() {
    // A table of one row with six lines, below its heading, and room for some of them.
    let at = |keep| {
        let mut t = rows(20.0, &[keep]);
        t.rows[0].props.height = None;
        t.rows[0].cells[0].blocks = (0..6).map(|i| para_block(line(&format!("text {i}"), keep))).collect();
        pages(FULL - 5, vec![para_block(line("Heading", true)), table(t), para_block(line("After", false))])
    };
    assert_eq!(at(false)[..2], [0, 0]);
    assert_eq!(at(true), [1, 1, 1], "the row isn't split, and its heading stays with it");
}

#[test]
fn a_row_keeps_as_the_table_that_starts_its_first_cell_says() {
    // The heading is in a table inside the first cell.
    let first_row = |keep| {
        let mut inner = rows(20.0, &[keep, false, false]);
        inner.rows.iter_mut().for_each(|r| r.props.height = None);
        let mut t = rows(20.0, &[false, false]);
        t.rows[0].props.height = None;
        t.rows[0].cells[0].blocks = vec![table(inner), para_block(line("below", false))];
        pages(FULL - 3, vec![table(t)])[0]
    };
    assert_eq!((first_row(false), first_row(true)), (0, 1));
}
