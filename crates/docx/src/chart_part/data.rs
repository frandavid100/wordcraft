//! The data of a chart part as a table: reading them, and putting other data in their place.

use super::book::{self, Cell, Ref};
use super::parts::Rel;
use super::tree::{SERIES, remove};
use super::*;

/// The data of a chart as a table.
#[derive(Clone, Debug, Default)]
pub(super) struct Table {
    pub categories: Vec<String>,
    pub series: Vec<Series>,
}

#[derive(Clone, Debug)]
pub(super) struct Series {
    pub name: String,
    pub values: Vec<Option<f64>>,
}

fn is_ser(e: &El) -> bool {
    e.name == "c:ser"
}

/// Every series of the chart types of `space`, in order.
fn all_series(space: &El) -> Vec<&El> {
    let plot = space.child("c:chart").and_then(|c| c.child("c:plotArea"));
    plot.into_iter().flat_map(kind::types).flat_map(|t| t.children("c:ser")).collect()
}

/// A scatter chart's series have their categories and values under other names.
fn categories_of(ser: &El) -> Option<&El> {
    ser.child("c:cat").or_else(|| ser.child("c:xVal"))
}

fn values_of(ser: &El) -> Option<&El> {
    ser.child("c:val").or_else(|| ser.child("c:yVal"))
}

/// The data of `space`. `None` when they don't fit in a table: categories of several levels,
/// other categories in each series, sizes of bubbles, or too many.
pub(super) fn read(space: &El) -> Option<Table> {
    let sers = all_series(space);
    let odd = |s: &&El| s.child("c:bubbleSize").is_some() || s.find("c:multiLvlStrRef").is_some();
    if sers.is_empty() || sers.len() > MAX_SERIES || sers.iter().any(odd) {
        return None;
    }
    let date1904 = flag(space, "c:date1904");
    let mut categories: Option<Vec<String>> = None;
    for c in sers.iter().filter_map(|s| categories_of(s)) {
        let texts = points(c).map(|p| p.iter().map(|t| shown(c, t.as_deref(), date1904)).collect::<Vec<_>>())?;
        match &categories {
            None => categories = Some(texts),
            Some(first) if *first == texts => {}
            Some(_) => return None,
        }
    }
    let mut categories = categories.unwrap_or_default();
    let mut series = Vec::new();
    for s in &sers {
        let values = match values_of(s) {
            Some(v) => points(v)?.iter().map(|t| t.as_ref()?.trim().parse::<f64>().ok().filter(|v| v.is_finite())).collect(),
            None => Vec::new(),
        };
        let name = s.child("c:tx").and_then(|t| t.find("c:v")).map(|v| v.text().into_owned()).unwrap_or_default();
        series.push(Series { name, values });
    }
    let n = series.iter().map(|s| s.values.len()).max().unwrap_or(0).max(categories.len());
    if n > MAX_POINTS || n * series.len() > MAX_CELLS {
        return None;
    }
    categories.resize(n, String::new());
    series.iter_mut().for_each(|s| s.values.resize(n, None));
    Some(Table { categories, series })
}

/// The element that holds the points of a reference or of literal data.
fn cache(e: &El) -> Option<&El> {
    let inner = e.elements().next()?;
    match inner.name.as_str() {
        "c:strRef" => inner.child("c:strCache"),
        "c:numRef" => inner.child("c:numCache"),
        "c:strLit" | "c:numLit" => Some(inner),
        _ => None,
    }
}

/// The texts of `e`'s points by index. `None` when they can't be read.
fn points(e: &El) -> Option<Vec<Option<String>>> {
    let Some(cache) = cache(e) else {
        // A reference whose data were never read has none.
        return e.elements().next().is_none_or(|i| i.name.ends_with("Ref")).then(Vec::new);
    };
    let n = cache.child("c:ptCount").and_then(|c| c.attr("val")).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
    if n > MAX_POINTS {
        return None;
    }
    let mut out = vec![None; n];
    for p in cache.children("c:pt") {
        let at = p.attr("idx").and_then(|i| i.parse::<usize>().ok());
        if let Some(slot) = at.and_then(|i| out.get_mut(i)) {
            *slot = Some(p.child("c:v").map(|v| v.text().into_owned()).unwrap_or_default());
        }
    }
    Some(out)
}

