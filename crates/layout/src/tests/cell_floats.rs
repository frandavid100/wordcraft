//! Synthetic letterhead geometry. No external documents or image assets are used.
use super::*;
use wordcraft_doc::para::{Anchor, Float, Wrap};
use wordcraft_doc::props::VAlign;
use wordcraft_doc::{Paragraph, PartKind};

fn picture(name: &str, w: f32, h: f32, x: f32, y: f32, wrap: Wrap, dist: f32) -> InlineObject {
    InlineObject::Image {
        media: name.into(),
        w,
        h,
        alt: name.into(),
        float: Float { wrap, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x, y, dist, ..Default::default() },
        crop: [0.0; 4],
        fx: Default::default(),
        ole: None,
    }
}

fn cell_rect(items: &[Placed]) -> Rect {
    items.iter().find_map(|p| if let Placed::Cell { rect, .. } = p { Some(*rect) } else { None }).unwrap()
}

/// A body-table letterhead: a central front-of-text box and two pictures close to the cell's
/// outer edges. Both picture boxes fit; neither their offsets nor the box may move inward.
#[test]
fn cell_letterhead_keeps_picture_offsets_inside_the_outer_edges() {
    let mut d = Document::from_text("Synthetic body");
    d.last_section.page_w = 612.0;
    d.last_section.page_h = 792.0;
    d.last_section.margin_left = 70.9;
    d.last_section.margin_right = 31.5;
    d.last_section.margin_top = 31.2;
    let mut t = Table::new(1, 1, 453.6);
    t.props.style = None;
    t.props.width = Some(453.6);
    t.props.indent = Some(21.05);
    let border = Some(Border { style: BorderStyle::Single, width: 0.5, ..Default::default() });
    t.props.borders = Some(Borders { top: border, left: border, bottom: border, right: border, ..Default::default() });
    t.rows[0].props.height = Some(63.75);
    let mut p = Paragraph::default();
    let box_story = d.add_part(PartKind::TextBox, vec![wordcraft_doc::para_block(Paragraph::with_text("Synthetic letterhead", Default::default()))]);
    let mut central = rect_shape(332.25, 52.5, Float { wrap: Wrap::InFrontOfText, x: 59.9, y: 5.8, dist: 9.0, ..Default::default() });
    if let InlineObject::Shape { story, .. } = &mut central {
        *story = Some(box_story);
    }
    p.insert_object(0, central, &Default::default()).unwrap();
    p.insert_object(0, picture("right", 47.25, 61.6, 395.95, 1.4, Wrap::Through, 9.0), &Default::default()).unwrap();
    p.insert_object(0, picture("left", 63.75, 56.25, -5.15, 2.0, Wrap::Through, 9.0), &Default::default()).unwrap();
    t.rows[0].cells[0].blocks = vec![wordcraft_doc::para_block(p)];
    d.insert_block(StoryRef::Body, &Path::top(0), Block::Table(t)).unwrap();
    let layout = lay(&d);
    let items = &layout.pages[0].items;
    let cell = cell_rect(items);
    let mut checked = 0;
    for item in items {
        if let Placed::Object { rect, origin, text_box, .. } = item {
            let (x, y) = if text_box.is_some() {
                (59.9, 5.8)
            } else if rect.w > 60.0 {
                (-5.15, 2.0)
            } else {
                (395.95, 1.4)
            };
            assert!(rect.x >= cell.x - 0.01 && rect.right() <= cell.right() + 0.01, "the original box fits the outer cell: {rect:?}, {cell:?}");
            assert!((rect.x - origin.x - x).abs() < 0.5, "offset {x} was moved: {rect:?}, origin {origin:?}");
            assert!((rect.y - origin.y - y).abs() < 0.01, "vertical placement is unchanged");
            checked += 1;
        }
    }
    assert_eq!(checked, 3, "two pictures and one central text box");
}

