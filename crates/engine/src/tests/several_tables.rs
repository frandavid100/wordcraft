//! Documents with several tables of contents and of figures, each a field of its own.

use super::*;
use wordcraft_doc::Path;
use wordcraft_doc::para::InlineObject;
use wordcraft_doc::props::CharProps;

/// `lines` as a document, each with its style.
fn document(lines: &[(&str, &str)]) -> Session {
    let text: Vec<&str> = lines.iter().map(|(_, t)| *t).collect();
    let mut s = Session::new(wordcraft_doc::Document::from_text(&text.join("\n")));
    for (i, (style, _)) in lines.iter().enumerate() {
        if !style.is_empty() {
            crate::cmd::para::ensure_builtin_style(&mut s, style);
            s.doc.para_mut(StoryRef::Body, &Path::top(i)).unwrap().props.style = Some((*style).into());
        }
    }
    s
}

/// Field `instr` around paragraphs `first..=last`, as a file holds a table.
fn field(s: &mut Session, first: usize, last: usize, instr: &str, locked: bool) {
    let p = s.doc.para_mut(StoryRef::Body, &Path::top(last)).unwrap();
    p.insert_object(p.len(), InlineObject::FieldEnd, &CharProps::default()).unwrap();
    let p = s.doc.para_mut(StoryRef::Body, &Path::top(first)).unwrap();
    p.insert_object(0, InlineObject::FieldStart { instr: instr.into(), locked, dirty: false }, &CharProps::default()).unwrap();
}

/// The entries of the table whose instruction holds `instr`: their style and text.
fn table(s: &Session, instr: &str) -> Vec<(String, String)> {
    let r = s.doc.field_ranges(StoryRef::Body).into_iter().find(|r| r.depth == 0 && r.instr.contains(instr)).unwrap();
    (r.start.path.last()..=r.end.path.last())
        .filter_map(|i| s.doc.body[i].as_para())
        .map(|p| (p.props.style.clone().unwrap_or_default(), p.plain_text()))
        .filter(|(_, t)| !t.is_empty())
        .collect()
}

