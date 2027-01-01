//! Insert › Chart and the Chart Design tab: insert a chart, change its type, data, title, legend
//! and data labels.
//!
//! A chart is an inline [`InlineObject::Graphic`] whose graphic keeps its model
//! ([`ChartSpec`]); it is drawn by the same code that draws charts read from files, and saved as
//! a chart part with its data in it (see `wordcraft_docx::chart_xml`). A chart made by another
//! program has no model: the commands change its own part (see `wordcraft_docx::edit_part`), so it
//! keeps all that the model leaves out.

use std::sync::Arc;

use serde_json::{Value, json};
use wordcraft_doc::Pos;
use wordcraft_doc::chart::{ChartAxis, ChartSeries, ChartSpec, ChartType, LegendPos, MAX_POINTS, MAX_SERIES, value_axis};
use wordcraft_doc::graphic::{Graphic, GraphicKind};
use wordcraft_doc::para::{Float, InlineObject};
use wordcraft_doc::props::Rgb;
pub use wordcraft_docx::PartChart;
use wordcraft_docx::{PartData, PartEdit, PartSeries, edit_part, part_chart, part_items};

use super::objects::selected;
use super::{delete_selection, sel_result};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

/// A new chart's size: 15 × 7.5 cm, points.
pub const DEFAULT_W: f32 = 15.0 / 2.54 * 72.0;
pub const DEFAULT_H: f32 = 7.5 / 2.54 * 72.0;