/// A centred header table wider than the text column, with a picture anchored far to its left.
/// The picture touches the outer cell edge, not the text inset or the wrap-distance boundary.
#[test]
fn cell_letterhead_pulls_an_outside_picture_to_the_outer_left_edge() {
    for dist in [0.0, 9.0, 24.0] {
        let mut d = Document::from_text("Synthetic body");
        d.last_section.page_w = 612.0;
        d.last_section.page_h = 792.0;
        d.last_section.margin_left = 70.85;
        d.last_section.margin_right = 70.85;
        d.last_section.header = 5.65;
        let mut t = Table::new(1, 1, 498.05);
        t.props.style = None;
        t.props.width_pct = Some(105.9);
        t.props.align = Some(Align::Center);
        t.rows[0].props.height = Some(67.95);
        t.rows[0].cells[0].props.valign = Some(VAlign::Center);
        let mut p = Paragraph::with_text("Synthetic header", Default::default());
        p.insert_object(0, picture("logo", 79.0, 47.55, -94.7, 2.3, Wrap::BehindText, dist), &Default::default()).unwrap();
        t.rows[0].cells[0].blocks = vec![wordcraft_doc::para_block(p)];
        let header = d.add_part(PartKind::Header, vec![Arc::new(Block::Table(t))]);
        d.last_section.headers.default = Some(header);
        let layout = lay(&d);
        let items = &layout.pages[0].header;
        let cell = cell_rect(items);
        assert!((cell.x - 56.976).abs() < 0.5, "the centred outer cell begins at {cell:?}");
        let objects: Vec<_> =
            items.iter().filter_map(|p| if let Placed::Object { rect, origin, .. } = p { Some((*rect, *origin)) } else { None }).collect();
        assert_eq!(objects.len(), 1);
        let (rect, origin) = objects[0];
        assert!((rect.x - cell.x).abs() < 0.5, "wrap distance {dist}: picture {rect:?}, outer cell {cell:?}");
        assert!((rect.y - origin.y - 2.3).abs() < 0.01, "vertical placement is unchanged");
    }
}

/// A picture behind the text stays where its offset puts it when it only crosses the cell's edges,
/// or is past its right one: a background as wide as the page, or a photo under the next column.
#[test]
fn a_picture_behind_the_text_crosses_the_edges_of_its_cell() {
    for (w, offset) in [(600.0, -60.0), (150.0, 240.0), (300.0, 100.0)] {
        let mut d = Document::from_text("Body");
        let mut t = Table::new(1, 2, 468.0);
        let mut p = Paragraph::default();
        p.insert_object(0, picture("background", w, 40.0, offset, 2.0, Wrap::BehindText, 9.0), &Default::default()).unwrap();
        t.rows[0].cells[0].blocks = vec![wordcraft_doc::para_block(p)];
        d.insert_block(StoryRef::Body, &Path::top(0), Block::Table(t)).unwrap();
        let layout = lay(&d);
        let placed =
            layout.pages[0].items.iter().find_map(|p| if let Placed::Object { rect, origin, .. } = p { Some((*rect, *origin)) } else { None });
        let (rect, origin) = placed.unwrap();
        assert!((rect.x - origin.x - offset).abs() < 0.5, "{w} wide at {offset}: {rect:?}, origin {origin:?}");
    }
}

/// An object with Layout in table cell off goes where its offsets put it from the page and the text's
/// column, its text box's text with it, and takes no room in its cell when it is measured down the
/// page. Word 2013's layout keeps it in its cell.
#[test]
fn an_object_not_laid_out_in_its_cell_is_placed_from_the_page() {
    for (v_rel, mode) in [(Anchor::Page, 14), (Anchor::Paragraph, 14), (Anchor::Page, 15)] {
        let mut d = Document::from_text("Body");
        d.settings.compat_mode = Some(mode);
        let id = d.add_part(wordcraft_doc::PartKind::TextBox, vec![wordcraft_doc::para_block(Paragraph::with_text("Inside", Default::default()))]);
        let float = Float { wrap: Wrap::TopAndBottom, h_rel: Anchor::Column, v_rel, x: 5.0, y: 300.0, outside_cell: true, ..Default::default() };
        let shape = InlineObject::Shape {
            kind: wordcraft_doc::para::ShapeKind::TextBox,
            w: 400.0,
            h: 30.0,
            fill: None,
            stroke: None,
            stroke_width: 0.0,
            float,
            story: Some(id),
            effects: Default::default(),
            freeform: None,
            extra: Default::default(),
        };
        let mut p = Paragraph::with_text("Cell", Default::default());
        p.insert_object(0, shape, &Default::default()).unwrap();
        let mut t = Table::new(1, 2, 468.0);
        t.rows[0].cells[1].blocks = vec![wordcraft_doc::para_block(p)];
        d.insert_block(StoryRef::Body, &Path::top(0), Block::Table(t)).unwrap();
        let layout = lay(&d);
        let page = &layout.pages[0];
        let rect = page.items.iter().find_map(|p| if let Placed::Object { rect, .. } = p { Some(*rect) } else { None }).unwrap();
        let drawn = page.items.iter().find_map(|p| if let Placed::Shape { rect, .. } = p { Some(*rect) } else { None }).unwrap();
        let text = |part| {
            page.items.iter().find_map(|p| match p {
                Placed::Lines { story, x, y, .. } if matches!(story, StoryRef::Part(_)) == part => Some((*x, *y)),
                _ => None,
            })
        };
        let (inside, cell) = (
            text(true).unwrap(),
            page.items.iter().find_map(|p| if let Placed::Cell { rect, cell: 1, .. } = p { Some(*rect) } else { None }).unwrap(),
        );
        assert_eq!(drawn, rect);
        assert!(rect.contains(wordcraft_geom::Point::new(inside.0, inside.1)), "{inside:?} in {rect:?}");
        if mode == 15 {
            assert!(rect.x > cell.x, "{rect:?} in {cell:?}");
            continue;
        }
        assert!((rect.x - page.body.x - 5.0).abs() < 0.5, "{rect:?} in the column {:?}", page.body);
        if v_rel == Anchor::Page {
            assert!((rect.y - 300.0).abs() < 0.5 && cell.h < 40.0, "{rect:?}, its cell {cell:?}");
        }
    }
}