/// A category as the table shows it: a date as `2027-01-31`, anything else as it is.
fn shown(e: &El, text: Option<&str>, date1904: bool) -> String {
    let text = text.unwrap_or_default();
    let date = dated(e).then(|| text.parse::<f64>().ok()).flatten().and_then(|v| day(v, date1904));
    date.map_or_else(|| text.to_string(), |d| d.format("%Y-%m-%d").to_string())
}

/// Whether `e` holds dates: numbers in a format with years or days.
fn dated(e: &El) -> bool {
    let code = cache(e).and_then(|c| c.child("c:formatCode")).map(|f| f.text().to_ascii_lowercase()).unwrap_or_default();
    let (mut quoted, mut bracket) = (false, false);
    let plain: String = code
        .chars()
        .filter(|c| {
            match c {
                '"' => quoted = !quoted,
                '[' => bracket = true,
                ']' => bracket = false,
                _ => return !quoted && !bracket,
            }
            false
        })
        .collect();
    plain != "general" && !plain.contains(['0', '#', '?', 'h', 's']) && plain.contains(['y', 'd', 'm'])
}

/// Day 0 of the workbook's calendar. Serial numbers before March 1900 are a day off in the
/// 1900 one, which has a 29 February that never was.
fn epoch(date1904: bool) -> Option<chrono::NaiveDate> {
    if date1904 { chrono::NaiveDate::from_ymd_opt(1904, 1, 1) } else { chrono::NaiveDate::from_ymd_opt(1899, 12, 30) }
}

fn day(serial: f64, date1904: bool) -> Option<chrono::NaiveDate> {
    let whole = serial.fract() == 0.0 && (61.0..2_958_466.0).contains(&serial);
    whole.then(|| epoch(date1904)?.checked_add_days(chrono::Days::new(serial as u64))).flatten()
}

/// What a category is stored as in numeric data: a number, or a date as [`shown`] writes it.
fn stored(text: &str, dates: bool, date1904: bool) -> Option<String> {
    if dates && let Ok(d) = chrono::NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d") {
        return Some((d - epoch(date1904)?).num_days().to_string());
    }
    text.trim().parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| v.to_string())
}

/// Puts `new` in the place of the data of `space`, and in its workbook.
pub(super) fn change(space: &mut El, parts: &mut Parts, rels: &mut Vec<Rel>, part: &str, new: &PartData) -> Result<(), PartError> {
    let old = read(space).filter(|_| space.child("c:pivotSource").is_none()).ok_or(PartError::Data)?;
    let n = new.categories.len();
    if new.series.is_empty() || new.series.len() > MAX_SERIES || n > MAX_POINTS || n * new.series.len() > MAX_CELLS {
        return Err(PartError::Data);
    }
    let (workbook, linked) = parts.workbook(part, space);
    let workbook = workbook.map(<[u8]>::to_vec);
    if workbook.as_ref().is_some_and(|b| !book::readable(b)) {
        return Err(PartError::Data);
    }
    let same_rows = n == old.categories.len() && new.categories.iter().enumerate().all(|(i, (_, from))| *from == Some(i));
    let same_series = new.series.len() == old.series.len() && new.series.iter().enumerate().all(|(j, s)| s.from == Some(j));
    // The cells that hold what changed, when the data keep their shape and each has one.
    let cells = (same_rows && same_series && !linked).then(|| changed_cells(space, &old, new)).flatten();
    if !same_series {
        series_changed(space, new)?;
    }
    if !same_rows {
        rows_moved(space, new);
    }
    fill(space, &old, new);
    if let (Some(bytes), Some(cells)) = (&workbook, cells)
        && let Some(bytes) = book::set_cells(bytes, &cells)
    {
        parts.set_workbook(space, rels, bytes);
        return Ok(());
    }
    // The whole table goes into cells of its own.
    let date1904 = flag(space, "c:date1904");
    let sheet = sheet_of(space, new, date1904);
    let used = references(space);
    let (bytes, name) = match workbook.filter(|b| !book::holds_only(b, &used)) {
        Some(bytes) => book::add_sheet(&bytes, &sheet).ok_or(PartError::Data)?,
        None => (book::new(&sheet).ok_or(PartError::Data)?, sheet.name.clone()),
    };
    refer(space, &name, n);
    parts.set_workbook(space, rels, bytes);
    Ok(())
}

