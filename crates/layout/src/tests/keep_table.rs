//! Keep with next between a table's rows and the paragraphs around the table, as in the page
//! breaks Word saved in real documents.

use super::*;
use wordcraft_doc::props::{HeightRule, LineSpacing};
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
    let mut t = Table::new(keeps.len(), 1, 300.0);
    for (i, (row, keep)) in t.rows.iter_mut().zip(keeps).enumerate() {
        (row.props.height, row.props.height_rule) = (Some(height), HeightRule::Exact);
        row.cells[0].blocks = vec![para_block(line(&format!("row {i}"), *keep))];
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
            .map(|r| l.caret(&Pos { story: StoryRef::Body, path: Path(vec![i as u32, r as u32, 0, 0]), off: 0 }).unwrap().page)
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
