//! Text frames several paragraphs share, and those anchored to the text.

use super::*;
use crate::DocLayout;
use wordcraft_doc::props::TextFrame;
use wordcraft_doc::{Document, Paragraph, Table, para_block};

fn frame(v_anchor: &str, x: f32, y: f32) -> TextFrame {
    TextFrame { w: Some(120.0), x, y, h_anchor: "page".into(), v_anchor: v_anchor.into(), wrap: "around".into(), ..Default::default() }
}

fn para(text: &str, frame: Option<TextFrame>) -> Paragraph {
    let mut p = Paragraph::with_text(text, Default::default());
    p.props.frame = frame;
    p
}

fn body(paras: Vec<Paragraph>) -> Document {
    crate::test_fonts();
    let mut d = Document::from_text("");
    d.body = paras.into_iter().map(para_block).collect::<Vec<_>>().into_iter().collect();
    d
}

/// Each of `blocks` starts below the end of the one before, at the same place across.
fn stacked(l: &DocLayout, blocks: std::ops::Range<usize>) -> bool {
    let at: Vec<_> = blocks.map(|i| l.caret(&Pos::body(i, 0)).unwrap()).collect();
    at.windows(2).all(|w| w[1].page == w[0].page && w[1].top >= w[0].top + w[0].height - 0.5 && (w[1].x - w[0].x).abs() < 0.5)
}

#[test]
fn paragraphs_that_share_a_frame_on_the_page_go_below_each_other() {
    let own = Some(frame("page", 340.0, 300.0));
    let l =
        lay(&body(vec![para("Before", None), para("Your ref", own.clone()), para("Our ref", own.clone()), para("Date", own), para("After", None)]));
    assert!(stacked(&l, 1..4));
    // The frame takes no room in the text.
    assert!(l.caret(&Pos::body(4, 0)).unwrap().top < l.caret(&Pos::body(1, 0)).unwrap().top);
    // Another frame has a place of its own.
    let l = lay(&body(vec![para("One", Some(frame("page", 340.0, 300.0))), para("Two", Some(frame("page", 340.0, 200.0)))]));
    assert!(l.caret(&Pos::body(1, 0)).unwrap().top < l.caret(&Pos::body(0, 0)).unwrap().top);
}

#[test]
fn a_frame_anchored_to_the_text_stands_beside_the_text_after_it() {
    let own = Some(frame("text", 400.0, 0.0));
    let l = lay(&body(vec![para("Before", None), para("Phone", own.clone()), para("Address", own), para("After", None)]));
    let at = |i: usize| l.caret(&Pos::body(i, 0)).unwrap();
    assert!(stacked(&l, 1..3));
    assert!((at(1).x - 400.0).abs() < 0.5, "{}", at(1).x);
    assert!(at(1).top > at(0).top);
    assert!((at(3).x - at(0).x).abs() < 0.5);
    assert!(at(3).top < at(2).top, "the text goes on beside the frame");
}

#[test]
fn frames_anchored_to_the_same_text_do_not_cover_each_other() {
    let tops = |first: &str, x: f32| {
        let paras = vec![para(first, Some(frame("text", 100.0, 18.0))), para("Team", Some(frame("text", x, 0.0))), para("After", None)];
        let l = lay(&body(paras));
        [0, 1].map(|i| l.caret(&Pos::body(i, 0)).unwrap().top)
    };
    let [first, second] = tops("Borough", 110.0);
    assert!(second > first, "{second} isn't below {first}");
    // Side by side each has its own place.
    let [first, second] = tops("Borough", 300.0);
    assert!(second < first);
    // An empty one is a background, with the others over it.
    let [first, second] = tops("", 110.0);
    assert!(second < first);
}

#[test]
fn a_frame_anchored_to_the_text_goes_whole_to_the_next_page() {
    let own = Some(frame("text", 400.0, 0.0));
    let mut paras: Vec<_> = (0..200).map(|i| para(&format!("Line {i}"), None)).collect();
    let last = lay(&body(paras.clone())).caret(&Pos::body(199, 0)).unwrap().page;
    let first = (0..200).find(|i| lay_page(&paras, *i) == last).unwrap();
    // One line fits on the page before; a frame of three doesn't.
    paras.truncate(first - 1);
    paras.extend(["One", "Two", "Three"].map(|t| para(t, own.clone())));
    let l = lay(&body(paras));
    for i in first - 1..first + 2 {
        assert_eq!(l.caret(&Pos::body(i, 0)).unwrap().page, last);
    }
}