/// Changes the elements `c:ser` to the series of `new`: those left out go, new ones take the
/// look of the one before them.
fn series_changed(space: &mut El, new: &PartData) -> Result<(), PartError> {
    let old: Vec<El> = all_series(space).into_iter().cloned().collect();
    let number = |s: &El, name: &str| val_of(s, name).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
    let mut idx = old.iter().map(|s| number(s, "c:idx")).max().unwrap_or(0);
    let plot = space.child_mut("c:chart").and_then(|c| c.child_mut("c:plotArea")).ok_or(PartError::Chart)?;
    // Which chart type each series was in.
    let homes: Vec<usize> = kind::types(plot).enumerate().flat_map(|(t, ty)| ty.children("c:ser").map(move |_| t)).collect();
    let mut made: Vec<(usize, El)> = Vec::new();
    let mut last = 0;
    for (order, s) in new.series.iter().enumerate() {
        let (at, mut ser) = match s.from.and_then(|f| Some((f, old.get(f)?.clone()))) {
            Some(kept) => kept,
            None => {
                idx += 1;
                (last, like(old.get(last).ok_or(PartError::Data)?, idx))
            }
        };
        last = at;
        set_val(&mut ser, "c:order", &order.to_string(), SERIES);
        made.push((homes.get(at).copied().unwrap_or(0), ser));
    }
    for (t, ty) in plot.elements_mut().filter(|e| kind::is_type(e)).enumerate() {
        ty.children.retain(|n| !matches!(n, Node::El(e) if is_ser(e)));
        made.iter().filter(|(home, _)| *home == t).for_each(|(_, ser)| insert(ty, ser.clone(), TYPE));
    }
    // A chart type without series would be an empty chart beside the others.
    let filled = kind::types(plot).any(|t| t.child("c:ser").is_some());
    plot.children.retain(|n| !matches!(n, Node::El(e) if filled && kind::is_type(e) && e.child("c:ser").is_none()));
    let places: Vec<Option<usize>> = new.series.iter().map(|s| s.from).collect();
    if !kind::types(plot).any(kind::is_round) {
        legend_entries(space, &places);
    }
    Ok(())
}

/// A new series that looks like `ser`, in the colour that its own number has.
fn like(ser: &El, idx: u32) -> El {
    let mut new = ser.clone();
    remove(&mut new, &["c:tx", "c:dPt", "c:explosion", "c:trendline", "c:errBars", "c:extLst"]);
    set_val(&mut new, "c:idx", &idx.to_string(), SERIES);
    if let Some(l) = new.child_mut("c:dLbls") {
        remove(l, &["c:dLbl", "c:extLst"]);
    }
    for name in ["c:spPr", "c:marker"] {
        let Some(look) = new.child_mut(name) else { continue };
        let own = look.find("a:srgbClr").is_some() || look.find("a:blip").is_some();
        if own {
            // A colour chosen for that series. Without it, each takes its own of the theme.
            if name == "c:spPr" { remove(&mut new, &[name]) } else { remove(look, &["c:spPr"]) }
        } else {
            accent(look, idx % 6 + 1);
        }
    }
    new
}

/// Makes the theme accents in `e` accent `n`.
fn accent(e: &mut El, n: u32) {
    if e.name == "a:schemeClr" && e.attr("val").is_some_and(|v| v.starts_with("accent")) {
        e.set_attr("val", format!("accent{n}"));
    }
    e.elements_mut().for_each(|c| accent(c, n));
}

