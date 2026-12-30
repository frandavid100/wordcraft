//! A field's result is one character of the paragraph, but text of its lines: it wraps as the same
//! text typed does, and the caret goes past it line by line.

use crate::*;
use wordcraft_doc::{Document, InlineObject, Paragraph, Path, Pos, StoryRef};

const BEFORE: &str = "Injections suit mild cases (";
const CITED: &str =
    "Borgermann, Kaufmann, Sperling, Stohrer, & Rubben, 2010; Moore & Lucas, 2010; Abrams, Cardozo, Khoury, & Wein, 2005; Schröder, et al., 2009";
const AFTER: &str = "). Slings suit the others, and the overall satisfaction with them is high.";

fn lay(doc: &Document) -> DocLayout {
    crate::test_fonts();
    layout(doc, &mut LayoutCache::new(), &LayoutOptions::default())
}

fn with_field(result: &str) -> Document {
    let mut p = Paragraph::with_text(&format!("{BEFORE}{AFTER}"), Default::default());
    let field =
        InlineObject::Field { instr: "CITATION Bor10".into(), result: result.into(), locked: false, dirty: false, code: false, form: String::new() };
    p.insert_object(BEFORE.len(), field, &Default::default()).unwrap();
    let mut d = Document::new();
    d.body = vec![std::sync::Arc::new(wordcraft_doc::Block::Para(p))];
    d
}

/// The body's paragraph and the pages its pieces are on, with their lines.
fn pieces(l: &DocLayout) -> Vec<(usize, std::sync::Arc<ParaLayout>, std::ops::Range<usize>)> {
    let mut out = Vec::new();
    for (page, p) in l.pages.iter().enumerate() {
        for it in &p.items {
            if let Placed::Lines { story: StoryRef::Body, para, l0, l1, .. } = it {
                out.push((page, para.clone(), *l0..*l1));
            }
        }
    }
    out
}

#[test]
fn a_long_result_wraps_like_the_same_text_typed() {
    let typed = lay(&Document::from_text(&format!("{BEFORE}{CITED}{AFTER}")));
    let field = lay(&with_field(CITED));
    let ends = |l: &DocLayout| {
        let (_, para, _) = pieces(l).remove(0);
        para.lines.iter().map(|l| l.xs.last().copied().unwrap()).collect::<Vec<_>>()
    };
    let (typed, field) = (ends(&typed), ends(&field));
    assert!(typed.len() > 2 && typed.len() == field.len(), "{typed:?} {field:?}");
    for (a, b) in typed.iter().zip(&field) {
        assert!((a - b).abs() < 0.5, "{typed:?} {field:?}");
    }
    // An address longer than the line breaks inside it.
    let l = lay(&with_field(&"address/of/a/file_".repeat(12)));
    let (_, para, _) = pieces(&l).remove(0);
    assert!(para.lines.iter().all(|l| l.xs.last().is_some_and(|x| *x <= l.right + 1.0)));
}

#[test]
fn the_caret_goes_past_a_long_result() {
    let l = lay(&with_field(&format!("{CITED}; {CITED}")));
    let at = |off: usize| Pos { story: StoryRef::Body, path: Path::top(0), off };
    let field = BEFORE.len();
    let top = |p: &Pos| l.caret(p).unwrap().top;
    assert!(top(&at(field)) < top(&at(field + 3)), "before it on its first line, after it on its last");
    let end = BEFORE.len() + 3 + AFTER.len();
    for (mut pos, dir, to) in [(at(2), 1, at(end)), (at(end), -1, at(0))] {
        let last = top(&to);
        let mut steps = 0;
        while top(&pos) != last {
            let (next, _) = l.vertical(&pos, None, dir, 0).unwrap();
            assert!((top(&next) - top(&pos)) * dir as f32 > 0.0, "{pos:?} {next:?}");
            pos = next;
            steps += 1;
            assert!(steps < 20);
        }
    }
}

#[test]
fn a_result_goes_on_in_a_column_of_another_width() {
    let mut d = with_field(&format!("{CITED}; ").repeat(40));
    d.last_section.columns = wordcraft_doc::section::Columns { count: 2, space: 20.0, separator: false, widths: vec![(150.0, 20.0), (280.0, 0.0)] };
    let l = lay(&d);
    let pieces = pieces(&l);
    assert!(pieces.len() > 2);
    // Every cluster is laid once, in order.
    let mut next = 0;
    for (_, para, lines) in &pieces {
        for line in para.lines.get(lines.clone()).unwrap() {
            assert_eq!(line.c0, next);
            next = line.c1;
        }
    }
    assert_eq!(next, pieces[0].1.clusters.len());
}
