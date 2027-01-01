//! The workbook that keeps a chart's data: changing its cells, or giving it a sheet with them.
//!
//! An XLSX package (ECMA-376 Part 1 §18) is changed part by part: what isn't about the chart's
//! cells is written as it was read.

use std::collections::{BTreeMap, HashSet};

use craft_opc::{Limits, Package};
use craft_xml::{El, Node};

const WORKBOOK: &str = "xl/workbook.xml";
const WORKBOOK_RELS: &str = "xl/_rels/workbook.xml.rels";
const STYLES: &str = "xl/styles.xml";
const TYPES: &str = "[Content_Types].xml";
const SHEET_CT: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
const SHEET_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet";
const MAIN_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
/// Most columns and rows of a sheet.
const MAX_COLUMNS: u32 = 16_384;
const MAX_ROWS: u32 = 1_048_576;
/// Most bytes of an unpacked workbook.
const MAX_BYTES: u64 = 256 << 20;

/// A cell of a sheet, counted from 1.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Ref {
    pub sheet: String,
    pub row: u32,
    pub column: u32,
}

/// What a cell takes.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Cell {
    Number(Option<f64>),
    Text(String),
    /// The name of a series, which may head a table of the workbook too.
    Name(String),
}

/// A sheet to write: a column for the categories and one for each series.
pub(super) struct Sheet {
    pub name: String,
    pub columns: Vec<Column>,
    /// Dates count from 1904.
    pub date1904: bool,
}

pub(super) struct Column {
    pub name: String,
    pub cells: Vec<Cell>,
    /// Number format code.
    pub format: Option<String>,
}

/// The parts of a workbook.
struct Book {
    parts: BTreeMap<String, Vec<u8>>,
}

impl Book {
    fn open(bytes: &[u8]) -> Option<Book> {
        let package = Package::open(bytes, &Limits::new(10_000, MAX_BYTES, MAX_BYTES)).ok()?;
        // A damaged file would lose what couldn't be read.
        if !package.skipped().is_empty() || package.get(WORKBOOK).is_none() {
            return None;
        }
        let parts = package.names().filter_map(|n| Some((n.to_string(), package.get(n)?.to_vec()))).collect();
        Some(Book { parts })
    }

    fn tree(&self, part: &str) -> Option<El> {
        craft_xml::Options::default().strict().parse(self.parts.get(part)?).ok()
    }

    fn set(&mut self, part: &str, tree: &El) {
        let text = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n{}", tree.to_xml());
        self.parts.insert(part.to_string(), text.into_bytes());
    }

    /// The sheets' names and parts.
    fn sheets(&self) -> Option<Vec<(String, String)>> {
        let book = self.tree(WORKBOOK).filter(|b| b.name == "workbook")?;
        let rels = self.tree(WORKBOOK_RELS)?;
        let part = |id: &str| {
            let target = rels.elements().find(|r| r.attr("Id") == Some(id))?.attr("Target")?;
            Some(target.strip_prefix('/').map_or_else(|| craft_opc::resolve("xl", target), str::to_string))
        };
        let sheet = |s: &El| Some((s.attr("name")?.to_string(), part(s.attr_local("id").filter(|_| s.has_attr("r:id"))?)?));
        book.child("sheets")?.elements().map(sheet).collect()
    }

    fn has(&self, folder: &str) -> bool {
        self.parts.keys().any(|k| k.starts_with(folder))
    }

    fn finish(mut self) -> Option<Vec<u8>> {
        let types = self.parts.remove(TYPES)?;
        let entries: Vec<(String, Vec<u8>)> = std::iter::once((TYPES.to_string(), types)).chain(self.parts).collect();
        craft_opc::zip_entries(&entries).ok()
    }
}

/// Whether the workbook can be changed here.
pub(super) fn readable(bytes: &[u8]) -> bool {
    Book::open(bytes).and_then(|b| b.sheets()).is_some()
}