/// Moves what is set for single points to the rows where their categories are now.
fn rows_moved(space: &mut El, new: &PartData) {
    let places: Vec<Option<usize>> = new.categories.iter().map(|(_, from)| *from).collect();
    let Some(plot) = space.child_mut("c:chart").and_then(|c| c.child_mut("c:plotArea")) else { return };
    for ty in plot.elements_mut().filter(|e| kind::is_type(e)) {
        for ser in ty.elements_mut().filter(|e| is_ser(e)) {
            moved(ser, "c:dPt", &places);
            if let Some(l) = ser.child_mut("c:dLbls") {
                moved(l, "c:dLbl", &places);
            }
        }
    }
    let round = kind::types(plot).any(kind::is_round);
    if round {
        legend_entries(space, &places);
    }
}

fn legend_entries(space: &mut El, places: &[Option<usize>]) {
    if let Some(l) = space.child_mut("c:chart").and_then(|c| c.child_mut("c:legend")) {
        moved(l, "c:legendEntry", places);
    }
}

/// Gives the children `name` of `e`, which are about the item their `c:idx` says, the place where
/// that item is now. Those of an item that is gone go.
fn moved(e: &mut El, name: &str, places: &[Option<usize>]) {
    let now = |c: &El| {
        let was = val_of(c, "c:idx")?.parse::<usize>().ok()?;
        places.iter().position(|p| *p == Some(was))
    };
    e.children.retain(|n| !matches!(n, Node::El(c) if c.name == name && now(c).is_none()));
    for c in e.elements_mut().filter(|c| c.name == name) {
        if let Some(at) = now(c)
            && let Some(idx) = c.child_mut("c:idx")
        {
            idx.set_attr("val", at);
        }
    }
}

/// Writes the names, categories and values of `new` into the series, which are in its order.
fn fill(space: &mut El, old: &Table, new: &PartData) {
    let date1904 = flag(space, "c:date1904");
    let texts: Vec<&str> = new.categories.iter().map(|(t, _)| t.as_str()).collect();
    let same = |i: usize| new.categories.get(i).and_then(|(t, from)| from.filter(|f| old.categories.get(*f) == Some(t)));
    let Some(plot) = space.child_mut("c:chart").and_then(|c| c.child_mut("c:plotArea")) else { return };
    let scatter = kind::types(plot).any(|t| t.name == "c:scatterChart");
    let sers = plot.elements_mut().filter(|e| kind::is_type(e)).flat_map(|t| t.elements_mut().filter(|e| is_ser(e)));
    for (ser, s) in sers.zip(&new.series) {
        let before = s.from.and_then(|f| old.series.get(f));
        if before.is_none_or(|b| b.name != s.name) {
            set_name(ser, &s.name);
        }
        let (cat, values) = if scatter { ("c:xVal", "c:yVal") } else { ("c:cat", "c:val") };
        if ser.child(cat).is_none() && texts.iter().any(|t| !t.is_empty()) {
            insert(ser, El::new(cat).with_child(El::new("c:strLit")), SERIES);
        }
        if let Some(c) = ser.child_mut(cat) {
            let dates = dated(c);
            let numbers: Option<Vec<Option<String>>> =
                texts.iter().map(|t| if t.is_empty() { Some(None) } else { stored(t, dates, date1904).map(Some) }).collect();
            let numeric = c.elements().next().is_some_and(|i| i.name.starts_with("c:num")) || scatter;
            match numbers.filter(|_| numeric) {
                Some(n) => set_points(c, true, &n, same),
                None => set_points(c, false, &texts.iter().map(|t| (!t.is_empty()).then(|| t.to_string())).collect::<Vec<_>>(), same),
            }
        }
        if ser.child(values).is_none() {
            insert(ser, El::new(values).with_child(El::new("c:numLit")), SERIES);
        }
        if let Some(v) = ser.child_mut(values) {
            let kept = |i: usize| {
                let from = new.categories.get(i)?.1?;
                before.filter(|b| b.values.get(from) == s.values.get(i)).map(|_| from)
            };
            let mut numbers: Vec<Option<String>> = s.values.iter().map(|v| v.filter(|v| v.is_finite()).map(|v| v.to_string())).collect();
            numbers.resize(texts.len(), None);
            set_points(v, true, &numbers, kept);
        }
    }
}

