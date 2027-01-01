//! Laying out again only what an edit changed gives the pages of laying out everything.

use crate::{Block, CharProps, DocLayout, Document, LayoutCache, LayoutOptions, Paragraph, layout};
use std::sync::Arc;
use wordcraft_doc::Table;

/// Several pages: paragraphs of one to many lines, tables among them, and text that keeps with
/// what follows.
fn doc() -> Document {
    let words = "The quick brown fox jumps over the lazy dog and goes on its way. ";
    let mut d = Document::from_text("");
    d.body = (0..160)
        .map(|i| {
            if i % 23 == 7 {
                return Arc::new(Block::Table(Table::new(3, 2, 200.0)));
            }
            let mut p = Paragraph::with_text(&words.repeat(1 + i % 5), CharProps::default());
            p.props.keep_next = (i % 11 == 3).then_some(true);
            Arc::new(Block::Para(p))
        })
        .collect();
    d
}

/// `l` against the layout made with nothing kept, page by page, and where each paragraph is.
fn assert_whole(what: &str, d: &Document, l: &DocLayout, opts: &LayoutOptions) {
    let whole = layout(d, &mut LayoutCache::new(), opts);
    assert_eq!(l.pages.len(), whole.pages.len(), "{what}: pages");
    for (i, (a, b)) in l.pages.iter().zip(&whole.pages).enumerate() {
        assert!(format!("{a:?}") == format!("{b:?}"), "{what}: page {i} differs");
    }
    assert!(l.index == whole.index, "{what}: where the paragraphs are");
}

fn edit(d: &mut Document, at: usize, f: impl FnOnce(&mut Paragraph) -> usize) {
    if let Some(Block::Para(p)) = d.body.get_mut(at).map(Arc::make_mut) {
        f(p);
    }
}

#[test]
fn an_edit_lays_out_the_pages_it_changes_and_keeps_the_others() {
    let opts = LayoutOptions::default();
    let mut d = doc();
    let mut cache = LayoutCache::new();
    let mut last = layout(&d, &mut cache, &opts);
    assert!(last.pages.len() > 4, "{} pages", last.pages.len());

    // A letter that moves no line: only its own page is another.
    let props = CharProps::default();
    edit(&mut d, 80, |p| p.insert_text(4, "i", &props).unwrap());
    let next = layout(&d, &mut cache, &opts);
    assert_whole("a letter", &d, &next, &opts);
    let kept = next.pages.iter().zip(&last.pages).filter(|(a, b)| Arc::ptr_eq(a, b)).count();
    assert!(kept + 2 >= last.pages.len() && kept < last.pages.len(), "{kept} of {} pages kept", last.pages.len());

    // Edits that move what follows, here and there, one after another.
    let long = "More text that needs lines of its own. ".repeat(12);
    let (first, end) = (0, d.body.len() - 1);
    for at in [first, 60, 61, end, 30] {
        edit(&mut d, at, |p| p.insert_text(0, &long, &props).unwrap());
        last = layout(&d, &mut cache, &opts);
        assert_whole(&format!("lines at {at}"), &d, &last, &opts);
    }
    d.body.insert(50, Arc::new(Block::Para(Paragraph::with_text("New", CharProps::default()))));
    assert_whole("a new paragraph", &d, &layout(&d, &mut cache, &opts), &opts);
    d.body.drain(20..45);
    assert_whole("paragraphs taken out", &d, &layout(&d, &mut cache, &opts), &opts);

    // What reaches every page.
    d.settings.default_tab = 90.0;
    Arc::make_mut(&mut d.styles).default_chr.size = Some(17.0);
    assert_whole("another size of text", &d, &layout(&d, &mut cache, &opts), &opts);
}