/// The cells of a reference such as `Sheet1!$B$2:$B$5` or `(Sheet1!$B$2,Sheet1!$D$2)`, in order.
/// `None` for what isn't a row, a column or cells one by one of this workbook, or is more than
/// `most`.
pub(super) fn cells(formula: &str, most: usize) -> Option<Vec<Ref>> {
    let formula = formula.trim();
    let formula = formula.strip_prefix('(').and_then(|f| f.strip_suffix(')')).unwrap_or(formula);
    let mut quoted = false;
    let areas = formula.split(|c: char| {
        quoted ^= c == '\'';
        c == ',' && !quoted
    });
    let mut out = Vec::new();
    for area in areas {
        let (sheet, range) = area.trim().rsplit_once('!')?;
        let sheet = match sheet.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
            Some(s) => s.replace("''", "'"),
            None => sheet.to_string(),
        };
        if sheet.is_empty() || sheet.contains(['[', ':']) {
            return None;
        }
        let (from, to) = range.split_once(':').unwrap_or((range, range));
        let ((c1, r1), (c2, r2)) = (address(from)?, address(to)?);
        if (c1 != c2 && r1 != r2) || c2 < c1 || r2 < r1 {
            return None;
        }
        let count = usize::try_from((c2 - c1).max(r2 - r1)).ok()? + 1;
        if out.len() + count > most {
            return None;
        }
        out.extend((r1..=r2).flat_map(|row| (c1..=c2).map(move |column| (row, column))).map(|(row, column)| Ref {
            sheet: sheet.clone(),
            row,
            column,
        }));
    }
    Some(out)
}

/// The column and row of `$B$12`.
fn address(text: &str) -> Option<(u32, u32)> {
    let text = text.trim().replace('$', "");
    let digits = text.find(|c: char| c.is_ascii_digit())?;
    let (letters, row) = text.split_at_checked(digits)?;
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    let column =
        letters.chars().try_fold(0u32, |n, c| c.to_ascii_uppercase().is_ascii_uppercase().then(|| n * 26 + (c.to_ascii_uppercase() as u32 - 64)))?;
    let row = row.parse::<u32>().ok()?;
    (1..=MAX_COLUMNS).contains(&column).then_some(())?;
    (1..=MAX_ROWS).contains(&row).then_some((column, row))
}

/// The letters of the column at `index`, from 0.
pub(super) fn column_name(index: usize) -> String {
    let (mut n, mut out) = (index + 1, String::new());
    while n > 0 {
        let digit = u8::try_from((n - 1) % 26).unwrap_or(0);
        out.insert(0, char::from(b'A' + digit));
        n = (n - 1) / 26;
    }
    out
}

/// A sheet's name as formulas write it.
pub(super) fn quoted(sheet: &str) -> String {
    let plain = sheet.starts_with(|c: char| c.is_ascii_alphabetic()) && sheet.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    // `AB12` would be a cell.
    if plain && address(sheet).is_none() { sheet.to_string() } else { format!("'{}'", sheet.replace('\'', "''")) }
}

/// The workbook with these cells changed. `None` when it can't be without touching others.
pub(super) fn set_cells(bytes: &[u8], cells: &[(Ref, Cell)]) -> Option<Vec<u8>> {
    let mut book = Book::open(bytes)?;
    // A table says the names of its columns too, and a workbook where they differ is damaged.
    if cells.iter().any(|(_, c)| matches!(c, Cell::Name(_) | Cell::Text(_))) && book.has("xl/tables/") {
        return None;
    }
    let sheets = book.sheets()?;
    let mut by_part: BTreeMap<&str, Vec<(&Ref, &Cell)>> = BTreeMap::new();
    for (at, cell) in cells {
        let (_, part) = sheets.iter().find(|(name, _)| name.eq_ignore_ascii_case(&at.sheet))?;
        by_part.entry(part).or_default().push((at, cell));
    }
    let mut formulas = false;
    for (part, cells) in by_part {
        let mut sheet = book.tree(part).filter(|s| s.name == "worksheet")?;
        let data = sheet.child_mut("sheetData")?;
        for (at, cell) in cells {
            let c = cell_at(data, at)?;
            if let Some(f) = c.child("f") {
                // Others may be written as this one's formula.
                if f.has_attr("t") {
                    return None;
                }
                formulas = true;
            }
            write(c, cell);
        }
        book.set(part, &sheet);
    }
    if formulas {
        forget_order(&mut book)?;
    }
    // What is worked out from these cells was with the old values.
    let mut workbook = book.tree(WORKBOOK)?;
    if let Some(calc) = workbook.child_mut("calcPr") {
        calc.set_attr("fullCalcOnLoad", "1");
        book.set(WORKBOOK, &workbook);
    }
    book.finish()
}

