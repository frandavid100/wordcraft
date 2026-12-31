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
