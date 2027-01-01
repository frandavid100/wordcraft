//! The type of a chart part, and turning it into another.

use super::tree::{SERIES, remove};
use super::*;

/// Whether `e`, in a plot area, is a chart type.
pub(super) fn is_type(e: &El) -> bool {
    e.name.starts_with("c:") && e.name.ends_with("Chart")
}

/// The chart types of a plot area.
pub(super) fn types(plot: &El) -> impl Iterator<Item = &El> {
    plot.elements().filter(|e| is_type(e))
}

/// Whether the chart type shows a single series, a colour for each point.
pub(super) fn is_round(ty: &El) -> bool {
    matches!(ty.name.as_str(), "c:pieChart" | "c:pie3DChart" | "c:doughnutChart" | "c:ofPieChart")
}

/// The type of the chart in `plot`, when [`ChartType`] has it.
pub(super) fn of(plot: &El) -> Option<ChartType> {
    let mut all = types(plot);
    let ty = all.next().filter(|_| all.next().is_none())?;
    let stacked = match val_of(ty, "c:grouping") {
        Some("stacked") => true,
        Some("percentStacked") => return None,
        _ => false,
    };
    let bar = val_of(ty, "c:barDir") == Some("bar");
    Some(match ty.name.as_str() {
        "c:barChart" => match (bar, stacked) {
            (true, true) => ChartType::BarStacked,
            (true, false) => ChartType::Bar,
            (false, true) => ChartType::ColumnStacked,
            (false, false) => ChartType::Column,
        },
        "c:lineChart" if !stacked => ChartType::Line,
        "c:areaChart" if !stacked => ChartType::Area,
        "c:pieChart" => ChartType::Pie,
        "c:doughnutChart" => ChartType::Doughnut,
        "c:scatterChart" => ChartType::Scatter,
        _ => return None,
    })
}

/// How the points of a chart type are drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Family {
    Filled,
    Lines,
    Round,
}

fn family(kind: ChartType) -> Family {
    match kind {
        ChartType::Column | ChartType::ColumnStacked | ChartType::Bar | ChartType::BarStacked | ChartType::Area => Family::Filled,
        ChartType::Line | ChartType::Scatter => Family::Lines,
        ChartType::Pie | ChartType::Doughnut => Family::Round,
    }
}

fn family_of(ty: &El) -> Family {
    match ty.name.as_str() {
        "c:lineChart" | "c:line3DChart" | "c:scatterChart" | "c:radarChart" | "c:stockChart" => Family::Lines,
        _ if is_round(ty) => Family::Round,
        _ => Family::Filled,
    }
}

/// Makes the chart a `kind`. Its series keep their colours, and its axes their look when the new
/// type has them too.
pub(super) fn set(chart: &mut El, kind: ChartType) -> Option<()> {
    let plot = chart.child_mut("c:plotArea")?;
    if of(plot) == Some(kind) {
        return Some(());
    }
    let first = types(plot).next()?.clone();
    let mut ty = typed(kind);
    let mut labels = first.child("c:dLbls").cloned();
    if let Some(l) = &mut labels {
        fit_labels(l, kind);
    }
    labels.into_iter().for_each(|l| insert(&mut ty, l, TYPE));
    for old in types(plot) {
        let from = family_of(old);
        for s in old.children("c:ser") {
            insert(&mut ty, series(s, from, kind), TYPE);
        }
    }
    if let Some(gap) = first.child("c:gapWidth").filter(|_| ty.name == "c:barChart") {
        remove(&mut ty, &["c:gapWidth"]);
        insert(&mut ty, gap.clone(), TYPE);
    }
    let axes = axes(plot, &first, kind);
    for a in &axes {
        let id = val_of(a, "c:axId").unwrap_or_default();
        insert(&mut ty, El::new("c:axId").with_attr("val", id), TYPE);
    }
    let at = plot.children.iter().position(|n| matches!(n, Node::El(e) if is_type(e)))?;
    plot.children.retain(|n| !matches!(n, Node::El(e) if is_type(e) || is_axis(e)));
    if family(kind) == Family::Round || kind == ChartType::Scatter {
        remove(plot, &["c:dTable"]);
    }
    let made = std::iter::once(ty).chain(axes).map(Node::El);
    plot.children.splice(at..at, made);
    // Walls and a point of view are of charts with depth.
    remove(chart, &["c:view3D", "c:floor", "c:sideWall", "c:backWall"]);
    Some(())
}

