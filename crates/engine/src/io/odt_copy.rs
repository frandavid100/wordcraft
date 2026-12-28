//! What OpenDocument can't say, kept beside it (Leaf).
//!
//! The ODT writer maps the document to ODF 1.3, which has no form for some of what the model
//! holds (Word's content controls, field switches, picture effects, table descriptions…) and
//! reads other things back in an equivalent form of its own. A package whose text doesn't read
//! back as the document it was written from also carries the document in the native format
//! ([`DOCUMENT`]), and opening the package takes that one.
//!
//! The copy is only good for the text it was written with: it states the digests of the
//! package's own files, and it is dropped as soon as one differs, which is what happens once
//! another application saves the file (LibreOffice also leaves out files it doesn't know). The
//! OpenDocument text is then what counts, as for any other file. Pictures aren't repeated: the
//! copy names the package's.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use craft_zip::Compression::{Deflated, Stored};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use wordcraft_doc::Document;

/// The folder of the copy's files, and the document in it.
const DIR: &str = "Leaf/";
const DOCUMENT: &str = "Leaf/document.json";
const MANIFEST: &str = "META-INF/manifest.xml";

/// `Document::passthrough` keys under which the ODF reader keeps the files it doesn't know, and
/// the list of them (`path\tmedia type` lines).
const PART: &str = "odf-part/";
const PARTS: &str = "odf-parts";

/// The version of the copy's layout; one of a later version isn't read.
const VERSION: u32 = 1;

/// The most a copy may inflate to, and all that is read from its package.
const MAX_COPY: u64 = 256 << 20;
const MAX_TOTAL: u64 = 2 << 30;
const MAX_ENTRIES: u64 = 20_000;

/// The package's files a copy stands for.
#[derive(PartialEq, Serialize, Deserialize)]
struct Digests {
    content: String,
    styles: String,
    settings: String,
}

/// The copy as it is written (`D` a reference) and read.
#[derive(Serialize, Deserialize)]
struct Copy<D> {
    version: u32,
    digests: Digests,
    /// The properties' digest: a file manager may change them and nothing else, and then only
    /// they come from the package.
    meta: String,
    /// The package's file with each of the document's pictures, by its key; the same for the
    /// parts of the source file it keeps.
    media: BTreeMap<String, String>,
    parts: BTreeMap<String, String>,
    document: D,
}

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn archive(bytes: &[u8]) -> Option<craft_zip::Archive<'_>> {
    craft_zip::Archive::open(bytes, craft_zip::Limits { max_entries: MAX_ENTRIES, max_total_bytes: MAX_TOTAL }).ok()
}

/// The digests of the package's files, and of its properties.
fn digests(zip: &mut craft_zip::Archive<'_>) -> Option<(Digests, String)> {
    let mut of = |name: &str| Some(digest(&zip.read(name, MAX_COPY).ok()??));
    Some((Digests { content: of("content.xml")?, styles: of("styles.xml")?, settings: of("settings.xml")? }, of("meta.xml")?))
}

/// Takes the files of a copy out of the parts the ODF reader kept: they are of the file as it
/// was, never of the next one.
fn strip(doc: &mut Document) {
    let ours = |path: &str| path.starts_with(DIR);
    doc.passthrough.retain(|key, _| !key.strip_prefix(PART).is_some_and(ours));
    let list = doc.passthrough.get(PARTS).map(|list| {
        let text = String::from_utf8_lossy(list);
        text.lines().filter(|line| !ours(line)).map(|line| format!("{line}\n")).collect::<String>()
    });
    match list {
        Some(list) if list.is_empty() => drop(doc.passthrough.remove(PARTS)),
        Some(list) => drop(doc.passthrough.insert(PARTS.into(), Arc::new(list.into_bytes()))),
        None => {}
    }
}