#[test]
fn notes_numbered_again_on_each_page_follow_an_edit_that_moves_them() {
    use wordcraft_doc::section::{NoteProps, NoteRestart};
    let opts = LayoutOptions::default();
    let mut d = doc();
    d.settings.footnote_pr = NoteProps { num_restart: Some(NoteRestart::EachPage), ..Default::default() };
    for at in (1..d.body.len()).step_by(4).filter(|i| i % 23 != 7) {
        crate::tests::footnote(&mut d, &wordcraft_doc::Pos::body(at, 4), "What the note says.");
    }
    let (mut cache, props) = (LayoutCache::new(), CharProps::default());
    let last = layout(&d, &mut cache, &opts);
    edit(&mut d, 80, |p| p.insert_text(0, "i", &props).unwrap());
    let next = layout(&d, &mut cache, &opts);
    assert_whole("a letter", &d, &next, &opts);
    assert!(next.pages.iter().zip(&last.pages).any(|(a, b)| Arc::ptr_eq(a, b)), "no page is kept");
    let long = "More text that needs lines of its own. ".repeat(12);
    for at in [0, 61, 30, 120] {
        edit(&mut d, at, |p| p.insert_text(0, &long, &props).unwrap());
        assert_whole(&format!("lines at {at}"), &d, &layout(&d, &mut cache, &opts), &opts);
    }
}

/// A table of `rows` rows with cells of one to five lines.
fn long_table(rows: usize) -> Table {
    let words = "Some words for a cell. ";
    let mut t = Table::new(rows, 3, 300.0);
    for (r, row) in t.rows.iter_mut().enumerate() {
        row.props.header = r == 0;
        for (c, cell) in row.cells.iter_mut().enumerate() {
            let text = words.repeat(1 + (r * 7 + c * 3) % 5);
            cell.blocks = vec![wordcraft_doc::para_block(Paragraph::with_text(&text, CharProps::default()))];
        }
    }
    t
}

fn in_table(d: &mut Document, at: usize, f: &dyn Fn(&mut Table)) {
    match d.body.get_mut(at).map(Arc::make_mut) {
        Some(Block::Table(t)) => f(t),
        _ => panic!("no table at {at}"),
    }
}

fn typed(r: usize, c: usize, s: &str) -> impl Fn(&mut Table) {
    move |t| {
        if let Some(Block::Para(p)) = t.rows[r].cells[c].blocks.first_mut().map(Arc::make_mut) {
            p.insert_text(0, s, &CharProps::default()).unwrap();
        }
    }
}

const LONG: &str = "More text that needs lines of its own, in a narrow cell of the table. ";

