//! Charts kept as the file had them, changed in place.
//!
//! A chart that [`crate::chart_xml`] wouldn't write as it is has no
//! [`ChartSpec`](wordcraft_doc::chart::ChartSpec): its part is kept as it was read. Here that
//! part is read for what a person can change about it ([`part_chart`]) and changed in place
//! ([`edit_part`]): what was asked and nothing else, so its fonts, colours, axes and everything
//! this crate knows nothing about stay as the file had them. Its workbook is changed with it
//! ([`book`]), so the program that made the chart still finds the same data.
//!
//! The new bytes go into [`Document::passthrough`] under a new name: a chart that another copy of
//! the object, or Undo, still uses stays as it was.

use std::collections::BTreeMap;
use std::sync::Arc;

use craft_xml::{El, Node};
use wordcraft_doc::Document;
use wordcraft_doc::chart::{ChartType, LegendPos, MAX_CELLS, MAX_POINTS, MAX_SERIES};
use wordcraft_doc::graphic::{Embedded, Graphic, GraphicItem, GraphicKind};
use wordcraft_doc::para::InlineObject;

mod book;
mod data;
mod kind;
mod parts;
mod tree;

#[cfg(test)]
mod tests;

use parts::{Parts, chart_ref};
use tree::{CHART, LABELS, LEGEND, SPACE, TITLE, TYPE, flag, insert, leaf, set_val, val, val_of};

/// What a person can change about a chart kept from a file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartChart {
    /// `None` for a type of chart that [`ChartType`] doesn't have, such as columns with a line.
    pub kind: Option<ChartType>,
    pub categories: Vec<String>,
    /// Each series' name and values.
    pub series: Vec<(String, Vec<Option<f64>>)>,
    pub title: Option<String>,
    pub legend: Option<LegendPos>,
    pub data_labels: bool,
    /// Whether its data fit in a table and can be changed.
    pub editable_data: bool,
    /// Whether its data come from another file. New data leave that file behind.
    pub linked: bool,
}

/// Changes to a chart kept from a file. What is `None` stays as it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartEdit {
    pub kind: Option<ChartType>,
    pub data: Option<PartData>,
    pub title: Option<Option<String>>,
    pub legend: Option<Option<LegendPos>>,
    pub data_labels: Option<bool>,
}

/// New data of a chart.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartData {
    /// Each category, and its place in the chart as it was (`None` for a new one).
    pub categories: Vec<(String, Option<usize>)>,
    pub series: Vec<PartSeries>,
}

/// A series of [`PartData`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartSeries {
    pub name: String,
    pub values: Vec<Option<f64>>,
    /// The series it was, whose look it keeps (`None` for a new one).
    pub from: Option<usize>,
}

/// Why a chart kept from a file can't be changed as asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartError {
    /// The chart is missing, or isn't written as this module reads it.
    Chart,
    /// Its data are of a kind that a table can't hold, or in a workbook that can't be changed.
    Data,
}

impl std::fmt::Display for PartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            PartError::Chart => "this chart can't be edited",
            PartError::Data => "the data of this chart can't be edited",
        })
    }
}

impl std::error::Error for PartError {}

/// What a person can change about the chart kept as `source`. `None` when it isn't a chart that
/// [`edit_part`] can change.
pub fn part_chart(doc: &Document, source: &Embedded) -> Option<PartChart> {
    let parts = Parts::of(doc);
    let part = chart_ref(source)?;
    let space = parts.tree(part)?;
    let chart = space.child("c:chart")?;
    let plot = chart.child("c:plotArea")?;
    let table = data::read(&space);
    let named = table.as_ref().map(|t| (t.series.len(), t.series.first().map(|s| s.name.clone())));
    let (workbook, linked) = parts.workbook(part, &space);
    let editable_data = table.is_some() && space.child("c:pivotSource").is_none() && (linked || workbook.is_none_or(|b| book::readable(b)));
    let (categories, series) = match table {
        Some(t) => (t.categories, t.series.into_iter().map(|s| (s.name, s.values)).collect()),
        None => Default::default(),
    };
    kind::types(plot).next()?;
    Some(PartChart {
        kind: kind::of(plot),
        categories,
        series,
        title: title(chart, named),
        legend: chart.child("c:legend").map(|l| match val_of(l, "c:legendPos") {
            Some("l") => LegendPos::Left,
            Some("t") => LegendPos::Top,
            Some("b") => LegendPos::Bottom,
            _ => LegendPos::Right,
        }),
        data_labels: kind::types(plot).any(shows_values),
        editable_data,
        linked,
    })
}