/// Confinement follows the particular cell, including asymmetric margins and RTL column
/// mirroring (cell margins themselves stay on the sides they name).
#[test]
fn cell_float_outer_edges_include_asymmetric_and_mirrored_margins() {
    for rtl in [false, true] {
        for (offset, at_left) in [(-100.0, true), (300.0, false)] {
            let mut d = Document::from_text("Body");
            let mut t = Table::new(1, 2, 468.0);
            t.props.bidi_visual = rtl;
            t.props.cell_margins = Some([0.0, 12.0, 0.0, 3.0]);
            let mut p = Paragraph::default();
            p.insert_object(0, picture("logo", 40.0, 20.0, offset, 2.0, Wrap::Square, 9.0), &Default::default()).unwrap();
            t.rows[0].cells[1].blocks = vec![wordcraft_doc::para_block(p)];
            d.insert_block(StoryRef::Body, &Path::top(0), Block::Table(t)).unwrap();
            let layout = lay(&d);
            let items = &layout.pages[0].items;
            let cell = items.iter().find_map(|p| if let Placed::Cell { rect, cell: 1, .. } = p { Some(*rect) } else { None }).unwrap();
            let picture = items.iter().find_map(|p| if let Placed::Image { rect, .. } = p { Some(*rect) } else { None }).unwrap();
            let edge = if at_left { picture.x - cell.x } else { picture.right() - cell.right() };
            assert!(edge.abs() < 0.5, "rtl {rtl}, offset {offset}: picture {picture:?}, cell {cell:?}");
        }
    }
}

#[test]
fn a_group_in_a_cell_goes_whole_to_one_page_with_the_text_of_its_boxes() {
    crate::test_fonts();
    let mut d = Document::from_text("Below");
    let box_text = vec![wordcraft_doc::para_block(Paragraph::with_text("in the upper box", Default::default()))];
    let id = d.add_part(PartKind::TextBox, box_text);
    let shape = |story| InlineObject::Shape {
        kind: wordcraft_doc::para::ShapeKind::Rectangle,
        w: 100.0,
        h: 60.0,
        fill: None,
        stroke: None,
        stroke_width: 1.0,
        float: Default::default(),
        story,
        freeform: None,
        effects: Default::default(),
        extra: Default::default(),
    };
    let float = Float { wrap: Wrap::Square, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x: 0.0, y: 20.0, ..Default::default() };
    let children = [(0.0, Some(id)), (240.0, None)].map(|(y, story)| wordcraft_doc::para::GroupChild { x: 0.0, y, obj: shape(story) }).into();
    let group = InlineObject::Group { w: 100.0, h: 300.0, float, ch_w: 100.0, ch_h: 300.0, children, canvas: None };
    // Its anchor is low enough on the page for the upper box to fit there and the lower one not to.
    let mut anchor = Paragraph::with_text("Chart", Default::default());
    anchor.insert_object(5, group, &Default::default()).unwrap();
    let mut blocks: Vec<_> = (0..30).map(|_| wordcraft_doc::para_block(Paragraph::with_text("line", Default::default()))).collect();
    blocks.push(wordcraft_doc::para_block(anchor));
    let mut t = Table::new(1, 1, 468.0);
    t.rows[0].cells[0].blocks = blocks;
    d.insert_block(StoryRef::Body, &Path::top(0), wordcraft_doc::Block::Table(t)).unwrap();
    let l = lay(&d);
    let pages = |is: &dyn Fn(&Placed) -> bool| -> Vec<usize> {
        l.pages.iter().enumerate().flat_map(|(n, p)| p.items.iter().filter(|it| is(it)).map(move |_| n)).collect()
    };
    assert_eq!(pages(&|it| matches!(it, Placed::Shape { .. })), [1, 1], "both boxes go over together");
    assert_eq!(pages(&|it| matches!(it, Placed::Lines { story: StoryRef::Part(_), .. })), [1], "and the text with its box");
}