fn lay_page(paras: &[Paragraph], i: usize) -> usize {
    thread_local!(static L: std::cell::RefCell<Option<DocLayout>> = const { std::cell::RefCell::new(None) });
    L.with(|l| l.borrow_mut().get_or_insert_with(|| lay(&body(paras.to_vec()))).caret(&Pos::body(i, 0)).unwrap().page)
}

/// The tops of the lines of `cell`, a table's only one.
fn cell_tops(paras: Vec<Paragraph>) -> Vec<f32> {
    let n = paras.len();
    let mut t = Table::new(1, 1, 300.0);
    t.rows[0].cells[0].blocks = paras.into_iter().map(para_block).collect();
    let mut d = body(vec![para("Before", None), para("After", None)]);
    d.body = vec![d.body[0].clone(), Arc::new(Block::Table(t)), d.body[1].clone()].into_iter().collect();
    let l = lay(&d);
    let top = |path: Vec<u32>| l.caret(&Pos { story: StoryRef::Body, path: Path(path), off: 0 }).unwrap().top;
    (0..n).map(|i| top(vec![1, 0, 0, i as u32])).chain([top(vec![2])]).collect()
}

#[test]
fn the_frame_of_a_whole_table_leaves_its_text_in_the_cells() {
    // Word 97 put a table in a frame to float it: every paragraph in its cells has it.
    let own = Some(TextFrame { h_anchor: "margin".into(), v_anchor: "text".into(), y: 20.0, wrap: "around".into(), ..Default::default() });
    let framed = cell_tops(vec![para("One", own.clone()), para("Two", own.clone()), para("Three", own)]);
    assert_eq!(framed, cell_tops(vec![para("One", None), para("Two", None), para("Three", None)]));
}

#[test]
fn paragraphs_that_share_a_frame_in_a_cell_go_below_each_other() {
    let own = Some(frame("text", 60.0, 0.0));
    let tops = cell_tops(vec![para("One", own.clone()), para("Two", own.clone()), para("Text", None)]);
    assert!(tops[1] > tops[0] + 5.0, "{tops:?}");
}

#[test]
fn a_page_break_in_a_frame_does_nothing() {
    let own = Some(frame("text", 400.0, 0.0));
    let l = lay(&body(vec![para("Before", None), para("\u{c}Framed", own), para("After", None)]));
    assert_eq!(l.caret(&Pos::body(2, 0)).unwrap().page, 0);
}

#[test]
fn text_goes_beside_a_frame_only_where_word_puts_it() {
    let own = |w, x| Some(TextFrame { w, ..frame("text", x, 0.0) });
    // Whether the text after `paras` starts beside them.
    let beside = |paras: Vec<Paragraph>| {
        let n = paras.len();
        let l = lay(&body(paras.into_iter().chain([para("After", None)]).collect()));
        let at = |i: usize| l.caret(&Pos::body(i, 0)).unwrap();
        at(n).top < at(n - 1).top + at(n - 1).height - 0.5
    };
    assert!(beside(vec![para("One", own(None, 72.0))]));
    // Several paragraphs in a frame that gives no width, or little room beside it.
    assert!(!beside(vec![para("One", own(None, 72.0)), para("Two", own(None, 72.0))]));
    assert!(beside(vec![para("One", own(Some(120.0), 72.0)), para("Two", own(Some(120.0), 72.0))]));
    assert!(!beside(vec![para("One", own(Some(420.0), 72.0))]));
}

#[test]
fn typing_in_a_frame_lays_out_all_of_it_again() {
    let own = Some(frame("page", 340.0, 300.0));
    let mut d = body(vec![para("Before", None), para("One", own.clone()), para("Two", own.clone()), para("Three", own), para("After", None)]);
    let mut cache = LayoutCache::new();
    layout(&d, &mut cache, &LayoutOptions::default());
    d.insert_text(&Pos::body(2, 3), " and more than a line of the frame", &Default::default()).unwrap();
    let again = layout(&d, &mut cache, &LayoutOptions::default());
    let (new, old) = (lay(&d), again);
    for i in 0..5 {
        assert_eq!(new.caret(&Pos::body(i, 0)).unwrap().top, old.caret(&Pos::body(i, 0)).unwrap().top, "{i}");
    }
}