/// Takes away the order in which formulas are worked out, which would name cells that have none
/// now. Programs make it again.
fn forget_order(book: &mut Book) -> Option<()> {
    const CHAIN: &str = "calcChain.xml";
    if book.parts.remove(&format!("xl/{CHAIN}")).is_none() {
        return Some(());
    }
    for (part, attr) in [(TYPES, "PartName"), (WORKBOOK_RELS, "Target")] {
        let mut tree = book.tree(part)?;
        tree.children.retain(|n| !matches!(n, Node::El(e) if e.attr(attr).is_some_and(|v| v.ends_with(CHAIN))));
        book.set(part, &tree);
    }
    Some(())
}

/// The cell at `at`, added if the sheet doesn't have it. `None` when its cells don't say where
/// they are.
fn cell_at<'a>(data: &'a mut El, at: &Ref) -> Option<&'a mut El> {
    let row = slot(data, "row", |r| r.attr_u32("r"), at.row, &at.row.to_string())?;
    let name = format!("{}{}", column_name(at.column as usize - 1), at.row);
    slot(row, "c", |c| address(c.attr("r")?).map(|(column, _)| column), at.column, &name)
}

/// The child `name` of `parent` at `place`, added in order if it isn't there.
fn slot<'a>(parent: &'a mut El, name: &str, place: impl Fn(&El) -> Option<u32>, at: u32, label: &str) -> Option<&'a mut El> {
    let mut index = parent.children.len();
    let mut found = false;
    for (i, n) in parent.children.iter().enumerate() {
        let Node::El(e) = n else { continue };
        let p = place(e)?;
        if p >= at {
            (index, found) = (i, p == at);
            break;
        }
    }
    if !found {
        parent.children.insert(index, Node::El(El::new(name).with_attr("r", label)));
    }
    match parent.children.get_mut(index) {
        Some(Node::El(e)) => Some(e),
        _ => None,
    }
}

/// Puts `cell` in `c`, which keeps its look.
fn write(c: &mut El, cell: &Cell) {
    c.children.clear();
    c.remove_attr("t");
    match cell {
        Cell::Number(Some(v)) => c.push(El::new("v").with_text(v.to_string())),
        Cell::Number(None) => {}
        Cell::Text(t) | Cell::Name(t) => {
            c.set_attr("t", "inlineStr");
            c.push(El::new("is").with_child(El::new("t").with_attr("xml:space", "preserve").with_text(t.as_str())));
        }
    }
}

/// Whether the workbook holds nothing but the table of the chart, whose cells are `used`: it can
/// be written again without losing anything.
pub(super) fn holds_only(bytes: &[u8], used: &[Option<Vec<Ref>>]) -> bool {
    let inside = || -> Option<bool> {
        let used: Vec<&Ref> = used.iter().map(Option::as_ref).collect::<Option<Vec<_>>>()?.into_iter().flatten().collect();
        let book = Book::open(bytes)?;
        let sheets = book.sheets()?;
        let [(name, part)] = sheets.as_slice() else { return None };
        let more = ["xl/drawings/", "xl/charts/", "xl/pivot", "xl/vba", "xl/comments", "xl/media/", "xl/externalLinks/", "xl/queryTables/"];
        if more.iter().any(|m| book.has(m)) || used.iter().any(|r| !r.sheet.eq_ignore_ascii_case(name)) {
            return None;
        }
        let rows: HashSet<u32> = used.iter().map(|r| r.row).collect();
        let columns: HashSet<u32> = used.iter().map(|r| r.column).collect();
        let sheet = book.tree(part)?;
        let mut cells = sheet.child("sheetData")?.elements().flat_map(El::elements).filter(|c| !c.children.is_empty());
        // The corner between the names and the categories belongs to the table.
        Some(cells.all(|c| {
            let at = c.attr("r").and_then(address);
            c.child("f").is_none() && at.is_some_and(|(column, row)| rows.contains(&row) && columns.contains(&column))
        }))
    };
    inside() == Some(true)
}