/// The document of package `bytes`: `read`, which the ODF reader made of it, or the copy the
/// package carries while it is still that text's.
pub(crate) fn restored(mut read: Document, bytes: &[u8]) -> Document {
    if !read.passthrough.contains_key(&format!("{PART}{DOCUMENT}")) {
        return read;
    }
    strip(&mut read);
    match copy(bytes) {
        Ok((mut doc, same_meta)) => {
            // The markup of the file, to write what isn't edited as it was.
            doc.kept = read.kept;
            if !same_meta {
                (doc.core, doc.custom_props) = (read.core, read.custom_props);
            }
            doc
        }
        Err(why) => {
            log::info!("the copy in the ODT isn't used: {why}");
            read
        }
    }
}

/// The copy in package `bytes`, and whether the package's properties are still its own.
fn copy(bytes: &[u8]) -> Result<(Document, bool), String> {
    let mut zip = archive(bytes).ok_or("the package can't be read")?;
    let (now, meta) = digests(&mut zip).ok_or("a file is missing")?;
    let json = zip.read(DOCUMENT, MAX_COPY).map_err(|e| e.to_string())?.ok_or("it is missing")?;
    if super::json_depth(&json) > super::NATIVE_MAX_DEPTH {
        return Err("it is nested too deep".into());
    }
    let mut de = serde_json::Deserializer::from_slice(&json);
    // The scan above bounds the depth serde_json would otherwise cap at 128.
    de.disable_recursion_limit();
    let copy = Copy::<Document>::deserialize(&mut de).map_err(|e| e.to_string())?;
    if copy.version != VERSION {
        return Err(format!("it is of version {}", copy.version));
    }
    if copy.digests != now {
        return Err("another application changed the text".into());
    }
    let mut doc = copy.document;
    let mut files: BTreeMap<String, Arc<Vec<u8>>> = BTreeMap::new();
    for (names, store) in [(copy.media, &mut doc.media), (copy.parts, &mut doc.passthrough)] {
        for (key, path) in names {
            let data = match files.get(&path) {
                Some(data) => data.clone(),
                None => {
                    let data = Arc::new(zip.read(&path, MAX_COPY).map_err(|e| e.to_string())?.ok_or_else(|| format!("{path} is missing"))?);
                    files.insert(path, data.clone());
                    data
                }
            };
            store.insert(key, data);
        }
    }
    // As for any model from JSON: its run lengths may be wrong.
    doc.normalize_runs();
    Ok((doc, copy.meta == meta))
}

/// `doc` without the names and dates its privacy settings leave out of saved files, as the DOCX
/// writer writes it; and without the copy of the file it was opened from.
pub(crate) fn prepared(doc: &Document) -> std::borrow::Cow<'_, Document> {
    let (names, dates) = (doc.settings.remove_personal_info, doc.settings.remove_date_time);
    // Macros only go in the formats that carry them, as in Word's.
    let left_out = |k: &str| k.to_ascii_lowercase().contains("vbaproject") || k.strip_prefix(PART).is_some_and(|p| p.starts_with(DIR));
    if !names && !dates && !doc.passthrough.keys().any(|k| left_out(k)) {
        return std::borrow::Cow::Borrowed(doc);
    }
    let mut doc = doc.clone();
    strip(&mut doc);
    doc.passthrough.retain(|key, _| !left_out(key));
    if names {
        for c in doc.comments.values_mut() {
            (c.author, c.initials) = ("Author".into(), "A".into());
        }
        doc.revisions.iter_mut().for_each(|r| r.author = "Author".into());
        (doc.core.creator, doc.core.last_modified_by) = Default::default();
        // The company and manager, and the building blocks as they were in the file.
        doc.passthrough.retain(|key, _| key != "wordcraft:app.kept" && key != "wordcraft:glossary.read" && !key.starts_with("word/glossary"));
    }
    if dates {
        for c in doc.comments.values_mut() {
            (c.date, c.date_utc) = Default::default();
        }
        for r in &mut doc.revisions {
            (r.date, r.date_utc) = Default::default();
        }
    }
    std::borrow::Cow::Owned(doc)
}