/// Changes the chart kept as `source`. The object then needs the returned source; the old one
/// keeps the chart as it was.
pub fn edit_part(doc: &mut Document, source: &Embedded, edit: &PartEdit) -> Result<Embedded, PartError> {
    let mut parts = Parts::of(doc);
    let old = chart_ref(source).ok_or(PartError::Chart)?.to_string();
    let mut space = parts.tree(&old).ok_or(PartError::Chart)?;
    let mut rels = parts.rels(&old);
    if let Some(new) = &edit.data {
        data::change(&mut space, &mut parts, &mut rels, &old, new)?;
    }
    let series = data::read(&space).map(|t| (t.series.len(), t.series.first().map(|s| s.name.clone())));
    let chart = space.child_mut("c:chart").ok_or(PartError::Chart)?;
    if let Some(kind) = edit.kind {
        kind::set(chart, kind).ok_or(PartError::Chart)?;
    }
    if let Some(text) = &edit.title
        && title(chart, series) != *text
    {
        set_title(chart, text.as_deref());
    }
    if let Some(pos) = edit.legend {
        set_legend(chart, pos);
    }
    if let Some(on) = edit.data_labels {
        let plot = chart.child_mut("c:plotArea").ok_or(PartError::Chart)?;
        plot.elements_mut().filter(|e| kind::is_type(e)).for_each(|ty| show_values(ty, on));
    }
    let new = parts.add("word/charts/chart", ".xml", document(&space), parts.content_type(&old), &rels);
    let mut next = source.clone();
    for r in next.refs.iter_mut().filter(|r| r.target == old) {
        r.target.clone_from(&new);
    }
    parts.store(doc);
    Ok(next)
}

/// The chart kept as `source`, drawn `w` × `h` points. The reader that drew it when its file was
/// opened draws it, so it looks as it will when the file is opened again.
pub fn part_items(doc: &Document, source: &Embedded, w: f32, h: f32) -> Option<Vec<GraphicItem>> {
    let mut apart = Document::from_text("");
    apart.settings.theme_colors.clone_from(&doc.settings.theme_colors);
    apart.passthrough = Parts::of(doc).reached(source);
    let graphic = Arc::new(Graphic { kind: GraphicKind::Chart, w, h, source: Some(Arc::new(source.clone())), ..Default::default() });
    let object = InlineObject::Graphic { w, h, alt: String::new(), float: Default::default(), graphic };
    let at = apart.start_of(wordcraft_doc::StoryRef::Body);
    apart.insert_object(&at, object, &Default::default()).ok()?;
    let back = crate::read(&crate::write(&apart).ok()?).ok()?;
    back.body.iter().filter_map(|b| b.as_para()).flat_map(|p| p.objects.iter()).find_map(|o| match o {
        InlineObject::Graphic { graphic, .. } => Some(graphic.items.clone()),
        _ => None,
    })
}

fn document(space: &El) -> Vec<u8> {
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n{}", space.to_xml()).into_bytes()
}

/// The text of the chart's title as it shows: its own, or the name of its only series.
fn title(chart: &El, series: Option<(usize, Option<String>)>) -> Option<String> {
    let title = chart.child("c:title")?;
    let Some(tx) = title.child("c:tx") else {
        return series.filter(|(n, _)| *n == 1).and_then(|(_, name)| name);
    };
    let text = match tx.child("c:rich") {
        Some(rich) => {
            let lines: Vec<String> = rich.children("a:p").map(|p| p.find_all("a:t").map(|t| t.text().into_owned()).collect()).collect();
            lines.join(" ")
        }
        None => tx.find("c:v").map(|v| v.text().into_owned()).unwrap_or_default(),
    };
    Some(text)
}