/// A new workbook with `sheet`.
pub(super) fn new(sheet: &Sheet) -> Option<Vec<u8>> {
    const CT: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.";
    const RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
    const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let date = if sheet.date1904 { "<workbookPr date1904=\"1\"/>" } else { "" };
    let parts = [
        (
            TYPES,
            format!(
                "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/{WORKBOOK}\" ContentType=\"{CT}sheet.main+xml\"/><Override PartName=\"/{STYLES}\" ContentType=\"{CT}styles+xml\"/></Types>"
            ),
        ),
        (
            "_rels/.rels",
            format!(
                "<Relationships xmlns=\"{RELS}\"><Relationship Id=\"rId1\" Type=\"{OFFICE}/officeDocument\" Target=\"{WORKBOOK}\"/></Relationships>"
            ),
        ),
        (WORKBOOK, format!("<workbook xmlns=\"{MAIN_NS}\" xmlns:r=\"{OFFICE}\">{date}<bookViews><workbookView/></bookViews><sheets/></workbook>")),
        (
            WORKBOOK_RELS,
            format!("<Relationships xmlns=\"{RELS}\"><Relationship Id=\"rId1\" Type=\"{OFFICE}/styles\" Target=\"styles.xml\"/></Relationships>"),
        ),
        (
            STYLES,
            format!(
                "<styleSheet xmlns=\"{MAIN_NS}\"><fonts count=\"1\"><font><sz val=\"11\"/><name val=\"Calibri\"/><family val=\"2\"/></font></fonts><fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills><borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs><cellXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/></cellXfs><cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>"
            ),
        ),
    ];
    let book = Book { parts: parts.into_iter().map(|(n, t)| (n.to_string(), t.into_bytes())).collect() };
    with_sheet(book, sheet).map(|(bytes, _)| bytes)
}

/// The workbook with one sheet more, shown when it is opened, and that sheet's name.
pub(super) fn add_sheet(bytes: &[u8], sheet: &Sheet) -> Option<(Vec<u8>, String)> {
    with_sheet(Book::open(bytes)?, sheet)
}

fn with_sheet(mut book: Book, sheet: &Sheet) -> Option<(Vec<u8>, String)> {
    let sheets = book.sheets()?;
    let free = |n: &String| !sheets.iter().any(|(name, _)| name.eq_ignore_ascii_case(n));
    let name = std::iter::once(sheet.name.clone()).chain((2..).map(|n| format!("Sheet{n}"))).find(free)?;
    let part = (1..).map(|n| format!("xl/worksheets/sheet{n}.xml")).find(|p| !book.parts.keys().any(|k| k.eq_ignore_ascii_case(p)))?;
    let styles = formats(&mut book, sheet);
    book.parts.insert(part.clone(), sheet_xml(sheet, &styles).into_bytes());

    let mut types = book.tree(TYPES)?;
    types.push(El::new("Override").with_attr("PartName", format!("/{part}")).with_attr("ContentType", SHEET_CT));
    book.set(TYPES, &types);

    let mut rels = book.tree(WORKBOOK_RELS)?;
    let id = (1..).map(|n| format!("rId{n}")).find(|id| !rels.elements().any(|r| r.attr("Id") == Some(id.as_str())))?;
    rels.push(El::new("Relationship").with_attr("Id", &id).with_attr("Type", SHEET_REL).with_attr("Target", part.strip_prefix("xl/")?));
    book.set(WORKBOOK_RELS, &rels);

    let mut workbook = book.tree(WORKBOOK)?;
    let list = workbook.child_mut("sheets")?;
    let number = list.elements().filter_map(|s| s.attr_u32("sheetId")).max().unwrap_or(0) + 1;
    list.push(El::new("sheet").with_attr("name", &name).with_attr("sheetId", number).with_attr("r:id", &id));
    // The prefix of the relationship's name, in a workbook that declares it further in.
    if workbook.attr("xmlns:r").is_none() {
        workbook.set_attr("xmlns:r", "http://schemas.openxmlformats.org/officeDocument/2006/relationships");
    }
    if let Some(view) = workbook.child_mut("bookViews").and_then(|v| v.child_mut("workbookView")) {
        view.set_attr("activeTab", sheets.len());
        view.remove_attr("firstSheet");
    }
    book.set(WORKBOOK, &workbook);
    // Two chosen sheets would be changed together.
    for (_, other) in &sheets {
        let Some(mut tree) = book.tree(other) else { continue };
        let Some(views) = tree.child_mut("sheetViews") else { continue };
        if views.elements_mut().filter_map(|v| v.remove_attr("tabSelected")).count() > 0 {
            book.set(other, &tree);
        }
    }
    Some((book.finish()?, name))
}

