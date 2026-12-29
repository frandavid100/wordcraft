//! Objects placed on the page in a header, or from the top of their table cell: the text wraps
//! around them wherever their anchor is.
use super::*;
use wordcraft_doc::PartKind;
use wordcraft_doc::para::{Anchor, Float, Wrap};

/// Three one-line paragraphs, a 150 x 34 pt object `float` anchored in the paragraph `anchor`.
fn paragraphs(float: Option<Float>, anchor: usize) -> wordcraft_doc::Blocks {
    let mut paras: Vec<_> = ["One", "Two", "Three"].iter().map(|t| wordcraft_doc::Paragraph::with_text(t, Default::default())).collect();
    for p in &mut paras {
        (p.props.space_before, p.props.space_after) = (Some(0.0), Some(0.0));
    }
    if let Some(float) = float {
        let end = paras[anchor].text.len();
        paras[anchor].insert_object(end, rect_shape(150.0, 34.0, float), &Default::default()).unwrap();
    }
    paras.into_iter().map(wordcraft_doc::para_block).collect()
}

/// Each line's left edge and top.
fn lines<'a>(items: impl IntoIterator<Item = &'a Placed>) -> Vec<(f32, f32)> {
    items.into_iter().filter_map(|i| if let Placed::Lines { para, x, y, .. } = i { Some((x + para.x_of(0, 0).unwrap(), *y)) } else { None }).collect()
}

fn on_page(wrap: Wrap, y: f32) -> Float {
    Float { wrap, h_rel: Anchor::Page, v_rel: Anchor::Page, y, dist: 0.0, ..Default::default() }
}

/// As storytold/wordcraft#6489 measured in Word for Windows.
#[test]
fn a_headers_text_wraps_around_a_float_anchored_in_a_later_paragraph() {
    crate::test_fonts();
    let header = |float: Option<Float>, anchor: usize| {
        let mut d = Document::from_text("Body");
        let id = d.add_part(PartKind::Header, paragraphs(float, anchor));
        d.last_section.headers.default = Some(id);
        let l = lay(&d);
        let page = &l.pages[0];
        let mut out = lines(&page.header);
        out.extend(lines(&page.items));
        out
    };
    let plain = header(None, 0);
    for wrap in [Wrap::TopAndBottom, Wrap::Square] {
        let float = Float { x: 60.0, ..on_page(wrap, plain[0].1) };
        let last = header(Some(float.clone()), 2);
        assert_eq!(last, header(Some(float), 0), "{wrap:?}: the anchor's paragraph makes no difference");
        assert_ne!(last[0], plain[0], "{wrap:?}: the first line goes round it");
    }
}

/// A letterhead's logo laid out in its header cell (`layoutInCell`), anchored in the cell's second
/// paragraph and set down from the page: it stands at the cell's top, both lines beside it.
#[test]
fn an_object_set_from_its_cells_top_has_every_line_beside_it() {
    crate::test_fonts();
    let cell = |float: Option<Float>, anchor: usize| {
        let mut d = Document::from_text("Body");
        let mut t = Table::new(1, 1, 400.0);
        t.rows[0].cells[0].blocks = paragraphs(float, anchor);
        d.insert_block(StoryRef::Body, &Path::top(0), wordcraft_doc::Block::Table(t)).unwrap();
        let l = lay(&d);
        let items = &l.pages[0].items;
        (lines(items), shapes(items).first().copied())
    };
    let (plain, _) = cell(None, 0);
    let float = on_page(Wrap::Square, 0.0);
    let (beside, object) = cell(Some(float.clone()), 1);
    let object = object.expect("the object is drawn");
    assert!((object.y - plain[0].1).abs() < 0.5, "it starts at the cell's top: {object:?}");
    for (k, line) in beside.iter().enumerate().take_while(|(k, _)| plain[*k].1 < object.bottom() - 1.0) {
        assert!(line.0 >= object.right() - 0.01 && (line.1 - plain[k].1).abs() < 0.01, "line {k} is beside it: {line:?}");
    }
    assert_eq!(beside, cell(Some(float), 0).0, "the anchor's paragraph makes no difference");
    // One placed on the page (`layoutInCell` off) still starts at its own paragraph here.
    let (outside, _) = cell(Some(Float { outside_cell: true, ..on_page(Wrap::Square, 0.0) }), 1);
    assert_eq!(outside[0], plain[0], "the line before the anchor stays");
}

/// The object takes the whole page its line goes on to: the line doesn't leave with it for the
/// next page, and the next, for as long as the object is in the way there too.
#[test]
fn an_object_as_high_as_the_page_does_not_push_its_line_from_page_to_page() {
    crate::test_fonts();
    let mut d = Document::from_text("Before\u{c} \nAfter");
    let page = d.last_section.clone();
    let float = Float { x: 10.0, ..on_page(Wrap::Tight, 10.0) };
    let object = rect_shape(page.page_w - 20.0, page.page_h - 20.0, float);
    let mut p = d.body[0].as_para().unwrap().clone();
    p.insert_object(p.text.len(), object, &Default::default()).unwrap();
    d.body[0] = wordcraft_doc::para_block(p);
    let pages = lay(&d).pages.len();
    assert!(pages <= 4, "{pages} pages");
}
