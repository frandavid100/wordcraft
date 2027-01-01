//! Floating tables beside each other, at the foot of a page and over the text before them.
use std::sync::Arc;

use wordcraft_doc::para::{Anchor, FloatAlign};
use wordcraft_doc::props::{HeightRule, TableFloat};
use wordcraft_doc::{Block, Document, Paragraph, Path, StoryRef, Table, para_block};
use wordcraft_geom::Rect;

use crate::{DocLayout, Placed};

/// A table of `rows` rows `height` high, placed `y` below where its paragraph starts.
fn floating(rows: usize, height: f32, width: f32, y: f32) -> Table {
    let mut t = Table::new(rows, 1, width);
    for r in &mut t.rows {
        r.props.height = Some(height);
        r.props.height_rule = HeightRule::Exact;
    }
    t.props.float = Some(TableFloat { h_rel: Anchor::Margin, v_rel: Anchor::Paragraph, y, overlap: true, ..Default::default() });
    t
}

fn text(s: &str) -> Arc<Block> {
    para_block(Paragraph::with_text(s, Default::default()))
}

fn lay(blocks: Vec<Arc<Block>>) -> DocLayout {
    crate::test_fonts();
    let mut d = Document::new();
    d.body = blocks;
    super::lay(&d)
}

/// The page and box of each row of table `block`.
fn rows(l: &DocLayout, block: usize) -> Vec<(usize, Rect)> {
    let of = |it: &Placed| match it {
        Placed::Cell { story: StoryRef::Body, table, rect, .. } if *table == Path::top(block) => Some(*rect),
        _ => None,
    };
    l.pages.iter().enumerate().flat_map(|(i, p)| p.items.iter().filter_map(of).map(move |r| (i, r))).collect()
}

/// The page and top of paragraph `block`.
fn para(l: &DocLayout, block: usize) -> (usize, f32) {
    let of = |it: &Placed| match it {
        Placed::Lines { story: StoryRef::Body, path, y, .. } if *path == Path::top(block) => Some(*y),
        _ => None,
    };
    l.pages.iter().enumerate().find_map(|(i, p)| p.items.iter().find_map(of).map(|y| (i, y))).expect("the paragraph is laid out")
}

/// Lines enough to leave room for only part of a tall table.
fn most_of_a_page() -> Vec<Arc<Block>> {
    (0..18).map(|i| text(&format!("Line {i}"))).collect()
}

#[test]
fn only_a_table_placed_at_or_below_its_paragraph_splits() {
    let pages = |y: f32| {
        let mut blocks = most_of_a_page();
        blocks.extend([Arc::new(Block::Table(floating(12, 30.0, 468.0, y))), text("After")]);
        rows(&lay(blocks), 18).iter().map(|(p, _)| *p).collect::<Vec<_>>()
    };
    let below = pages(4.0);
    assert!(below.contains(&0) && below.contains(&1), "split across the pages: {below:?}");
    assert_eq!(pages(-4.0), vec![1; 12], "moved whole");
}

#[test]
fn a_table_whose_first_row_does_not_fit_floats_on_the_next_page() {
    let mut blocks = most_of_a_page();
    blocks.extend([Arc::new(Block::Table(floating(2, 300.0, 468.0, 20.0))), text("After")]);
    let l = lay(blocks);
    let table = rows(&l, 18);
    assert!(table.len() == 2 && table.iter().all(|(p, _)| *p == 1), "{table:?}");
    let top = l.pages[1].body.y;
    assert!(table[0].1.y > top + 10.0, "keeps its offset below {top}: {table:?}");
}