fn set_name(ser: &mut El, name: &str) {
    if name.is_empty() {
        remove(ser, &["c:tx"]);
        return;
    }
    let point = || El::new("c:pt").with_attr("idx", "0").with_child(leaf("c:v", name));
    let cache = || El::new("c:strCache").with_child(El::new("c:ptCount").with_attr("val", "1")).with_child(point());
    match ser.child_mut("c:tx").and_then(|t| t.child_mut("c:strRef")) {
        Some(r) => {
            remove(r, &["c:strCache"]);
            insert(r, cache(), &["c:f", "c:strCache", "c:extLst"]);
        }
        None => {
            remove(ser, &["c:tx"]);
            insert(ser, El::new("c:tx").with_child(leaf("c:v", name)), SERIES);
        }
    }
}

/// Makes `texts` the points of `e`. `kept` gives the place a point had when it hasn't changed: it
/// stays as it was written, with a format of its own.
fn set_points(e: &mut El, numeric: bool, texts: &[Option<String>], kept: impl Fn(usize) -> Option<usize>) {
    let old = cache(e).cloned().unwrap_or_default();
    let was = |i: usize| {
        let at = kept(i)?.to_string();
        old.children("c:pt").find(|p| p.attr("idx") == Some(at.as_str())).cloned()
    };
    let formula = e.elements().next().and_then(|i| i.child("c:f")).cloned();
    let (reference, name, literal) = if numeric { ("c:numRef", "c:numCache", "c:numLit") } else { ("c:strRef", "c:strCache", "c:strLit") };
    let mut points = El::new(if formula.is_some() { name } else { literal });
    if numeric {
        points.push(old.child("c:formatCode").cloned().unwrap_or_else(|| leaf("c:formatCode", "General")));
    }
    points.push(El::new("c:ptCount").with_attr("val", texts.len()));
    // Points of text and of numbers are written alike, so an unchanged one serves both.
    for (i, text) in texts.iter().enumerate() {
        let mut point = match (text, was(i).filter(|_| old.name.contains("num") == numeric)) {
            (Some(_), Some(p)) => p,
            (Some(t), None) => El::new("c:pt").with_attr("idx", i).with_child(leaf("c:v", t)),
            (None, _) => continue,
        };
        point.set_attr("idx", i);
        points.push(point);
    }
    let inner = match formula {
        Some(f) => El::new(reference).with_child(f).with_child(points),
        None => points,
    };
    e.children = vec![Node::El(inner)];
}

/// The formula of a name, categories or values.
fn formula(e: &El) -> Option<String> {
    e.elements().next().and_then(|i| i.child("c:f")).map(|f| f.text().into_owned())
}

/// The cells of the workbook that hold what `new` changes. `None` when one of them can't be told.
fn changed_cells(space: &El, old: &Table, new: &PartData) -> Option<Vec<(Ref, Cell)>> {
    let date1904 = flag(space, "c:date1904");
    let n = old.categories.len();
    let place = |e: &El, i: usize| {
        let cells = book::cells(&formula(e)?, n)?;
        // Hidden rows aren't in the chart, so the places wouldn't be the same.
        (cells.len() == points(e)?.len()).then(|| cells.get(i).cloned()).flatten()
    };
    let mut out: Vec<(Ref, Cell)> = Vec::new();
    for ((ser, s), before) in all_series(space).into_iter().zip(&new.series).zip(&old.series) {
        if s.name != before.name {
            let at = book::cells(&formula(ser.child("c:tx")?)?, 1)?;
            out.push((at.into_iter().next()?, Cell::Name(s.name.clone())));
        }
        for (i, ((text, _), was)) in new.categories.iter().zip(&old.categories).enumerate() {
            let Some(c) = categories_of(ser) else { break };
            if text != was {
                let number = stored(text, dated(c), date1904).filter(|_| c.child("c:numRef").is_some());
                let cell = number.and_then(|t| t.parse().ok()).map_or_else(|| Cell::Text(text.clone()), |v| Cell::Number(Some(v)));
                out.push((place(c, i)?, cell));
            }
        }
        for (i, was) in before.values.iter().enumerate() {
            let value = s.values.get(i).copied().flatten();
            if value != *was {
                out.push((place(values_of(ser)?, i)?, Cell::Number(value)));
            }
        }
    }
    out.dedup();
    Some(out)
}

