use serde_json::json;
use wordcraft_doc::props::Underline;
use wordcraft_doc::{Document, Pos};
use wordcraft_engine::Session;

fn session() -> Session {
    let mut s = Session::new(Document::from_text("one two three"));
    s.run("select.range", &json!({"anchor": Pos::body(0, 0), "focus": Pos::body(0, 7)})).unwrap();
    s
}

fn first(s: &Session) -> (Option<Underline>, Option<bool>) {
    let props = &s.doc.body[0].as_para().unwrap().runs[0].props;
    (props.underline, props.underline_words)
}

fn run(s: &mut Session, args: serde_json::Value) {
    s.run("format.underline", &args).unwrap();
}

#[test]
fn words_only_combines_with_every_style() {
    let mut s = session();
    run(&mut s, json!({"style": "double"}));
    run(&mut s, json!({"words": true}));
    assert_eq!(first(&s), (Some(Underline::Double), Some(true)));
    run(&mut s, json!({"style": "wave", "keepWords": true}));
    assert_eq!(first(&s), (Some(Underline::Wave), Some(true)));
    // A plain line has a name of its own in every format.
    run(&mut s, json!({"style": "single", "keepWords": true}));
    assert_eq!(first(&s), (Some(Underline::Words), None));
    run(&mut s, json!({"style": "dotted", "keepWords": true}));
    assert_eq!(first(&s), (Some(Underline::Dotted), Some(true)));
    run(&mut s, json!({"words": false}));
    assert_eq!(first(&s), (Some(Underline::Dotted), Some(false)));
}

#[test]
fn a_style_alone_replaces_the_whole_underline() {
    let mut s = session();
    run(&mut s, json!({"style": "words"}));
    run(&mut s, json!({"style": "double"}));
    assert_eq!(first(&s), (Some(Underline::Double), None));
    run(&mut s, json!({"words": true}));
    run(&mut s, json!({"value": false}));
    assert_eq!(first(&s), (Some(Underline::None), None), "turning it on again gives a plain line");
}

#[test]
fn a_mixed_selection_keeps_each_style_and_is_one_undo_step() {
    let mut s = session();
    run(&mut s, json!({"style": "double"}));
    s.run("select.range", &json!({"anchor": Pos::body(0, 0), "focus": Pos::body(0, 13)})).unwrap();
    let before = s.doc.clone();
    run(&mut s, json!({"words": true}));
    let runs: Vec<_> = s.doc.body[0].as_para().unwrap().runs.iter().map(|r| (r.props.underline, r.props.underline_words)).collect();
    assert_eq!(runs, [(Some(Underline::Double), Some(true)), (None, Some(true))]);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.doc, before);
}