/// Sets the title's text in the look its first letters have, or takes the title away.
fn set_title(chart: &mut El, text: Option<&str>) {
    let Some(text) = text else {
        chart.children.retain(|n| !matches!(n, Node::El(e) if e.name == "c:title"));
        set_val(chart, "c:autoTitleDeleted", "1", CHART);
        return;
    };
    if flag(chart, "c:autoTitleDeleted") {
        set_val(chart, "c:autoTitleDeleted", "0", CHART);
    }
    if chart.child("c:title").is_none() {
        insert(chart, El::new("c:title").with_child(El::new("c:overlay").with_attr("val", "0")), CHART);
    }
    let Some(title) = chart.child_mut("c:title") else { return };
    // The look of a title that had no text of its own is beside it.
    let look = title.child("c:txPr").cloned();
    let rich = title
        .child("c:tx")
        .and_then(|tx| tx.child("c:rich"))
        .cloned()
        .or(look)
        .unwrap_or_else(|| El::new("c:rich").with_child(El::new("a:bodyPr")).with_child(El::new("a:lstStyle")));
    let mut rich = El { name: "c:rich".into(), ..rich };
    let first = rich.child("a:p").cloned().unwrap_or_else(|| El::new("a:p"));
    rich.children.retain(|n| !matches!(n, Node::El(e) if e.name == "a:p"));
    let props = first.child("a:pPr").cloned();
    let run = first.child("a:r").and_then(|r| r.child("a:rPr")).cloned();
    let run = run.or_else(|| {
        let d = props.as_ref()?.child("a:defRPr")?;
        Some(El { name: "a:rPr".into(), ..d.clone() })
    });
    let mut p = El::new("a:p");
    p.children.extend(props.map(Node::El));
    let mut r = El::new("a:r");
    r.children.extend(run.map(Node::El));
    r.push(leaf("a:t", text));
    p.push(r);
    rich.push(p);
    title.children.retain(|n| !matches!(n, Node::El(e) if e.name == "c:tx" || e.name == "c:txPr"));
    insert(title, El::new("c:tx").with_child(rich), TITLE);
}

fn set_legend(chart: &mut El, pos: Option<LegendPos>) {
    let Some(pos) = pos else {
        chart.children.retain(|n| !matches!(n, Node::El(e) if e.name == "c:legend"));
        return;
    };
    if chart.child("c:legend").is_none() {
        insert(chart, El::new("c:legend").with_child(El::new("c:overlay").with_attr("val", "0")), CHART);
    }
    let Some(legend) = chart.child_mut("c:legend") else { return };
    let side = match pos {
        LegendPos::Right => "r",
        LegendPos::Left => "l",
        LegendPos::Top => "t",
        LegendPos::Bottom => "b",
    };
    if val_of(legend, "c:legendPos") != Some(side) {
        // A place given by hand would win over the side.
        legend.children.retain(|n| !matches!(n, Node::El(e) if e.name == "c:layout"));
    }
    set_val(legend, "c:legendPos", side, LEGEND);
}

/// Whether the chart type `ty` writes its values beside some of its points.
fn shows_values(ty: &El) -> bool {
    let on = |e: &El| e.child("c:dLbls").is_some_and(|d| flag(d, "c:showVal") || d.children("c:dLbl").any(|l| flag(l, "c:showVal")));
    on(ty) || ty.children("c:ser").any(on)
}

fn show_values(ty: &mut El, on: bool) {
    let value = if on { "1" } else { "0" };
    let set = |labels: &mut El| {
        if on && labels.child("c:delete").is_some() {
            labels.children.retain(|n| !matches!(n, Node::El(e) if e.name == "c:delete"));
        }
        if labels.child("c:delete").is_some() {
            return;
        }
        for name in ["c:showLegendKey", "c:showVal", "c:showCatName", "c:showSerName", "c:showPercent", "c:showBubbleSize"] {
            if name == "c:showVal" || labels.child(name).is_none() {
                set_val(labels, name, if name == "c:showVal" { value } else { "0" }, LABELS);
            }
        }
        // A point of its own that hides its label keeps hiding it.
        for point in labels.elements_mut().filter(|e| e.name == "c:dLbl" && e.child("c:showVal").is_some()) {
            set_val(point, "c:showVal", value, LABELS);
        }
    };
    if on && ty.child("c:dLbls").is_none() {
        insert(ty, El::new("c:dLbls"), TYPE);
    }
    ty.child_mut("c:dLbls").into_iter().for_each(set);
    for ser in ty.elements_mut().filter(|e| e.name == "c:ser") {
        ser.child_mut("c:dLbls").into_iter().for_each(set);
    }
}
