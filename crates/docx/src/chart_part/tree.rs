//! The markup of a chart part: reading its values, and adding elements where the schema
//! (ECMA-376 Part 1 §21.2) wants them.

use craft_xml::{El, Node};

/// The order of the children of `c:chartSpace`.
pub(super) const SPACE: &[&str] = &[
    "c:date1904",
    "c:lang",
    "c:roundedCorners",
    "c:style",
    "c:clrMapOvr",
    "c:pivotSource",
    "c:protection",
    "c:chart",
    "c:spPr",
    "c:txPr",
    "c:externalData",
    "c:printSettings",
    "c:userShapes",
    "c:extLst",
];
/// Of `c:chart`.
pub(super) const CHART: &[&str] = &[
    "c:title",
    "c:autoTitleDeleted",
    "c:pivotFmts",
    "c:view3D",
    "c:floor",
    "c:sideWall",
    "c:backWall",
    "c:plotArea",
    "c:legend",
    "c:plotVisOnly",
    "c:dispBlanksAs",
    "c:showDLblsOverMax",
    "c:extLst",
];
/// Of a chart type (`c:barChart`…).
pub(super) const TYPE: &[&str] = &[
    "c:barDir",
    "c:scatterStyle",
    "c:radarStyle",
    "c:ofPieType",
    "c:grouping",
    "c:varyColors",
    "c:ser",
    "c:dLbls",
    "c:gapWidth",
    "c:gapDepth",
    "c:overlap",
    "c:serLines",
    "c:dropLines",
    "c:hiLowLines",
    "c:upDownBars",
    "c:marker",
    "c:smooth",
    "c:firstSliceAng",
    "c:holeSize",
    "c:shape",
    "c:axId",
    "c:extLst",
];
/// Of `c:ser`, whatever chart type it is in.
pub(super) const SERIES: &[&str] = &[
    "c:idx",
    "c:order",
    "c:tx",
    "c:spPr",
    "c:invertIfNegative",
    "c:pictureOptions",
    "c:marker",
    "c:explosion",
    "c:dPt",
    "c:dLbls",
    "c:trendline",
    "c:errBars",
    "c:cat",
    "c:xVal",
    "c:val",
    "c:yVal",
    "c:bubbleSize",
    "c:bubble3D",
    "c:smooth",
    "c:shape",
    "c:extLst",
];
/// Of `c:dLbls` and `c:dLbl`.
pub(super) const LABELS: &[&str] = &[
    "c:idx",
    "c:dLbl",
    "c:delete",
    "c:layout",
    "c:tx",
    "c:numFmt",
    "c:spPr",
    "c:txPr",
    "c:dLblPos",
    "c:showLegendKey",
    "c:showVal",
    "c:showCatName",
    "c:showSerName",
    "c:showPercent",
    "c:showBubbleSize",
    "c:separator",
    "c:showLeaderLines",
    "c:leaderLines",
    "c:extLst",
];
pub(super) const LEGEND: &[&str] = &["c:legendPos", "c:legendEntry", "c:layout", "c:overlay", "c:spPr", "c:txPr", "c:extLst"];
pub(super) const TITLE: &[&str] = &["c:tx", "c:layout", "c:overlay", "c:spPr", "c:txPr", "c:extLst"];

/// The `val` of `e`.
pub(super) fn val(e: &El) -> Option<&str> {
    e.attr("val")
}

/// The `val` of `e`'s child `name`.
pub(super) fn val_of<'a>(e: &'a El, name: &str) -> Option<&'a str> {
    e.child(name).and_then(val)
}

/// A switch that `e` holds: on when it is there, unless it says otherwise.
pub(super) fn flag(e: &El, name: &str) -> bool {
    e.child(name).is_some_and(|c| val(c).is_none_or(|v| v == "1" || v == "true"))
}

/// An element that holds only text.
pub(super) fn leaf(name: &str, text: &str) -> El {
    El::new(name).with_text(text)
}

/// Adds `child` to `parent` in the place that `order` gives it, after others of its name.
pub(super) fn insert(parent: &mut El, child: El, order: &[&str]) {
    let rank = |name: &str| order.iter().position(|n| *n == name);
    let own = rank(&child.name).unwrap_or(order.len());
    let at = parent.children.iter().position(|n| matches!(n, Node::El(e) if rank(&e.name).is_some_and(|r| r > own)));
    parent.children.insert(at.unwrap_or(parent.children.len()), Node::El(child));
}

/// Sets the `val` of `parent`'s child `name`, adding it where `order` says.
pub(super) fn set_val(parent: &mut El, name: &str, value: &str, order: &[&str]) {
    match parent.child_mut(name) {
        Some(c) => c.set_attr("val", value),
        None => insert(parent, El::new(name).with_attr("val", value), order),
    }
}

/// Takes the children named in `names` away.
pub(super) fn remove(parent: &mut El, names: &[&str]) {
    parent.children.retain(|n| !matches!(n, Node::El(e) if names.contains(&e.name.as_str())));
}