/// The element of a `kind` of chart, without series, labels or axes.
fn typed(kind: ChartType) -> El {
    let with = |name: &str, parts: &[(&str, &str)]| parts.iter().fold(El::new(name), |e, (n, v)| e.with_child(El::new(*n).with_attr("val", v)));
    let bar = |dir: &str, stacked: bool| {
        let grouping = if stacked { "stacked" } else { "clustered" };
        let mut e = with("c:barChart", &[("c:barDir", dir), ("c:grouping", grouping), ("c:varyColors", "0"), ("c:gapWidth", "150")]);
        if stacked {
            set_val(&mut e, "c:overlap", "100", TYPE);
        }
        e
    };
    match kind {
        ChartType::Column => bar("col", false),
        ChartType::ColumnStacked => bar("col", true),
        ChartType::Bar => bar("bar", false),
        ChartType::BarStacked => bar("bar", true),
        ChartType::Line => with("c:lineChart", &[("c:grouping", "standard"), ("c:varyColors", "0"), ("c:marker", "1")]),
        ChartType::Area => with("c:areaChart", &[("c:grouping", "standard"), ("c:varyColors", "0")]),
        ChartType::Pie => with("c:pieChart", &[("c:varyColors", "1"), ("c:firstSliceAng", "0")]),
        ChartType::Doughnut => with("c:doughnutChart", &[("c:varyColors", "1"), ("c:firstSliceAng", "0"), ("c:holeSize", "50")]),
        ChartType::Scatter => with("c:scatterChart", &[("c:scatterStyle", "lineMarker"), ("c:varyColors", "0")]),
    }
}

/// `ser` as a series of a `kind` of chart.
fn series(ser: &El, from: Family, kind: ChartType) -> El {
    let to = family(kind);
    let mut new = ser.clone();
    let (cat, values) = if kind == ChartType::Scatter { ("c:xVal", "c:yVal") } else { ("c:cat", "c:val") };
    for e in new.elements_mut() {
        match e.name.as_str() {
            "c:cat" | "c:xVal" => e.name = cat.into(),
            "c:val" | "c:yVal" => e.name = values.into(),
            _ => {}
        }
    }
    let bar = matches!(kind, ChartType::Column | ChartType::ColumnStacked | ChartType::Bar | ChartType::BarStacked);
    let mut gone = vec!["c:bubbleSize", "c:bubble3D", "c:shape", "c:pictureOptions"];
    if !bar {
        gone.push("c:invertIfNegative");
    }
    if to != Family::Lines {
        gone.extend(["c:marker", "c:smooth"]);
    }
    if to != Family::Round {
        gone.push("c:explosion");
    } else {
        gone.extend(["c:trendline", "c:errBars"]);
    }
    if from != to {
        // A point's colour is of its bar, its line or its slice.
        gone.push("c:dPt");
    }
    remove(&mut new, &gone);
    if let Some(l) = new.child_mut("c:dLbls") {
        fit_labels(l, kind);
    }
    if from != to {
        recolour(&mut new, to);
    }
    if kind == ChartType::Line && from != to {
        insert(&mut new, El::new("c:marker").with_child(El::new("c:symbol").with_attr("val", "none")), SERIES);
    }
    if to == Family::Lines && new.child("c:smooth").is_none() {
        insert(&mut new, El::new("c:smooth").with_attr("val", "0"), SERIES);
    }
    new
}

/// Gives a series' colour to what the new type draws: its line, or its fill. The slices of a round
/// chart have each their own.
fn recolour(ser: &mut El, to: Family) {
    let Some(look) = ser.child("c:spPr").cloned() else { return };
    remove(ser, &["c:spPr"]);
    let line = look.child("a:ln").and_then(|l| l.child("a:solidFill"));
    let mut new = El::new("c:spPr");
    match to {
        Family::Round => return,
        Family::Lines => {
            let Some(fill) = look.child("a:solidFill").or(line) else { return };
            new.push(El::new("a:ln").with_attr("w", "28575").with_attr("cap", "rnd").with_child(fill.clone()).with_child(El::new("a:round")));
        }
        Family::Filled => {
            let Some(fill) = line.or_else(|| look.child("a:solidFill")) else { return };
            new.push(fill.clone());
        }
    }
    insert(ser, new, SERIES);
}

/// Takes from labels what the `kind` of chart doesn't allow: each has places of its own for them.
fn fit_labels(labels: &mut El, kind: ChartType) {
    remove(labels, &["c:dLblPos"]);
    if family(kind) != Family::Round {
        remove(labels, &["c:showLeaderLines", "c:leaderLines"]);
        if labels.child("c:showPercent").is_some() {
            set_val(labels, "c:showPercent", "0", LABELS);
        }
    }
    for l in labels.elements_mut().filter(|e| e.name == "c:dLbl") {
        fit_labels(l, kind);
    }
}

fn is_axis(e: &El) -> bool {
    matches!(e.name.as_str(), "c:catAx" | "c:valAx" | "c:dateAx" | "c:serAx")
}