const TYPES: &str = "column|columnStacked|bar|barStacked|line|area|pie|doughnut|scatter";
const DATA: &str = r#"{"categories": [string], "series": [{"name": string, "values": [number|null]}]}"#;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("insert.chart", "Chart", "Insert › Illustrations", insert).params(
            r#"{"type"?: "column|columnStacked|bar|barStacked|line|area|pie|doughnut|scatter", "data"?: {"categories": [string], "series": [{"name": string, "values": [number|null]}]}, "title"?: string, "legend"?: "right|left|top|bottom|none", "dataLabels"?: bool, "width"?: pt, "height"?: pt} (no params: the chart type picker)"#,
        ),
        CommandSpec::new("chart.type", "Change Chart Type", "Chart Design › Type", |s, v| {
            let kind = chart_type(v)?.ok_or_else(|| CmdError::Params(format!("`type` is required: {TYPES}")))?;
            let kept = |_: &PartChart| PartEdit { kind: Some(kind), ..Default::default() };
            edit(s, kept, |c| {
                // A scatter series is drawn as markers without a line; the other types draw it.
                if (c.kind == ChartType::Scatter) != (kind == ChartType::Scatter) {
                    for series in &mut c.series {
                        series.no_line = kind == ChartType::Scatter;
                        if series.no_line && series.markers == Some(false) {
                            series.markers = None;
                        }
                    }
                }
                // Pie and doughnut charts have a plain value axis and the other types a new
                // chart's value axis; an axis left as the old type had it takes the new type's.
                if c.kind.is_round() != kind.is_round() {
                    let (from, to) = if kind.is_round() { (value_axis(), ChartAxis::default()) } else { (ChartAxis::default(), value_axis()) };
                    if c.val_axis == from {
                        c.val_axis = to;
                    }
                }
                c.kind = kind;
                Ok(())
            })
        })
        .params(r#"{"type": "column|columnStacked|bar|barStacked|line|area|pie|doughnut|scatter"}"#)
        .when(has_chart),
        CommandSpec::new("chart.editData", "Edit Data", "Chart Design › Data", |s, v| {
            let d = v.get("data").unwrap_or(v);
            let (cats, series) = (d.get("categories"), d.get("series"));
            if cats.is_none() && series.is_none() {
                return Err(CmdError::Params(format!("`data` is required: {DATA}")));
            }
            let cats = cats.map(categories).transpose()?;
            let series = series.map(series_list).transpose()?;
            let rows = d.get("categoriesFrom").and_then(Value::as_array).map(|a| a.iter().map(place).collect::<Vec<_>>());
            let kept = |c: &PartChart| PartEdit { data: Some(part_data(c, cats.as_deref(), rows.as_deref(), series.as_deref())), ..Default::default() };
            edit(s, kept, |c| {
                if let Some(cats) = &cats {
                    c.categories = cats.clone();
                }
                if let Some(series) = &series {
                    // Each series keeps the formatting of the one it replaces, or of the one it
                    // says it comes from.
                    c.series = series
                        .iter()
                        .enumerate()
                        .map(|(i, SeriesData { name, values, from })| match from.map_or(c.series.get(i), |from| from.and_then(|i| c.series.get(i))) {
                            Some(old) => ChartSeries { name: name.clone(), values: values.clone(), ..old.clone() },
                            None => ChartSeries::new(c.kind, name.clone(), values.clone()),
                        })
                        .collect();
                }
                Ok(())
            })
        })
        .params(r#"{"data": {"categories"?: [string], "series"?: [{"name": string, "values": [number|null], "from"?: n|null}], "categoriesFrom"?: [n|null]}} (from: the series, counted from 0, whose formatting it keeps, null for a new one; the one in its place by default. categoriesFrom: the same for each category)"#)
        .when(has_chart),
        CommandSpec::new("chart.title", "Chart Title", "Chart Design › Chart Layouts › Add Chart Element", |s, v| {
            let text = match v.get("text") {
                Some(Value::String(t)) => Some(Some(t.clone())),
                Some(Value::Null) => Some(None),
                None => None,
                Some(_) => return Err(CmdError::Params("`text`: a string, or null for no title".into())),
            };
            // No text given: switch the title on (placeholder) or off.
            let next = |now: &Option<String>| match &text {
                Some(t) => t.clone(),
                None => now.is_none().then(|| "Chart Title".to_string()),
            };
            edit(
                s,
                |c| PartEdit { title: Some(next(&c.title)), ..Default::default() },
                |c| {
                    c.title = next(&c.title);
                    Ok(())
                },
            )
        })
        .params(r#"{"text"?: string|null} (no text: switch the title on or off)"#)
        .when(has_chart),
        CommandSpec::new("chart.legend", "Legend", "Chart Design › Chart Layouts › Add Chart Element", |s, v| {
            let pos = match p::str(v, "pos").or_else(|| p::str(v, "position")) {
                Some(id) if id.eq_ignore_ascii_case("none") => Some(None),
                Some(id) => Some(Some(LegendPos::from_id(id).ok_or_else(|| CmdError::Params("`pos`: right|left|top|bottom|none".into()))?)),
                None => None,
            };
            let next = |now: Option<LegendPos>| pos.unwrap_or_else(|| now.is_none().then_some(LegendPos::Bottom));
            edit(
                s,
                |c| PartEdit { legend: Some(next(c.legend)), ..Default::default() },
                |c| {
                    c.legend = next(c.legend);
                    Ok(())
                },
            )
        })
        .params(r#"{"pos"?: "right|left|top|bottom|none"} (no pos: switch the legend on or off)"#)
        .when(has_chart),
        CommandSpec::new("chart.dataLabels", "Data Labels", "Chart Design › Chart Layouts › Add Chart Element", |s, v| {
            let on = p::bool(v, "on").or_else(|| p::bool(v, "value"));
            let kept = |c: &PartChart| PartEdit { data_labels: Some(on.unwrap_or(!c.data_labels)), ..Default::default() };
            edit(s, kept, |c| {
                c.data_labels = on.unwrap_or(!c.data_labels);
                // The chart's setting replaces each series' own.
                for series in &mut c.series {
                    series.labels = None;
                }
                Ok(())
            })
        })
        .params(r#"{"on"?: bool} (no value: switch the data labels on or off)"#)
        .when(has_chart),
    ]
}

/// The selected chart's model, when it has one.
pub fn selected_chart(s: &Session) -> Option<Arc<ChartSpec>> {
    match selected(s) {
        Some((_, InlineObject::Graphic { graphic, .. })) => graphic.chart.clone(),
        _ => None,
    }
}

/// What can be changed about the selected chart when another program made it.
pub fn selected_part(s: &Session) -> Option<PartChart> {
    match selected(s) {
        Some((_, InlineObject::Graphic { graphic, .. })) if graphic.chart.is_none() => part_chart(&s.doc, graphic.source.as_deref()?),
        _ => None,
    }
}

/// Whether the commands can change the selected chart, without reading it.
pub fn can_edit(s: &Session) -> bool {
    has_chart(s).is_none()
}

fn has_chart(s: &Session) -> Option<&'static str> {
    let kept = |g: &Graphic| {
        let mut refs = g.source.iter().flat_map(|e| &e.refs);
        g.kind == GraphicKind::Chart && refs.any(|r| !r.external && r.kind.ends_with("/chart") && s.doc.passthrough.contains_key(&r.target))
    };
    match selected(s) {
        Some((_, InlineObject::Graphic { graphic, .. })) if graphic.chart.is_some() || kept(&graphic) => None,
        Some((_, InlineObject::Graphic { graphic, .. })) if graphic.kind == GraphicKind::Chart => {
            Some("this chart was made in another program: WordCraft shows it but can't edit it")
        }
        _ => Some("select a chart first"),
    }
}

/// The graphic for `spec` drawn `w` × `h` points in the theme's colours.
pub fn chart_graphic(spec: ChartSpec, theme: &[Rgb], w: f32, h: f32) -> Graphic {
    let spec = spec.sanitized();
    let items = wordcraft_docx::chart_items(&spec, theme, w, h);
    Graphic { kind: GraphicKind::Chart, items, w, h, source: None, chart: Some(Arc::new(spec)), smart_art: None }
}

/// `type` of the params, if given.
fn chart_type(v: &Value) -> Result<Option<ChartType>, CmdError> {
    match p::str(v, "type") {
        Some(id) => ChartType::from_id(id).map(Some).ok_or_else(|| CmdError::Params(format!("unknown chart type `{id}`: {TYPES}"))),
        None if v.get("type").is_some_and(|t| !t.is_null()) => Err(CmdError::Params(format!("`type`: {TYPES}"))),
        None => Ok(None),
    }
}

fn insert(s: &mut Session, v: &Value) -> CmdResult {
    let kind = chart_type(v)?;
    // No type and no data: Insert › Chart's picker, as the ribbon button does.
    if kind.is_none() && v.get("data").is_none() {
        s.push_ui_request(json!({"open": "insertChart"}));
        return sel_result(s);
    }
    let kind = kind.unwrap_or_default();
    let mut spec = ChartSpec::sample(kind);
    if let Some(d) = v.get("data") {
        spec.categories = d.get("categories").map(categories).transpose()?.unwrap_or_default();
        spec.series =
            d.get("series").map(series_list).transpose()?.unwrap_or_default().into_iter().map(|s| ChartSeries::new(kind, s.name, s.values)).collect();
        if spec.series.is_empty() {
            return Err(CmdError::Params(format!("`data.series` needs at least one series: {DATA}")));
        }
    }
    spec.title = p::str(v, "title").map(str::to_string);
    match p::str(v, "legend") {
        Some(id) if id.eq_ignore_ascii_case("none") => spec.legend = None,
        Some(id) => spec.legend = Some(LegendPos::from_id(id).ok_or_else(|| CmdError::Params("`legend`: right|left|top|bottom|none".into()))?),
        None => {}
    }
    spec.data_labels = p::bool(v, "dataLabels").unwrap_or(false);
    // Fitted to the text width, as Word sizes a new chart.
    let max_w = s.doc.sections().first().map(|(_, sp)| sp.text_width()).unwrap_or(468.0).max(36.0);
    let w = p::f32(v, "width").unwrap_or(DEFAULT_W).clamp(36.0, 2000.0).min(max_w);
    let h = p::f32(v, "height").unwrap_or(DEFAULT_H).clamp(36.0, 2000.0);
    let graphic = chart_graphic(spec, &s.doc.settings.theme_colors, w, h);
    let out = json!({"chart": graphic.chart.as_deref(), "width": w, "height": h});
    let props = s.typing_props();
    let at = delete_selection(s)?;
    let obj = InlineObject::Graphic { w, h, alt: String::new(), float: Float::default(), graphic: Arc::new(graphic) };
    let end = s.doc.insert_object(&at, obj, &props)?;
    s.sel = Selection { anchor: at, focus: end };
    Ok(out)
}

/// Change the selected chart's model with `f`, or its own part with `kept` when it has none, then
/// draw it again at its size.
fn edit(s: &mut Session, kept: impl Fn(&PartChart) -> PartEdit, f: impl Fn(&mut ChartSpec) -> Result<(), CmdError>) -> CmdResult {
    let (pos, obj) = selected(s).ok_or_else(|| CmdError::Disabled("select a chart first".into()))?;
    let InlineObject::Graphic { w, h, graphic, .. } = obj else { return Err(CmdError::Disabled("select a chart first".into())) };
    let next = match graphic.chart.as_deref().cloned() {
        Some(mut spec) => {
            f(&mut spec)?;
            chart_graphic(spec, &s.doc.settings.theme_colors, w, h)
        }
        None => {
            let closed = || CmdError::Disabled("this chart can't be edited".into());
            let source = graphic.source.as_deref().ok_or_else(closed)?;
            let now = part_chart(&s.doc, source).ok_or_else(closed)?;
            let source = edit_part(&mut s.doc, source, &kept(&now)).map_err(|e| CmdError::Failed(e.to_string()))?;
            let items = part_items(&s.doc, &source, w, h).ok_or_else(closed)?;
            Graphic { items, w, h, source: Some(Arc::new(source)), ..(*graphic).clone() }
        }
    };
    let next = Arc::new(next);
    let out = json!({"chart": next.chart.as_deref()});
    let para = s.doc.para_mut(pos.story, &pos.path)?;
    if let Some(InlineObject::Graphic { graphic, .. }) = para.object_at_mut(pos.off) {
        *graphic = next;
    }
    para.touch();
    Ok(out)
}

/// A chart drawn `w` × `h` points at `scale` pixels per point, on nothing.
pub fn chart_image(doc: &wordcraft_doc::Document, graphic: &Graphic, w: f32, h: f32, scale: f32) -> wordcraft_render::Rendered {
    let area = wordcraft_geom::Rect::new(0.0, 0.0, w, h);
    let items = wordcraft_layout::display::graphic_draws(doc, graphic, area, 1.0);
    wordcraft_render::render_items(doc, &items, area, scale, &Default::default())
}

/// Draw the chart of `o` again at its current size (after a resize, or when it opens), if it
/// has a model. It keeps the chart as read (its `source`): the chart itself is unchanged, and
/// saving writes that back with the look WordCraft doesn't model.
pub fn redraw(o: &mut InlineObject, theme: &[Rgb]) {
    if let InlineObject::Graphic { w, h, graphic, .. } = o
        && let Some(spec) = graphic.chart.as_deref()
    {
        let source = graphic.source.clone();
        *graphic = Arc::new(Graphic { source, ..chart_graphic(spec.clone(), theme, *w, *h) });
    }
}

/// Draw the chart at `pos` again at its size when it has no model (see [`redraw`]): its letters
/// keep theirs.
pub(super) fn refit(s: &mut Session, pos: &Pos) {
    let object = s.doc.para_at(pos).and_then(|p| p.object_at(pos.off)).cloned();
    let Some(InlineObject::Graphic { w, h, graphic, .. }) = object else { return };
    if graphic.kind != GraphicKind::Chart || graphic.chart.is_some() || (graphic.w, graphic.h) == (w, h) {
        return;
    }
    let Some(items) = graphic.source.as_deref().and_then(|source| part_items(&s.doc, source, w, h)) else { return };
    let Ok(para) = s.doc.para_mut(pos.story, &pos.path) else { return };
    if let Some(InlineObject::Graphic { graphic, .. }) = para.object_at_mut(pos.off) {
        *graphic = Arc::new(Graphic { items, w, h, ..(**graphic).clone() });
    }
    para.touch();
}

/// The data of `now` with the categories and series given in their place. `rows` says where each
/// category was.
fn part_data(now: &PartChart, cats: Option<&[String]>, rows: Option<&[Option<usize>]>, series: Option<&[SeriesData]>) -> PartData {
    let old = now.categories.len();
    let from = |i: usize| rows.map_or(Some(i), |r| r.get(i).copied().flatten()).filter(|i| *i < old);
    // A text in the file can have spaces and line breaks that a command doesn't take: they aren't
    // a change.
    let text = |new: &String, old: Option<&String>| old.filter(|o| wordcraft_doc::chart::clean_text(o) == *new).unwrap_or(new).clone();
    let category = |(i, t): (usize, &String)| (text(t, from(i).and_then(|f| now.categories.get(f))), from(i));
    let mut categories: Vec<_> = cats.unwrap_or(&now.categories).iter().enumerate().map(category).collect();
    let series: Vec<PartSeries> = match series {
        Some(s) => {
            let was = |j: usize, s: &SeriesData| s.from.unwrap_or(Some(j)).filter(|j| *j < now.series.len());
            s.iter()
                .enumerate()
                .map(|(j, s)| {
                    let from = was(j, s);
                    let name = text(&s.name, from.and_then(|f| now.series.get(f)).map(|(name, _)| name));
                    PartSeries { name, values: s.values.clone(), from }
                })
                .collect()
        }
        None => now
            .series
            .iter()
            .enumerate()
            .map(|(j, (name, values))| PartSeries { name: name.clone(), values: values.clone(), from: Some(j) })
            .collect(),
    };
    // Values without a category have room too.
    for i in categories.len()..series.iter().map(|s| s.values.len()).max().unwrap_or(0).min(MAX_POINTS) {
        categories.push((String::new(), from(i)));
    }
    PartData { categories, series }
}

/// A place counted from 0, or none.
fn place(v: &Value) -> Option<usize> {
    v.as_u64().and_then(|i| usize::try_from(i).ok())
}

/// Category labels from JSON: strings, or numbers written as text.
fn categories(v: &Value) -> Result<Vec<String>, CmdError> {
    let a = v.as_array().ok_or_else(|| CmdError::Params("`categories`: an array of strings".into()))?;
    Ok(a.iter().take(MAX_POINTS).map(cell_text).collect())
}

fn cell_text(v: &Value) -> String {
    match v {
        Value::String(t) => wordcraft_doc::chart::clean_text(t),
        Value::Null => String::new(),
        other => wordcraft_doc::chart::clean_text(&other.to_string()),
    }
}

/// A series as the commands take it.
struct SeriesData {
    name: String,
    values: Vec<Option<f64>>,
    /// The series it was: `None` when it isn't said, `Some(None)` for a new one.
    from: Option<Option<usize>>,
}

/// Series names and values from JSON: `[{"name", "values": [number|null|numeric string]}]`.
fn series_list(v: &Value) -> Result<Vec<SeriesData>, CmdError> {
    let a = v.as_array().ok_or_else(|| CmdError::Params(format!("`series`: {DATA}")))?;
    a.iter()
        .take(MAX_SERIES)
        .map(|s| {
            let name = s.get("name").map(cell_text).unwrap_or_default();
            let values = match s.get("values") {
                Some(Value::Array(vals)) => vals.iter().take(MAX_POINTS).map(number).collect(),
                None | Some(Value::Null) => Vec::new(),
                Some(_) => return Err(CmdError::Params("`values`: an array of numbers (null for none)".into())),
            };
            let from = s.get("from").map(place);
            Ok(SeriesData { name, values, from })
        })
        .collect()
}

/// A value: a number, or text that reads as one; anything else (or not finite) is no value.
fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(t) => t.trim().parse::<f64>().ok(),
        _ => None,
    }
    .filter(|x| x.is_finite())
}
