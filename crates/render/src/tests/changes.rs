use super::*;

/// The page of `text` and what it draws.
fn drawn(text: &str, tinted: bool) -> (Document, std::sync::Arc<Page>, PageDraws) {
    let mut doc = Document::from_text(text);
    if tinted {
        doc.settings.page_color = Some(Rgb(0xF0, 0xF0, 0xE0));
    }
    let page = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default()).pages[0].clone();
    let draws = PageDraws::of(&doc, &page, &RenderOptions::default());
    (doc, page, draws)
}

/// The old raster with only the changed part drawn again is the new raster, at sizes where lines
/// fall between pixels, and typing one letter redraws a small part of the page.
#[test]
fn the_changed_part_over_the_old_raster_make_the_new_one() {
    let lines = |word: &str| format!("First, Ñandú jÿ\nSecond {word} gjpq\nThird line\nFourth ÁÉ");
    let opts = RenderOptions::default();
    for scale in [0.31_f32, 1.0, 1.337, 2.0] {
        let (old_doc, old_page, old) = drawn(&lines("word"), false);
        for word in ["words", "Áwordy", "", "one more\nand another"] {
            let (doc, page, new) = drawn(&lines(word), false);
            let PageChange::Part(part) = new.changed_since(&old) else { panic!("{word}: only a part changes") };
            let (columns, rows) = pixel_part(&page, scale, &part);
            let mut pixels = render_page(&old_doc, &old_page, scale, &opts);
            let whole = render_page(&doc, &page, scale, &opts);
            let part = render_part(&doc, &page, &new, scale, (columns.clone(), rows.clone()), &opts).unwrap();
            assert_eq!((part.width, part.height), (columns.end - columns.start, rows.end - rows.start));
            let stride = whole.width as usize * 4;
            let old_rows = pixels.pixels.chunks_exact_mut(stride).skip(rows.start as usize);
            for (old, new) in old_rows.zip(part.pixels.chunks_exact(part.width as usize * 4)) {
                old[columns.start as usize * 4..columns.end as usize * 4].copy_from_slice(new);
            }
            // The rasteriser's own rounding may move a value by one: rows count from another place.
            let same = pixels.pixels.iter().zip(&whole.pixels).all(|(a, b)| a.abs_diff(*b) <= 1);
            assert!(same, "{word} at {scale}");
            assert!(part.height < whole.height / 4, "{word} at {scale}: {rows:?} of {}", whole.height);
        }
    }
}

#[test]
fn the_same_page_has_no_changes_and_another_paper_changes_all_of_it() {
    let (_, _, a) = drawn("Some text", false);
    assert_eq!(a.changed_since(&drawn("Some text", false).2), PageChange::None);
    assert_eq!(a.changed_since(&drawn("Some text", true).2), PageChange::All);
}

/// Typing at the end of a line leaves what is before the letter out of the part to draw.
#[test]
fn letters_before_the_edit_are_not_drawn_again() {
    let (_, _, old) = drawn("A line of some length wor", false);
    let (_, page, new) = drawn("A line of some length word", false);
    let PageChange::Part(part) = new.changed_since(&old) else { panic!("only a part changes") };
    let line = page.body;
    assert!(part.x > line.x + part.w && part.right() < line.right(), "{part:?} in {line:?}");
}

/// A rule halfway between two pixel rows, the first of them where the changed rows start, is
/// drawn on the row it has in the whole page.
#[test]
fn a_rule_on_the_edge_of_the_changed_rows_stays_in_its_row() {
    let opts = RenderOptions::default();
    let (doc, page, mut draws) = drawn("Some text", false);
    draws.layers[1].1.push(Draw::Line {
        x0: 10.0,
        y0: 40.0,
        x1: 90.0,
        y1: 40.0,
        width: 1.0,
        color: Rgb::BLACK,
        stroke: Stroke::Solid,
        alpha: 1.0,
        text_bg: None,
    });
    let whole = render_part(&doc, &page, &draws, 1.0, (0..u32::MAX, 0..64), &opts).unwrap();
    let part = render_part(&doc, &page, &draws, 1.0, (0..u32::MAX, 40..64), &opts).unwrap();
    assert_eq!(part.height, 24);
    assert!(part.pixels == whole.pixels[whole.pixels.len() - part.pixels.len()..]);
}
