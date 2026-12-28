//! Leaf: an ODT carries what OpenDocument can't say, so that saving in it loses nothing, and
//! what another application changes in the file counts.

use std::sync::Arc;

use craft_zip::Compression::Deflated;
use wordcraft_doc::control::{ContentControl, ControlKind};
use wordcraft_doc::para::InlineObject;
use wordcraft_doc::props::CharProps;
use wordcraft_doc::{Block, Document, Paragraph, Table};
use wordcraft_engine::io;

const COPY: &str = "Leaf/document.json";

fn files(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut z = craft_zip::Archive::open(bytes, craft_zip::Limits { max_entries: 10_000, max_total_bytes: 256 << 20 }).unwrap();
    let names: Vec<String> = z.names().map(|n| n.into_owned()).collect();
    names.into_iter().map(|n| (n.clone(), z.read(&n, 64 << 20).unwrap().unwrap())).collect()
}

fn has(bytes: &[u8], name: &str) -> bool {
    files(bytes).iter().any(|(n, _)| n == name)
}

/// The package with `change` made in file `name`, as another application might.
fn changed(bytes: &[u8], name: &str, change: impl Fn(&str) -> String) -> Vec<u8> {
    let mut out = craft_zip::Writer::new();
    for (n, data) in files(bytes) {
        let data = if n == name { change(std::str::from_utf8(&data).unwrap()).into_bytes() } else { data };
        out.add(&n, &data, Deflated).unwrap();
    }
    out.finish().unwrap()
}

/// A document with things ODF has no form for: a table's description, a control's lock around
/// formatted text, and a part of the file it came from.
fn rich() -> Document {
    let mut p = Paragraph::with_text("Name: here.", CharProps::default());
    let mut control = ContentControl::new(ControlKind::RichText);
    (control.tag, control.title, control.id) = ("name".into(), "Name".into(), Some(7));
    p.insert_object(6, InlineObject::ControlStart { control: Box::new(control) }, &CharProps::default()).unwrap();
    let end = p.text.len() - 1;
    p.insert_object(end, InlineObject::ControlEnd, &CharProps::default()).unwrap();
    let mut table = Table::new(2, 2, 300.0);
    table.props.description = Some("Sales by year".into());
    let mut d = io::open_bytes("plain.txt", b"Last line.").unwrap();
    d.body.insert(0, wordcraft_doc::para_block(p));
    d.body.insert(1, Arc::new(Block::Table(table)));
    d.passthrough.insert("word/custom.xml".into(), Arc::new(b"<a/>".to_vec()));
    d.core.title = "Before".into();
    d
}

#[test]
fn what_odf_cannot_say_comes_back() {
    let doc = rich();
    for name in ["a.odt", "a.ott"] {
        let bytes = io::save_bytes(name, &doc).unwrap();
        assert!(has(&bytes, COPY));
        let back = io::open_bytes(name, &bytes).unwrap();
        assert_eq!(back, doc);
        // Every file is in the manifest, and saving again adds no copy of the copy.
        let again = io::save_bytes(name, &back).unwrap();
        let listed = files(&again).into_iter().find(|(n, _)| n == "META-INF/manifest.xml").map(|(_, d)| String::from_utf8(d).unwrap()).unwrap();
        for (n, _) in files(&again).iter().filter(|(n, _)| n != "mimetype" && n != "META-INF/manifest.xml") {
            assert_eq!(listed.matches(&format!("manifest:full-path=\"{n}\"")).count(), 1, "{n}: {listed}");
        }
        assert_eq!(files(&again).len(), files(&bytes).len());
        assert_eq!(io::open_bytes(name, &again).unwrap(), doc);
    }
}

#[test]
fn a_document_odf_says_whole_has_no_copy() {
    let odt = wordcraft_formats::odt::export(&io::open_bytes("a.txt", b"Plain.").unwrap()).unwrap();
    let read = io::open_bytes("a.odt", &odt).unwrap();
    assert!(!has(&io::save_bytes("b.odt", &read).unwrap(), COPY));
}