/// The axes a `kind` of chart needs, from those that `ty` has: the one of the categories first.
fn axes(plot: &El, ty: &El, kind: ChartType) -> Vec<El> {
    if family(kind) == Family::Round {
        return Vec::new();
    }
    let ids: Vec<&str> = ty.children("c:axId").filter_map(val).collect();
    let own: Vec<&El> = plot.elements().filter(|e| is_axis(e) && val_of(e, "c:axId").is_some_and(|i| ids.contains(&i))).collect();
    let scatter = kind == ChartType::Scatter;
    let across = own.iter().copied().find(|a| a.name != "c:valAx" && a.name != "c:serAx");
    let across = across.or_else(|| own.iter().copied().find(|a| matches!(val_of(a, "c:axPos"), Some("b" | "t")) && a.name == "c:valAx"));
    let up = own.iter().copied().find(|a| a.name == "c:valAx" && across.is_none_or(|x| !std::ptr::eq(*a, x)));
    let bars = matches!(kind, ChartType::Bar | ChartType::BarStacked);
    let (cat_side, val_side) = if bars { ("l", "b") } else { ("b", "l") };
    let cat_name = match across {
        _ if scatter => "c:valAx",
        Some(a) if a.name == "c:dateAx" => "c:dateAx",
        _ => "c:catAx",
    };
    let between = if matches!(kind, ChartType::Area | ChartType::Scatter) { "midCat" } else { "between" };
    let id = |a: Option<&El>, or: &str| a.and_then(|a| val_of(a, "c:axId")).unwrap_or(or).to_string();
    let (cat_id, val_id) = (id(across, "500000001"), id(up, "500000002"));
    vec![axis(across, cat_name, &cat_id, &val_id, cat_side, between, false), axis(up, "c:valAx", &val_id, &cat_id, val_side, between, true)]
}

/// The order of an axis' children. The last ones are of a kind of axis each.
const AXIS: &[&str] = &[
    "c:axId",
    "c:scaling",
    "c:delete",
    "c:axPos",
    "c:majorGridlines",
    "c:minorGridlines",
    "c:title",
    "c:numFmt",
    "c:majorTickMark",
    "c:minorTickMark",
    "c:tickLblPos",
    "c:spPr",
    "c:txPr",
    "c:crossAx",
    "c:crosses",
    "c:crossesAt",
    "c:auto",
    "c:lblAlgn",
    "c:lblOffset",
    "c:tickLblSkip",
    "c:tickMarkSkip",
    "c:noMultiLvlLbl",
    "c:crossBetween",
    "c:baseTimeUnit",
    "c:majorUnit",
    "c:majorTimeUnit",
    "c:minorUnit",
    "c:minorTimeUnit",
    "c:dispUnits",
    "c:extLst",
];

/// An axis named `name` on `side` with the look of `old`.
fn axis(old: Option<&El>, name: &str, id: &str, cross: &str, side: &str, between: &str, lines: bool) -> El {
    let mut a = match old {
        Some(old) => {
            let mut a = old.clone();
            if old.name != name {
                // Steps, labels and crossings are counted in another way.
                remove(
                    &mut a,
                    &[
                        "c:auto",
                        "c:lblAlgn",
                        "c:lblOffset",
                        "c:tickLblSkip",
                        "c:tickMarkSkip",
                        "c:noMultiLvlLbl",
                        "c:crossBetween",
                        "c:baseTimeUnit",
                        "c:majorUnit",
                        "c:majorTimeUnit",
                        "c:minorUnit",
                        "c:minorTimeUnit",
                        "c:dispUnits",
                        "c:extLst",
                        "c:crossesAt",
                    ],
                );
                let scaling = El::new("c:scaling").with_child(El::new("c:orientation").with_attr("val", "minMax"));
                remove(&mut a, &["c:scaling"]);
                insert(&mut a, scaling, AXIS);
                if a.child("c:crosses").is_none() {
                    set_val(&mut a, "c:crosses", "autoZero", AXIS);
                }
                a.name = name.into();
            }
            a
        }
        None => {
            let mut a = El::new(name);
            insert(&mut a, El::new("c:scaling").with_child(El::new("c:orientation").with_attr("val", "minMax")), AXIS);
            set_val(&mut a, "c:delete", "0", AXIS);
            if lines {
                let grey = El::new("a:schemeClr").with_attr("val", "bg1").with_child(El::new("a:lumMod").with_attr("val", "85000"));
                let ln = El::new("a:ln").with_attr("w", "9525").with_child(El::new("a:solidFill").with_child(grey));
                insert(&mut a, El::new("c:majorGridlines").with_child(El::new("c:spPr").with_child(ln)), AXIS);
            }
            a.push(El::new("c:numFmt").with_attr("formatCode", "General").with_attr("sourceLinked", "1"));
            for (n, v) in [("c:majorTickMark", "none"), ("c:minorTickMark", "none"), ("c:tickLblPos", "nextTo"), ("c:crosses", "autoZero")] {
                set_val(&mut a, n, v, AXIS);
            }
            a
        }
    };
    set_val(&mut a, "c:axId", id, AXIS);
    // An axis on the far side stays there.
    let far = matches!(val_of(&a, "c:axPos"), Some("t" | "r"));
    let side = match (side, far) {
        ("b", true) => "t",
        ("l", true) => "r",
        (side, _) => side,
    };
    set_val(&mut a, "c:axPos", side, AXIS);
    set_val(&mut a, "c:crossAx", cross, AXIS);
    if name == "c:valAx" {
        set_val(&mut a, "c:crossBetween", between, AXIS);
    }
    a
}