/// The styles of the columns of `sheet`, added to the workbook. A column without one has the
/// usual look.
fn formats(book: &mut Book, sheet: &Sheet) -> Vec<usize> {
    let plain = vec![0; sheet.columns.len()];
    let Some(mut styles) = book.tree(STYLES).filter(|s| s.name == "styleSheet" && s.child("cellXfs").is_some()) else { return plain };
    let mut next = styles.find_all("numFmt").filter_map(|f| f.attr_u32("numFmtId")).max().unwrap_or(0).max(163) + 1;
    let mut out = Vec::new();
    for column in &sheet.columns {
        let Some(code) = &column.format else {
            out.push(0);
            continue;
        };
        if styles.child("numFmts").is_none() {
            styles.children.insert(0, Node::El(El::new("numFmts")));
        }
        for (list, item) in [
            ("numFmts", El::new("numFmt").with_attr("numFmtId", next).with_attr("formatCode", code)),
            (
                "cellXfs",
                El::new("xf")
                    .with_attr("numFmtId", next)
                    .with_attr("fontId", 0)
                    .with_attr("fillId", 0)
                    .with_attr("borderId", 0)
                    .with_attr("xfId", 0)
                    .with_attr("applyNumberFormat", 1),
            ),
        ] {
            let Some(list) = styles.child_mut(list) else { return plain };
            list.push(item);
            let count = list.elements().count();
            list.set_attr("count", count);
        }
        out.push(styles.child("cellXfs").map_or(0, |x| x.elements().count().saturating_sub(1)));
        next += 1;
    }
    book.set(STYLES, &styles);
    out
}

fn sheet_xml(sheet: &Sheet, styles: &[usize]) -> String {
    let rows = sheet.columns.iter().map(|c| c.cells.len()).max().unwrap_or(0);
    let mut data = El::new("sheetData");
    let cell = |column: usize, row: usize| El::new("c").with_attr("r", format!("{}{row}", column_name(column)));
    let mut head = El::new("row").with_attr("r", 1);
    for (j, c) in sheet.columns.iter().enumerate().filter(|(_, c)| !c.name.is_empty()) {
        let mut e = cell(j, 1);
        write(&mut e, &Cell::Name(c.name.clone()));
        head.push(e);
    }
    data.push(head);
    for i in 0..rows {
        let mut row = El::new("row").with_attr("r", i + 2);
        for (j, c) in sheet.columns.iter().enumerate() {
            let value = match c.cells.get(i) {
                None | Some(Cell::Number(None)) => continue,
                Some(Cell::Text(t)) if t.is_empty() => continue,
                Some(v) => v,
            };
            let mut e = cell(j, i + 2);
            if let Some(style) = styles.get(j).filter(|s| **s > 0) {
                e.set_attr("s", style);
            }
            write(&mut e, value);
            row.push(e);
        }
        data.push(row);
    }
    let view = El::new("sheetViews").with_child(El::new("sheetView").with_attr("tabSelected", 1).with_attr("workbookViewId", 0));
    let sheet = El::new("worksheet").with_attr("xmlns", MAIN_NS).with_child(view).with_child(data);
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n{}", sheet.to_xml())
}
