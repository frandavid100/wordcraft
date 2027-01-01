//! The package parts that kept objects refer to, and their relationships.
//!
//! They are in [`Document::passthrough`] by name; the manifest under [`MANIFEST`] gives their
//! content types and relationships, a line each (`P` part, type; `R` part, id, type, target, `I`
//! or `E` when it is outside the file).

use super::*;

const MANIFEST: &str = "wordcraft:embedded.parts";
const PACKAGE_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/package";
const SHEET_CT: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
const CHART_CT: &str = "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";

/// A relationship of a part.
#[derive(Clone, Debug)]
pub(super) struct Rel {
    pub id: String,
    pub kind: String,
    pub target: String,
    pub external: bool,
}

/// The name of the chart part that `source` shows.
pub(super) fn chart_ref(source: &Embedded) -> Option<&str> {
    source.refs.iter().find(|r| !r.external && r.kind.rsplit('/').next() == Some("chart")).map(|r| r.target.as_str())
}

/// The kept parts of a document, to read and to add to.
pub(super) struct Parts {
    bytes: BTreeMap<String, Arc<Vec<u8>>>,
    manifest: String,
}

impl Parts {
    pub(super) fn of(doc: &Document) -> Parts {
        let manifest = doc.passthrough.get(MANIFEST).map(|m| String::from_utf8_lossy(m).into_owned()).unwrap_or_default();
        Parts { bytes: doc.passthrough.clone(), manifest }
    }

    pub(super) fn store(mut self, doc: &mut Document) {
        self.bytes.insert(MANIFEST.into(), Arc::new(self.manifest.into_bytes()));
        doc.passthrough = self.bytes;
    }

    /// The part `name` as markup with its names as written. `None` when it isn't a chart with
    /// the usual prefixes.
    pub(super) fn tree(&self, name: &str) -> Option<El> {
        let limits = craft_xml::Limits { max_input: 64 << 20, ..Default::default() };
        let space = craft_xml::Options::default().strict().with_limits(limits).parse(self.bytes.get(name)?).ok()?;
        let prefix = |p: &str, uri: &str| space.attr(&format!("xmlns:{p}")) == Some(uri);
        let usual = space.name == "c:chartSpace"
            && prefix("c", "http://schemas.openxmlformats.org/drawingml/2006/chart")
            && prefix("a", "http://schemas.openxmlformats.org/drawingml/2006/main")
            && prefix("r", "http://schemas.openxmlformats.org/officeDocument/2006/relationships");
        usual.then_some(space)
    }

    pub(super) fn rels(&self, part: &str) -> Vec<Rel> {
        let rel = |line: &str| match line.split('\t').collect::<Vec<_>>().as_slice() {
            ["R", p, id, kind, target, mode] if *p == part => {
                Some(Rel { id: (*id).into(), kind: (*kind).into(), target: (*target).into(), external: *mode == "E" })
            }
            _ => None,
        };
        self.manifest.lines().filter_map(rel).collect()
    }

    pub(super) fn content_type(&self, part: &str) -> String {
        let ct = |line: &str| match line.split('\t').collect::<Vec<_>>().as_slice() {
            ["P", p, ct] if *p == part => Some((*ct).to_string()),
            _ => None,
        };
        self.manifest.lines().find_map(ct).unwrap_or_else(|| CHART_CT.into())
    }

    /// The workbook with the data of the chart `part`, when the file holds it, and whether the
    /// data are in another file instead.
    pub(super) fn workbook(&self, part: &str, space: &El) -> (Option<&[u8]>, bool) {
        let id = space.child("c:externalData").and_then(|d| d.attr("r:id"));
        match id.and_then(|id| self.rels(part).into_iter().find(|r| r.id == id)) {
            Some(r) if r.external => (None, true),
            Some(r) => (self.bytes.get(&r.target).map(|b| b.as_slice()), false),
            None => (None, false),
        }
    }

    /// Makes `bytes` the workbook of the chart `space`, whose relationships are `rels`.
    pub(super) fn set_workbook(&mut self, space: &mut El, rels: &mut Vec<Rel>, bytes: Vec<u8>) {
        let name = self.add("word/embeddings/Microsoft_Excel_Sheet", ".xlsx", bytes, SHEET_CT.into(), &[]);
        let old = space.child("c:externalData").and_then(|d| d.attr("r:id")).map(str::to_string);
        rels.retain(|r| Some(&r.id) != old.as_ref());
        let id = old.unwrap_or_else(|| (1..).map(|n| format!("rId{n}")).find(|id| rels.iter().all(|r| r.id != *id)).unwrap_or_default());
        rels.push(Rel { id: id.clone(), kind: PACKAGE_REL.into(), target: name, external: false });
        if space.child("c:externalData").is_none() {
            let data = El::new("c:externalData").with_attr("r:id", id).with_child(El::new("c:autoUpdate").with_attr("val", "0"));
            insert(space, data, SPACE);
        }
    }

    /// Adds a part named `stem`, a number and `ext`. Returns its name.
    pub(super) fn add(&mut self, stem: &str, ext: &str, bytes: Vec<u8>, content_type: String, rels: &[Rel]) -> String {
        let used = |name: &String| self.bytes.keys().any(|k| k.eq_ignore_ascii_case(name));
        let name = (1..).map(|n: u32| format!("{stem}{n}{ext}")).find(|n| !used(n)).unwrap_or_default();
        if !self.manifest.is_empty() && !self.manifest.ends_with('\n') {
            self.manifest.push('\n');
        }
        self.manifest.push_str(&format!("P\t{name}\t{content_type}\n"));
        for r in rels {
            let mode = if r.external { "E" } else { "I" };
            self.manifest.push_str(&format!("R\t{name}\t{}\t{}\t{}\t{mode}\n", r.id, r.kind, r.target));
        }
        self.bytes.insert(name.clone(), Arc::new(bytes));
        name
    }

    /// The parts that `source` needs, and the manifest.
    pub(super) fn reached(self, source: &Embedded) -> BTreeMap<String, Arc<Vec<u8>>> {
        let mut todo: Vec<String> = source.refs.iter().filter(|r| !r.external).map(|r| r.target.clone()).collect();
        let mut out = BTreeMap::new();
        while let Some(name) = todo.pop() {
            let Some(bytes) = self.bytes.get(&name).filter(|_| !out.contains_key(&name)) else { continue };
            // The workbook isn't drawn.
            let drawn = !name.to_ascii_lowercase().contains("/embeddings/");
            out.insert(name.clone(), if drawn { bytes.clone() } else { Arc::new(Vec::new()) });
            todo.extend(self.rels(&name).into_iter().filter(|r| !r.external).map(|r| r.target));
        }
        out.insert(MANIFEST.into(), Arc::new(self.manifest.into_bytes()));
        out
    }
}