/// Every cell the chart refers to. `None` in it is a reference that can't be told.
fn references(space: &El) -> Vec<Option<Vec<Ref>>> {
    let all = all_series(space).into_iter().flat_map(|s| [s.child("c:tx"), categories_of(s), values_of(s)]).flatten();
    all.filter_map(formula).map(|f| book::cells(&f, MAX_POINTS)).collect()
}

/// The data of `new` as the sheet of a workbook, in the formats the chart gives them.
fn sheet_of(space: &El, new: &PartData, date1904: bool) -> book::Sheet {
    let sers = all_series(space);
    let code = |e: Option<&El>| e.and_then(cache).and_then(|c| c.child("c:formatCode")).map(|f| f.text().into_owned()).filter(|f| f != "General");
    let cats = sers.iter().find_map(|s| categories_of(s));
    let numeric = cats.and_then(cache).is_some_and(|c| c.name.starts_with("c:num"));
    let dates = cats.is_some_and(dated);
    let first = new.categories.iter().map(|(t, _)| {
        let number = stored(t, dates, date1904).filter(|_| numeric).and_then(|t| t.parse().ok());
        number.map_or_else(|| Cell::Text(t.clone()), |v| Cell::Number(Some(v)))
    });
    let mut columns = vec![book::Column { name: String::new(), cells: first.collect(), format: code(cats) }];
    for (s, e) in new.series.iter().zip(&sers) {
        let cells = s.values.iter().map(|v| Cell::Number(*v)).collect();
        columns.push(book::Column { name: s.name.clone(), cells, format: code(values_of(e)) });
    }
    book::Sheet { name: "Sheet1".into(), columns, date1904 }
}

/// Makes the chart refer to the table in `sheet`: the names of the series in row 1 and the
/// categories in column A.
fn refer(space: &mut El, sheet: &str, n: usize) {
    let sheet = book::quoted(sheet);
    let last = n.max(1) + 1;
    let Some(plot) = space.child_mut("c:chart").and_then(|c| c.child_mut("c:plotArea")) else { return };
    let sers = plot.elements_mut().filter(|e| kind::is_type(e)).flat_map(|t| t.elements_mut().filter(|e| is_ser(e)));
    for (j, ser) in sers.enumerate() {
        let column = book::column_name(j + 1);
        for (name, f) in [
            ("c:tx", format!("{sheet}!${column}$1")),
            ("c:cat", format!("{sheet}!$A$2:$A${last}")),
            ("c:xVal", format!("{sheet}!$A$2:$A${last}")),
            ("c:val", format!("{sheet}!${column}$2:${column}${last}")),
            ("c:yVal", format!("{sheet}!${column}$2:${column}${last}")),
        ] {
            if let Some(e) = ser.child_mut(name) {
                set_formula(e, &f);
            }
        }
    }
}

/// Makes `e` a reference to `f`, whatever it was.
fn set_formula(e: &mut El, f: &str) {
    let Some(Node::El(mut inner)) = e.children.drain(..).find(|n| matches!(n, Node::El(_))) else { return };
    let (reference, cache) = match inner.name.as_str() {
        "c:numLit" => ("c:numRef", Some("c:numCache")),
        "c:strLit" => ("c:strRef", Some("c:strCache")),
        "c:v" => {
            // A name written in the chart itself.
            let point = El::new("c:pt").with_attr("idx", "0").with_child(inner);
            let cache = El::new("c:strCache").with_child(El::new("c:ptCount").with_attr("val", "1")).with_child(point);
            e.push(El::new("c:strRef").with_child(leaf("c:f", f)).with_child(cache));
            return;
        }
        _ => ("", None),
    };
    match cache {
        Some(name) => {
            inner.name = name.into();
            e.push(El::new(reference).with_child(leaf("c:f", f)).with_child(inner));
        }
        None => {
            remove(&mut inner, &["c:f"]);
            insert(&mut inner, leaf("c:f", f), &["c:f", "c:strCache", "c:numCache", "c:extLst"]);
            e.push(inner);
        }
    }
}