/// The file of the package holding each part of `store`, by its key: one in `at` with the same
/// bytes, or a new one, `added`.
fn place<'a>(
    store: &'a BTreeMap<String, Arc<Vec<u8>>>,
    at: &mut HashMap<&'a [u8], String>,
    added: &mut Vec<(String, &'a [u8])>,
) -> BTreeMap<String, String> {
    let mut path = |data: &'a [u8]| {
        let new = || {
            let path = format!("{DIR}files/{}", digest(data));
            added.push((path.clone(), data));
            path
        };
        at.entry(data).or_insert_with(new).clone()
    };
    store.iter().map(|(key, data)| (key.clone(), path(data))).collect()
}

/// Package `odt`, just written from `doc`, with a copy of `doc` in it when the package alone
/// doesn't read back as the same document.
pub(crate) fn with_copy(doc: &Document, odt: Vec<u8>) -> Result<Vec<u8>, String> {
    if wordcraft_formats::odt::import(&odt).is_ok_and(|read| read == *doc) {
        return Ok(odt);
    }
    let mut zip = archive(&odt).ok_or("ODT: the package can't be read back")?;
    let (now, meta) = digests(&mut zip).ok_or("ODT: a file is missing from the package")?;
    let names: Vec<String> = zip.names().filter(|n| !n.ends_with('/')).map(|n| n.into_owned()).collect();
    let mut files: Vec<(String, Vec<u8>)> = Vec::with_capacity(names.len());
    for name in names {
        let data = zip.read(&name, MAX_TOTAL).map_err(|e| format!("ODT: {e}"))?.ok_or_else(|| format!("ODT: {name} is missing"))?;
        files.push((name, data));
    }
    // Bytes the package has already are named; the rest go beside the copy.
    let mut at: HashMap<&[u8], String> = files.iter().map(|(name, data)| (data.as_slice(), name.clone())).collect();
    let mut added: Vec<(String, &[u8])> = Vec::new();
    let (media, parts) = (place(&doc.media, &mut at, &mut added), place(&doc.passthrough, &mut at, &mut added));
    let mut document = doc.clone();
    (document.media, document.passthrough) = Default::default();
    let copy = Copy { version: VERSION, digests: now, meta, media, parts, document: &document };
    let json = serde_json::to_vec(&copy).map_err(|e| e.to_string())?;
    if super::json_depth(&json) > super::NATIVE_MAX_DEPTH || json.len() as u64 > MAX_COPY {
        // Saved without it, what ODF can't say would be lost without a word.
        return Err("ODT: the document is too large for all of it to be kept in this format. Save it as DOCX.".into());
    }
    added.push((DOCUMENT.into(), &json));
    let mut out = craft_zip::Writer::new();
    let fail = |e: craft_zip::Error| format!("ODT: {e}");
    for (name, data) in &files {
        if name == MANIFEST {
            // Every file has its entry: LibreOffice refuses a package with one its manifest
            // doesn't list.
            let entries: String = added
                .iter()
                .map(|(p, _)| format!("<manifest:file-entry manifest:full-path=\"{p}\" manifest:media-type=\"{}\"/>\n", kind(p)))
                .collect();
            let text = String::from_utf8_lossy(data).replacen("</manifest:manifest>", &format!("{entries}</manifest:manifest>"), 1);
            out.add(name, text.as_bytes(), Deflated).map_err(fail)?;
        } else {
            let packed = name == "mimetype" || name.starts_with("Pictures/");
            out.add(name, data, if packed { Stored } else { Deflated }).map_err(fail)?;
        }
    }
    for (name, data) in &added {
        out.add(name, data, Deflated).map_err(fail)?;
    }
    out.finish().map_err(fail)
}

fn kind(path: &str) -> &'static str {
    if path == DOCUMENT { "application/json" } else { "application/octet-stream" }
}