fn own(entries: &[(&str, &str)]) -> Vec<(String, String)> {
    entries.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

/// A report with a contents, a contents of its appendix and a list of figures, all out of date.
fn report() -> Session {
    let mut s = document(&[
        ("TOC1", "Old\t9"),
        ("TOC1", "Old appendix\t9"),
        ("", ""),
        ("TableofFigures", "Old figure\t9"),
        ("", "Below"),
        ("Heading1", "One"),
        ("Caption", "Kiln"),
        ("Heading1", "Appendix"),
        ("Heading2", "Methods"),
        ("Heading1", "After"),
    ]);
    let p = s.doc.para_mut(StoryRef::Body, &Path::top(6)).unwrap();
    p.insert_text(0, "Figure : ", &CharProps::default()).unwrap();
    let seq = InlineObject::Field {
        instr: "SEQ Figure \\* ARABIC".into(),
        result: "1".into(),
        locked: false,
        dirty: false,
        code: false,
        form: String::new(),
    };
    p.insert_object(7, seq, &CharProps::default()).unwrap();
    for (at, o) in [(8, InlineObject::BookmarkEnd { name: "Appx".into() }), (7, InlineObject::BookmarkStart { name: "appx".into() })] {
        s.doc.para_mut(StoryRef::Body, &Path::top(at)).unwrap().insert_object(0, o, &CharProps::default()).unwrap();
    }
    field(&mut s, 0, 0, r#"TOC \o "1-1""#, false);
    field(&mut s, 1, 2, r#"TOC \b Appx"#, false);
    field(&mut s, 3, 3, r#"TOC \h \c "Figure""#, false);
    s
}

/// Updating the fields rebuilds each table from its own instruction, in its own field: the
/// second contents lists its bookmark only, and the figures keep their style and links.
#[test]
fn every_table_is_rebuilt_from_its_own_instruction() {
    let mut s = report();
    s.sel = crate::Selection::caret(Pos::body(4, 2));
    for _ in 0..2 {
        run(&mut s, "references.updateFields", json!({"all": true}));
        assert_eq!(table(&s, "Appx"), own(&[("TOC1", "Appendix\t1"), ("TOC2", "Methods\t1")]));
        assert_eq!(table(&s, "Figure"), own(&[("TableofFigures", "Figure 1: Kiln\t1")]));
        let contents: Vec<String> =
            s.doc.body[1..].iter().filter_map(|b| b.as_para()).take_while(|p| !p.plain_text().is_empty()).map(|p| p.plain_text()).collect();
        assert_eq!(contents[..3], ["One\t1", "Appendix\t1", "After\t1"], "{}", text(&s));
        assert!(!text(&s).contains("Old"), "{}", text(&s));
        assert_eq!(s.doc.para_at(&s.sel.focus).unwrap().plain_text(), "Below", "the caret stays on its text");
    }
    let r = s.doc.field_ranges(StoryRef::Body).into_iter().find(|r| r.instr.contains("Figure")).unwrap();
    let entry = s.doc.para_at(&r.start).unwrap();
    assert!(entry.props_of_char(4).link.as_deref().is_some_and(|l| l.starts_with("#_Toc")), "{entry:?}");
    assert!(!s.doc.styles.styles.iter().any(|st| st.id == "ListEntry"), "no style of ours is left in the file");
}

/// A locked table keeps its entries, whatever kind it is, and one emptied by its author stays
/// empty instead of repeating the contents.
#[test]
fn locked_and_emptied_tables_stay_as_they_are() {
    let mut s = document(&[("TOC1", "Mine\t9"), ("", ""), ("", "Listed"), ("", "Cited"), ("Heading1", "One"), ("TOC1", "Real\t9")]);
    field(&mut s, 0, 0, r#"TOC \o "1-2""#, true);
    field(&mut s, 1, 1, r#"TOC \o "1-3""#, false);
    field(&mut s, 2, 2, r#"TOC \c "Figure""#, true);
    field(&mut s, 3, 3, "BIBLIOGRAPHY", true);
    field(&mut s, 5, 5, r#"TOC \o "1-4""#, false);
    run(&mut s, "references.updateFields", json!({"all": true}));
    assert_eq!(table(&s, "1-2"), own(&[("TOC1", "Mine\t9")]));
    assert_eq!(table(&s, "1-3"), []);
    assert_eq!(table(&s, "Figure"), own(&[("", "Listed")]));
    assert_eq!(table(&s, "BIBLIOGRAPHY"), own(&[("", "Cited")]));
    assert!(text(&s).ends_with("One\t1"), "{}", text(&s));
}

/// What shares the table's first and last paragraphs, and a section break inside it, stay.
#[test]
fn rebuilding_a_table_keeps_what_is_around_it() {
    let mut s = document(&[("", "Main\t9"), ("TOC1", "Old\t9"), ("TOC1", "Older\t9"), ("Heading1", "One")]);
    field(&mut s, 0, 0, r#"TOC \o "1-1""#, false);
    field(&mut s, 1, 2, r#"TOC \o "1-2""#, false);
    let p = s.doc.para_mut(StoryRef::Body, &Path::top(1)).unwrap();
    p.insert_object(0, InlineObject::BookmarkStart { name: "Here".into() }, &CharProps::default()).unwrap();
    p.section = Some(Box::default());
    let p = s.doc.para_mut(StoryRef::Body, &Path::top(2)).unwrap();
    p.insert_text(p.len(), "After it", &CharProps::default()).unwrap();
    run(&mut s, "references.updateToc", json!({}));
    let r = s.doc.field_ranges(StoryRef::Body).into_iter().find(|r| r.instr.contains("1-2")).unwrap();
    let first = s.doc.para_at(&r.start).unwrap();
    assert!(matches!(first.object_at(0), Some(InlineObject::BookmarkStart { .. })), "{first:?}");
    // The break starts a page after the table.
    assert_eq!(table(&s, "1-2"), own(&[("TOC1", "One\t2")]));
    let after = s.doc.body[r.end.path.last() + 1].as_para().unwrap();
    assert_eq!(after.plain_text(), "After it");
    assert_eq!(s.doc.body.iter().filter_map(|b| b.as_para()).filter(|p| p.section.is_some()).count(), 1);
}

/// `add` puts another table at the caret and leaves the first alone; both open from the saved
/// file with their entries inside their own fields.
#[test]
fn a_second_table_is_added_and_saved() {
    let mut s = document(&[("Heading1", "One"), ("Heading2", "Two"), ("", "End")]);
    run(&mut s, "references.toc", json!({"levels": 1, "add": true}));
    s.sel = crate::Selection::caret(Pos::body(s.doc.body.len() - 1, 0));
    let depth = s.undo_depth();
    run(&mut s, "references.toc", json!({"levels": 2, "title": "Second", "add": true}));
    assert_eq!(s.undo_depth(), depth + 1);
    assert_eq!(table(&s, "1-2"), own(&[("TOC1", "One\t1"), ("TOC2", "Two\t1")]));
    assert_eq!(s.doc.para_at(&s.sel.focus).unwrap().plain_text(), "End");
    assert_eq!(text(&s).matches("Second").count(), 1);
    assert_eq!(text(&s).matches("Contents").count(), 1);
}

/// A tab typed after a heading's number is kept, as Word lists it.
#[test]
fn a_typed_number_keeps_its_tab() {
    let mut s = document(&[("Heading1", "1.0\tScope")]);
    run(&mut s, "references.toc", json!({"levels": 1}));
    assert!(text(&s).contains("1.0\tScope\t1"), "{}", text(&s));
}
