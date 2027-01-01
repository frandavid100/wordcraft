//! Tables put in a text frame, the way Word positioned them before tables could float (Word 97).

use std::sync::Arc;

use crate::para::{Anchor, FloatAlign};
use crate::props::{TableFloat, TextFrame};
use crate::styles::StyleSheet;
use crate::{Block, Document, Table};

/// Gives each table whose paragraphs are all in a text frame (`w:framePr`) that frame's place, as
/// Word does when it opens one: the table is then a floating one (`w:tblpPr`), which is also how
/// Word saves it. In the body, and in headers, footers and the other parts. For readers, once the
/// document is read.
pub fn place_framed_tables(doc: &mut Document) {
    let styles = &doc.styles;
    let parts = doc.parts.values_mut().map(|p| &mut p.blocks);
    for block in std::iter::once(&mut doc.body).chain(parts).flat_map(|blocks| blocks.iter_mut()) {
        let Block::Table(t) = &**block else { continue };
        if t.props.float.is_some() {
            continue;
        }
        let Some(float) = frame_of(t, styles).as_ref().and_then(table_float) else { continue };
        if let Block::Table(t) = Arc::make_mut(block) {
            t.props.float = Some(float);
        }
    }
}

/// The frame of the first paragraph of `t`, when all of them are in one.
fn frame_of(t: &Table, styles: &StyleSheet) -> Option<TextFrame> {
    let mut first = None;
    for block in t.rows.iter().flat_map(|r| &r.cells).flat_map(|c| &c.blocks) {
        let frame = match &**block {
            Block::Para(p) => styles.resolve_para(&p.props).frame?,
            Block::Table(nested) => frame_of(nested, styles)?,
        };
        first.get_or_insert(frame);
    }
    first
}

/// Where a table in frame `f` floats. `None` for a frame that places nothing: Word leaves one with
/// no size or offset, in line with the text, in tables that stand in it.
fn table_float(f: &TextFrame) -> Option<TableFloat> {
    if f.wrap == "auto" && f.x == 0.0 && f.y == 0.0 && f.h_anchor == "text" && f.v_anchor != "page" {
        return None;
    }
    let anchor = |a: &str, text| match a {
        "page" => Anchor::Page,
        "margin" => Anchor::Margin,
        _ => text,
    };
    Some(TableFloat {
        h_rel: anchor(&f.h_anchor, Anchor::Column),
        v_rel: anchor(&f.v_anchor, Anchor::Paragraph),
        x: f.x,
        y: f.y,
        h_align: f.x_align.as_deref().and_then(FloatAlign::from_ooxml),
        v_align: f.y_align.as_deref().and_then(FloatAlign::from_ooxml),
        dist: [f.h_space, f.v_space, f.h_space, f.v_space],
        overlap: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::props::ParaProps;
    use crate::{Paragraph, PartKind, para_block};

    fn table(frames: [Option<TextFrame>; 2]) -> Arc<Block> {
        let mut t = Table::new(1, 2, 200.0);
        for (c, frame) in t.rows[0].cells.iter_mut().zip(frames) {
            let mut p = Paragraph::with_text("cell", Default::default());
            p.props = ParaProps { frame, ..Default::default() };
            c.blocks = vec![para_block(p)];
        }
        Arc::new(Block::Table(t))
    }

    fn float(b: &Arc<Block>) -> Option<TableFloat> {
        b.as_table().and_then(|t| t.props.float)
    }

    #[test]
    fn a_table_all_in_a_frame_floats_where_the_frame_is() {
        let frame = TextFrame {
            x: 510.0,
            y: 252.0,
            h_anchor: "page".into(),
            v_anchor: "page".into(),
            wrap: "around".into(),
            h_space: 9.0,
            ..Default::default()
        };
        let inline = TextFrame { h_anchor: "text".into(), v_anchor: "margin".into(), wrap: "auto".into(), ..Default::default() };
        let mut d = Document::from_text("Text");
        d.body.insert(0, table([Some(frame.clone()), Some(frame.clone())]));
        d.body.insert(1, table([Some(frame.clone()), None]));
        d.body.insert(2, table([Some(inline.clone()), Some(inline)]));
        let header = d.add_part(PartKind::Header, vec![table([Some(frame.clone()), Some(frame)])]);
        place_framed_tables(&mut d);
        for b in [&d.body[0], &d.parts[&header].blocks[0]] {
            let f = float(b).expect("in the frame");
            assert_eq!((f.h_rel, f.v_rel, f.x, f.y, f.dist[0]), (Anchor::Page, Anchor::Page, 510.0, 252.0, 9.0));
        }
        assert_eq!(float(&d.body[1]), None, "only part of it is in the frame");
        assert_eq!(float(&d.body[2]), None, "the frame places nothing");
    }
}