/// Edits in a long table, which goes on from the row that started their page: text, borders the
/// next row shares, heights, lists, merges, and rows added and removed; and around it.
#[test]
fn an_edit_in_a_long_table_gives_the_pages_of_laying_it_out_whole() {
    use wordcraft_doc::numbering::ListKind;
    use wordcraft_doc::props::{Border, BorderStyle, Borders, NumRef, VMerge};

    let opts = LayoutOptions::default();
    let props = CharProps::default();
    let text = |s: &str| wordcraft_doc::para_block(Paragraph::with_text(s, CharProps::default()));
    let mut d = Document::from_text("");
    let num = Arc::make_mut(&mut d.numbering).add_list(ListKind::Numbered);
    d.body = vec![text("Before"), Arc::new(Block::Table(long_table(140))), text("After"), Arc::new(Block::Table(long_table(60))), text("End")];
    let mut cache = LayoutCache::new();
    layout(&d, &mut cache, &opts);

    let thick = Some(Borders {
        bottom: Some(Border::single(6.0)),
        top: Some(Border { style: BorderStyle::None, ..Border::single(0.0) }),
        ..Borders::default()
    });
    let tall = LONG.repeat(40);
    let list = move |t: &mut Table| {
        if let Some(Block::Para(p)) = t.rows[90].cells[0].blocks.first_mut().map(Arc::make_mut) {
            p.props.numbering = Some(NumRef { num, level: 0 });
            p.touch();
        }
    };
    let edits: Vec<(&str, Box<dyn Fn(&mut Table)>)> = vec![
        ("a letter", Box::new(typed(70, 1, "i"))),
        ("another", Box::new(typed(70, 1, "i"))),
        ("one further up", Box::new(typed(40, 1, "i"))),
        ("more lines", Box::new(typed(20, 2, LONG))),
        ("a row taller than a page", Box::new(typed(64, 0, &tall))),
        ("a letter in it", Box::new(typed(64, 0, "i"))),
        ("below it", Box::new(typed(65, 0, "i"))),
        ("in the header row", Box::new(typed(0, 0, LONG))),
        ("in the last row", Box::new(typed(139, 0, LONG))),
        ("a border", Box::new(move |t| t.rows[80].cells[0].props.borders = thick)),
        ("the row below its border", Box::new(typed(81, 0, "x"))),
        ("a height", Box::new(|t| t.rows[60].props.height = Some(90.0))),
        ("two rows", Box::new(|t| (typed(100, 0, LONG)(t), typed(50, 2, LONG)(t)).0)),
        ("a row out", Box::new(|t| drop(t.rows.remove(10)))),
        ("a row in", Box::new(|t| t.rows.insert(40, t.rows[5].clone()))),
        ("a column's width", Box::new(|t| t.grid[1] = 130.0)),
        ("its borders", Box::new(|t| t.props.borders = None)),
        ("a letter after all", Box::new(typed(100, 1, "i"))),
        ("a list", Box::new(list)),
        ("in the list", Box::new(typed(90, 0, "x"))),
        ("below the list", Box::new(typed(120, 0, "x"))),
        ("the list out", Box::new(|t| t.rows[90].cells[0].blocks = vec![wordcraft_doc::para_block(Paragraph::new())])),
        ("a merge", Box::new(|t| (t.rows[50].cells[1].props.vmerge, t.rows[51].cells[1].props.vmerge) = (VMerge::Restart, VMerge::Continue))),
        ("in the merge", Box::new(typed(50, 1, LONG))),
    ];
    for (i, (what, f)) in edits.iter().enumerate() {
        in_table(&mut d, 1, f);
        assert_whole(what, &d, &layout(&d, &mut cache, &opts), &opts);
        if i % 5 != 0 {
            continue;
        }
        edit(&mut d, 2, |p| p.insert_text(0, LONG, &props).unwrap());
        assert_whole(&format!("{what}, then a paragraph below"), &d, &layout(&d, &mut cache, &opts), &opts);
        in_table(&mut d, 3, &typed(30, 1, "i"));
        assert_whole(&format!("{what}, then the other table"), &d, &layout(&d, &mut cache, &opts), &opts);
    }
    edit(&mut d, 0, |p| p.insert_text(0, LONG, &props).unwrap());
    assert_whole("above the tables", &d, &layout(&d, &mut cache, &opts), &opts);
}

/// A letter in a long table leaves the other pages as they are, and the word being typed there
/// gets its squiggle when typing goes on elsewhere.
#[test]
fn a_letter_in_a_long_table_makes_only_its_page_again() {
    let mut d = Document::from_text("");
    d.body = vec![Arc::new(Block::Table(long_table(200))), wordcraft_doc::para_block(Paragraph::new())];
    let mut opts = LayoutOptions { proofing: true, ..LayoutOptions::default() };
    let mut cache = LayoutCache::new();
    let mut last = layout(&d, &mut cache, &opts);
    let rev = |d: &Document, r: usize| match d.body.first().map(|b| &**b) {
        Some(Block::Table(t)) => t.rows[r].cells[0].blocks[0].as_para().unwrap().rev,
        _ => 0,
    };
    for (r, word) in [(100, "qzx"), (100, "w"), (150, "qzx")] {
        in_table(&mut d, 0, &typed(r, 0, word));
        opts.typing_word = Some(crate::TypingWord { rev: rev(&d, r), start: 0, end: word.len() });
        let now = layout(&d, &mut cache, &opts);
        assert_whole(&format!("{word} in row {r}"), &d, &now, &opts);
        // The first cell has the fewest lines of its row, which is as tall with one more.
        let kept = now.pages.iter().zip(&last.pages).filter(|(a, b)| Arc::ptr_eq(a, b)).count();
        // Typing that moves on changes the pages it left too, and those between.
        let most = if r == 150 { last.pages.len() / 3 } else { 2 };
        assert!(kept + most >= last.pages.len() && kept < last.pages.len(), "{kept} of {} pages kept", last.pages.len());
        last = now;
    }
    opts.typing_word = None;
    assert_whole("nothing typed", &d, &layout(&d, &mut cache, &opts), &opts);
}