#[test]
fn text_changed_by_another_application_counts() {
    let bytes = io::save_bytes("a.odt", &rich()).unwrap();
    let edited = changed(&bytes, "content.xml", |s| s.replace("Last line.", "Another line."));
    let back = io::open_bytes("a.odt", &edited).unwrap();
    assert!(back.body.iter().filter_map(|b| b.as_para()).any(|p| p.text == "Another line."));
    // The old copy goes nowhere.
    assert!(!back.passthrough.keys().any(|k| k.contains("Leaf/")), "{:?}", back.passthrough.keys());
    let saved = io::save_bytes("a.odt", &back).unwrap();
    assert!(io::open_bytes("a.odt", &saved).unwrap() == back);
    for (name, data) in files(&saved) {
        assert!(!String::from_utf8_lossy(&data).contains("Last line."), "{name}");
    }
}

#[test]
fn only_changed_properties_come_from_the_package() {
    let doc = rich();
    let bytes = changed(&io::save_bytes("a.odt", &doc).unwrap(), "meta.xml", |s| s.replace(">Before<", ">After<"));
    let mut back = io::open_bytes("a.odt", &bytes).unwrap();
    assert_eq!(back.core.title, "After");
    (back.core, back.custom_props) = (doc.core.clone(), doc.custom_props.clone());
    assert_eq!(back, doc);
}

#[test]
fn a_damaged_copy_is_left_aside() {
    let bytes = io::save_bytes("a.odt", &rich()).unwrap();
    for change in [|_: &str| "{".repeat(100_000), |s: &str| s[..s.len() / 2].to_string(), |s: &str| s.replacen("\"version\":1", "\"version\":2", 1)] {
        let back = io::open_bytes("a.odt", &changed(&bytes, COPY, change)).unwrap();
        assert!(back.body.iter().filter_map(|b| b.as_para()).any(|p| p.text == "Last line."));
        assert!(back.body.iter().all(|b| !matches!(&**b, Block::Table(t) if t.props.description.is_some())));
    }
}

#[test]
fn a_password_covers_the_copy() {
    let doc = rich();
    let bytes = io::save_bytes_with("a.odt", &doc, Some("pw"), &Default::default()).unwrap();
    assert!(!files_raw_contains(&bytes, b"Sales by year"));
    assert_eq!(io::open_bytes_with("a.odt", &bytes, Some("pw")).unwrap().0, doc);
}

fn files_raw_contains(bytes: &[u8], what: &[u8]) -> bool {
    bytes.windows(what.len()).any(|w| w == what) || files(bytes).iter().any(|(_, d)| d.windows(what.len()).any(|w| w == what))
}

#[test]
fn names_dates_and_macros_left_out_are_not_in_the_copy() {
    let mut doc = rich();
    doc.core.creator = "Mira Calloway".into();
    doc.core.last_modified_by = "Mira Calloway".into();
    doc.settings.remove_personal_info = true;
    doc.settings.remove_date_time = true;
    let comment =
        wordcraft_doc::Comment { author: "Mira Calloway".into(), initials: "MC".into(), date: "2026-01-02T03:04:05Z".into(), ..Default::default() };
    doc.comments.insert(1, comment);
    doc.passthrough.insert("word/vbaProject.bin".into(), Arc::new(b"MACRO CODE".to_vec()));
    let bytes = io::save_bytes("a.odt", &doc).unwrap();
    assert!(has(&bytes, COPY));
    for secret in ["Mira Calloway", "2026-01-02", "MACRO CODE"] {
        assert!(!files_raw_contains(&bytes, secret.as_bytes()), "{secret}");
    }
    let back = io::open_bytes("a.odt", &bytes).unwrap();
    assert_eq!(back.comments[&1].author, "Author");
}