#[test]
fn tables_one_after_another_do_not_cover_each_other() {
    let l = lay(vec![
        text("Before"),
        Arc::new(Block::Table(floating(3, 30.0, 468.0, 4.0))),
        Arc::new(Block::Table(floating(3, 30.0, 468.0, -4.0))),
        text("After"),
    ]);
    let (first, second) = (rows(&l, 1), rows(&l, 2));
    let bottom = first.iter().map(|(_, r)| r.bottom()).fold(0.0, f32::max);
    assert!(second.iter().all(|(_, r)| r.y >= bottom - 0.01), "{first:?}, {second:?}");

    // Side by side they may stay.
    let mut right = floating(3, 30.0, 200.0, 4.0);
    right.props.float.as_mut().expect("it floats").x = 205.0;
    let l = lay(vec![Arc::new(Block::Table(floating(3, 30.0, 200.0, 4.0))), Arc::new(Block::Table(right)), text("After")]);
    assert!((rows(&l, 0)[0].1.y - rows(&l, 1)[0].1.y).abs() < 0.01);

    // Also when one reaches into the other by less than a border, as two dragged together do.
    let mut right = floating(3, 30.0, 200.0, 4.0);
    right.props.float.as_mut().expect("it floats").x = 199.0;
    let l = lay(vec![Arc::new(Block::Table(floating(3, 30.0, 200.0, 4.0))), Arc::new(Block::Table(right)), text("After")]);
    assert!((rows(&l, 0)[0].1.y - rows(&l, 1)[0].1.y).abs() < 0.01, "{:?} {:?}", rows(&l, 0), rows(&l, 1));
}

#[test]
fn a_table_moved_below_another_does_not_run_off_the_page() {
    let l = lay(vec![Arc::new(Block::Table(floating(5, 80.0, 468.0, 0.0))), Arc::new(Block::Table(floating(5, 80.0, 468.0, -2.0))), text("After")]);
    let all: Vec<_> = rows(&l, 0).into_iter().chain(rows(&l, 1)).collect();
    assert_eq!(all.len(), 10);
    assert!(all.iter().all(|(p, r)| r.bottom() <= l.pages[*p].h), "{all:?}");
}

#[test]
fn text_makes_room_for_a_table_raised_over_it() {
    let build = |y: f32| vec![text("First"), text("Second"), text("Third"), Arc::new(Block::Table(floating(2, 30.0, 468.0, y))), text("After")];
    let third = para(&lay(build(4.0)), 2).1;
    let l = lay(build(-20.0));
    let table = rows(&l, 3);
    let bottom = table.last().expect("the table is there").1.bottom();
    assert!(para(&l, 2).1 >= bottom - 1.0, "the text it was raised over goes below it: {table:?}");
    // It stays where it was raised to: moving with its paragraph would leave a gap above it.
    assert!(table[0].1.y < third + 20.0, "{table:?}, the text was at {third}");
    // Raised by less than a line, past the paragraph's spacing, it isn't drawn over the text either.
    let l = lay(build(-10.0));
    let bottom = rows(&l, 3).last().expect("the table is there").1.bottom();
    assert!(para(&l, 2).1 >= bottom - 1.0, "{:?}, table to {bottom}", para(&l, 2));
}

#[test]
fn a_table_is_never_placed_above_the_paper() {
    let mut t = floating(8, 30.0, 468.0, 0.0);
    t.props.float.as_mut().expect("it floats").v_align = Some(FloatAlign::End);
    let l = lay(vec![Arc::new(Block::Table(t)), text("After")]);
    let table = rows(&l, 0);
    assert!(table.iter().all(|(p, r)| *p == 0 && r.y >= 0.0), "{table:?}");
}

/// A table nearly as tall as a page, over the columns of a section that starts partway down one,
/// goes whole to the next page, where the page says.
#[test]
fn a_tall_table_in_a_section_that_starts_low_goes_whole_to_the_next_page() {
    use wordcraft_doc::section::{SectionProps, SectionStart};
    let mut blocks = most_of_a_page();
    let mut table = floating(12, 54.3, 200.0, -8.0);
    table.props.float.as_mut().unwrap().h_rel = Anchor::Page;
    table.props.float.as_mut().unwrap().x = 340.0;
    blocks.extend([Arc::new(Block::Table(table)), text("Beside the table")]);
    let mut d = Document::new();
    d.body = blocks;
    d.para_mut(StoryRef::Body, &Path::top(17)).unwrap().section = Some(Box::new(SectionProps::default()));
    d.last_section.start = SectionStart::Continuous;
    d.last_section.columns.count = 2;
    crate::test_fonts();
    let l = super::lay(&d);
    let table = rows(&l, 18);
    assert!(table.len() == 12 && table.iter().all(|(p, r)| *p == 1 && (r.x - table[0].1.x).abs() < 0.01 && r.x > 330.0), "{table:?}");
    let (page, y) = para(&l, 19);
    assert!(page == 1 && y < table[1].1.y, "{page} {y} {table:?}");
}
