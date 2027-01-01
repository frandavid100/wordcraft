use super::*;
use wordcraft_doc::graphic::EmbeddedRef;

const PART: &str = "word/charts/chart7.xml";

/// A column chart as Word writes one, with fonts, colours and labels that no model here has.
fn space(series: &str) -> String {
    format!(
        r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:z="urn:unknown"><c:date1904 val="0"/><c:chart><c:title><c:tx><c:rich><a:bodyPr rot="0"/><a:p><a:pPr><a:defRPr sz="1400"/></a:pPr><a:r><a:rPr b="1"/><a:t>Sales</a:t></a:r><a:r><a:t> 2026</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title><c:plotArea><c:layout/><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>{series}<c:dLbls><c:dLblPos val="outEnd"/><c:showLegendKey val="0"/><c:showVal val="1"/></c:dLbls><c:gapWidth val="80"/><c:axId val="1"/><c:axId val="2"/></c:barChart><c:catAx><c:axId val="1"/><c:scaling/><c:axPos val="b"/><c:txPr><a:bodyPr/><a:p/></c:txPr><c:crossAx val="2"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling/><c:axPos val="l"/><c:crossAx val="1"/><c:crossBetween val="between"/></c:valAx></c:plotArea><c:legend><c:legendPos val="b"/></c:legend></c:chart><c:txPr><a:bodyPr/><a:p/></c:txPr><c:extLst><c:ext uri="x"><z:odd z:k="1">kept</z:odd></c:ext></c:extLst></c:chartSpace>"#
    )
}

fn ser(j: usize, name: &str, colour: &str, values: &[f64]) -> String {
    let letter = book::column_name(j + 1);
    let point = |i: usize, v: String| format!(r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#);
    let n = values.len();
    let cats: String = (0..n).map(|i| point(i, format!("K{i}"))).collect();
    let vals: String = values.iter().enumerate().map(|(i, v)| point(i, v.to_string())).collect();
    format!(
        r#"<c:ser><c:idx val="{j}"/><c:order val="{j}"/><c:tx><c:strRef><c:f>Data!${letter}$1</c:f><c:strCache><c:ptCount val="1"/>{}</c:strCache></c:strRef></c:tx><c:spPr><a:solidFill>{colour}</a:solidFill></c:spPr><c:dPt><c:idx val="1"/><c:spPr/></c:dPt><c:cat><c:strRef><c:f>Data!$A$2:$A${}</c:f><c:strCache><c:ptCount val="{n}"/>{cats}</c:strCache></c:strRef></c:cat><c:val><c:numRef><c:f>Data!${letter}$2:${letter}${}</c:f><c:numCache><c:formatCode>0.0</c:formatCode><c:ptCount val="{n}"/>{vals}</c:numCache></c:numRef></c:val></c:ser>"#,
        point(0, name.into()),
        n + 1,
        n + 1
    )
}

fn two() -> String {
    ser(0, "One", r#"<a:srgbClr val="AA0000"/>"#, &[1.0, 2.0, 3.0]) + &ser(1, "Two", r#"<a:schemeClr val="accent2"/>"#, &[4.0, 5.0, 6.0])
}

/// The workbook of [`two`], and another sheet when `more`.
fn workbook(more: bool) -> Vec<u8> {
    let column = |name: &str, cells: Vec<Cell>| book::Column { name: name.into(), cells, format: None };
    let numbers = |v: [f64; 3]| v.iter().map(|v| Cell::Number(Some(*v))).collect();
    let columns = vec![
        column("", ["K0", "K1", "K2"].map(|t| Cell::Text(t.into())).to_vec()),
        column("One", numbers([1.0, 2.0, 3.0])),
        column("Two", numbers([4.0, 5.0, 6.0])),
    ];
    let bytes = book::new(&book::Sheet { name: "Data".into(), columns, date1904: false }).unwrap();
    if !more {
        return bytes;
    }
    let notes = book::Sheet { name: "Notes".into(), columns: vec![column("Mine", vec![Cell::Text("keep me".into())])], date1904: false };
    book::add_sheet(&bytes, &notes).unwrap().0
}

use book::Cell;

fn document_of(xml: &str, workbook: Option<Vec<u8>>) -> (Document, Embedded) {
    let mut doc = Document::from_text("");
    let mut xml = xml.to_string();
    let mut manifest = format!("P\t{PART}\tapplication/vnd.openxmlformats-officedocument.drawingml.chart+xml\n");
    if let Some(b) = workbook {
        xml = xml.replace("<c:extLst><c:ext uri=\"x\">", "<c:externalData r:id=\"rId3\"/><c:extLst><c:ext uri=\"x\">");
        manifest.push_str(&format!("P\tword/embeddings/book.xlsx\tx/y\nR\t{PART}\trId3\thttp://x/package\tword/embeddings/book.xlsx\tI\n"));
        doc.passthrough.insert("word/embeddings/book.xlsx".into(), Arc::new(b));
    }
    doc.passthrough.insert(PART.into(), Arc::new(xml.into_bytes()));
    doc.passthrough.insert("wordcraft:embedded.parts".into(), Arc::new(manifest.into_bytes()));
    let markup = r#"<a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rId9"/></a:graphicData></a:graphic>"#;
    let kind = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart";
    let refs = vec![EmbeddedRef { id: "rId9".into(), kind: kind.into(), target: PART.into(), external: false }];
    (doc, Embedded { xml: markup.into(), refs })
}

fn text(doc: &Document, source: &Embedded) -> String {
    String::from_utf8(doc.passthrough[chart_ref(source).unwrap()].to_vec()).unwrap()
}

/// The data of `chart` as they are, to change.
fn table(chart: &PartChart) -> PartData {
    PartData {
        categories: chart.categories.iter().cloned().enumerate().map(|(i, t)| (t, Some(i))).collect(),
        series: chart.series.iter().enumerate().map(|(j, (n, v))| PartSeries { name: n.clone(), values: v.clone(), from: Some(j) }).collect(),
    }
}

fn with_data(data: PartData) -> PartEdit {
    PartEdit { data: Some(data), ..Default::default() }
}

/// The text of the sheets of the workbook of the chart kept as `source`.
fn sheets(doc: &Document, source: &Embedded) -> Vec<String> {
    let parts = Parts::of(doc);
    let part = chart_ref(source).unwrap();
    let (Some(bytes), false) = parts.workbook(part, &parts.tree(part).unwrap()) else { panic!("no workbook") };
    let package = craft_opc::Package::open(bytes, &craft_opc::Limits::new(100, 1 << 20, 1 << 20)).unwrap();
    let names = package.names().filter(|n| n.starts_with("xl/worksheets/")).map(str::to_string).collect::<Vec<_>>();
    names.iter().map(|n| String::from_utf8(package.get(n).unwrap().to_vec()).unwrap()).collect()
}

#[test]
fn only_what_was_asked_changes() {
    let (mut doc, source) = document_of(&space(&two()), None);
    let chart = part_chart(&doc, &source).unwrap();
    assert_eq!((chart.kind, chart.title.as_deref(), chart.data_labels), (Some(ChartType::Column), Some("Sales 2026"), true));
    assert!(chart.editable_data && !chart.linked);
    let before = text(&doc, &source);
    let edit = PartEdit { title: Some(Some("Sales & more".into())), legend: Some(Some(LegendPos::Top)), ..Default::default() };
    let next = edit_part(&mut doc, &source, &edit).unwrap();
    // The title keeps the look of its first letters, and everything else is as it was.
    let run = r#"<a:r><a:rPr b="1"/><a:t>Sales</a:t></a:r><a:r><a:t> 2026</a:t></a:r>"#;
    let expected =
        before.replace(run, r#"<a:r><a:rPr b="1"/><a:t>Sales &amp; more</a:t></a:r>"#).replace(r#"legendPos val="b""#, r#"legendPos val="t""#);
    assert!(text(&doc, &next).ends_with(&expected), "{}", text(&doc, &next));
    assert_eq!(text(&doc, &source), before, "the chart as it was is still there for Undo");
    assert!(part_items(&doc, &next, 300.0, 200.0).is_some_and(|i| !i.is_empty()));
}

#[test]
fn another_type_keeps_the_colours_and_has_nothing_it_may_not() {
    let (mut doc, source) = document_of(&space(&two()), None);
    for kind in ChartType::ALL {
        let next = edit_part(&mut doc, &source, &PartEdit { kind: Some(kind), ..Default::default() }).unwrap();
        let chart = part_chart(&doc, &next).unwrap();
        assert_eq!(chart.kind, Some(kind));
        assert_eq!(chart.series.len(), 2, "{kind:?}");
        let x = text(&doc, &next);
        assert_eq!(x.contains("dLblPos"), kind == ChartType::Column, "{kind:?}: a place for labels that the type may not have");
        assert_eq!(x.contains("AA0000"), !kind.is_round(), "{kind:?}");
        assert_eq!(x.contains("Ax>"), !kind.is_round(), "{kind:?}");
    }
}

#[test]
fn a_value_changes_in_its_own_cell() {
    let (mut doc, source) = document_of(&space(&two()), Some(workbook(true)));
    let chart = part_chart(&doc, &source).unwrap();
    let mut data = table(&chart);
    data.series[1].values[2] = Some(61.5);
    data.series[0].name = "First".into();
    let next = edit_part(&mut doc, &source, &with_data(data)).unwrap();
    let now = part_chart(&doc, &next).unwrap();
    assert_eq!((now.series[1].1[2], now.series[0].0.as_str()), (Some(61.5), "First"));
    assert!(text(&doc, &next).contains("Data!$C$2:$C$4"), "the references are the same");
    let sheets = sheets(&doc, &next);
    assert_eq!(sheets.len(), 2);
    assert!(sheets[0].contains(r#"<c r="C4"><v>61.5</v></c>"#) && sheets[0].contains("First") && !sheets[0].contains("One"), "{}", sheets[0]);
    assert!(sheets[1].contains("keep me"));
}

#[test]
fn new_rows_and_series_get_cells_and_the_look_of_the_others() {
    for more in [false, true] {
        let (mut doc, source) = document_of(&space(&two()), Some(workbook(more)));
        let mut data = table(&part_chart(&doc, &source).unwrap());
        data.categories.insert(0, ("New".into(), None));
        data.series.iter_mut().for_each(|s| s.values.insert(0, Some(9.0)));
        data.series.push(PartSeries { name: "Three".into(), values: vec![Some(7.0); 4], from: None });
        let next = edit_part(&mut doc, &source, &with_data(data.clone())).unwrap();
        let now = part_chart(&doc, &next).unwrap();
        assert_eq!(table(&now).categories.len(), 4);
        assert_eq!(now.series[2], ("Three".to_string(), vec![Some(7.0); 4]));
        let x = text(&doc, &next);
        assert!(x.contains(r#"val="accent3""#), "the next colour of the theme");
        assert!(x.contains(r#"<c:dPt><c:idx val="2"/>"#) && !x.contains(r#"<c:dPt><c:idx val="1"/>"#), "a point's look goes with its row");
        let name = if more { "Sheet1" } else { "'Sheet1'" };
        assert!(x.contains("$D$2:$D$5"), "{name} {x}");
        let sheets = sheets(&doc, &next);
        assert_eq!(sheets.len(), if more { 3 } else { 1 });
        assert_eq!(sheets.iter().any(|s| s.contains("keep me")), more, "what isn't the chart's stays");
    }
}

#[test]
fn a_series_that_goes_takes_nothing_of_the_others() {
    let (mut doc, source) = document_of(&space(&two()), Some(workbook(false)));
    let mut data = table(&part_chart(&doc, &source).unwrap());
    data.series.remove(0);
    let next = edit_part(&mut doc, &source, &with_data(data)).unwrap();
    let x = text(&doc, &next);
    assert!(!x.contains("AA0000") && x.contains(r#"val="accent2""#));
    assert!(x.contains(r#"<c:idx val="1"/><c:order val="0"/>"#), "the number that gives its colour stays: {x}");
}

#[test]
fn dates_are_written_as_days() {
    let dates = two().replace("strRef><c:f>Data!$A", "numRef><c:f>Data!$A");
    // Both series' categories as numbers with a date format.
    let x = space(&dates)
        .replace("</c:strCache></c:strRef></c:cat>", "</c:numCache></c:numRef></c:cat>")
        .replace("$A$4</c:f><c:strCache>", "$A$4</c:f><c:numCache><c:formatCode>dd\\-mmm</c:formatCode>")
        .replace("<c:v>K0<", "<c:v>46388<")
        .replace("<c:v>K1<", "<c:v>46389<")
        .replace("<c:v>K2<", "<c:v>46390<");
    let (mut doc, source) = document_of(&x, None);
    let chart = part_chart(&doc, &source).unwrap();
    assert_eq!(chart.categories[0], "2027-01-01");
    let mut data = table(&chart);
    data.categories[2].0 = "2027-02-01".into();
    let next = edit_part(&mut doc, &source, &with_data(data)).unwrap();
    assert!(text(&doc, &next).contains("<c:v>46419</c:v>"));
    assert_eq!(part_chart(&doc, &next).unwrap().categories[2], "2027-02-01");
}

#[test]
fn references_are_read_or_refused() {
    let places = |f: &str| book::cells(f, 100).map(|c| c.iter().map(|r| (r.sheet.clone(), r.column, r.row)).collect::<Vec<_>>());
    assert_eq!(places("Sheet1!$B$2:$B$3"), Some(vec![("Sheet1".into(), 2, 2), ("Sheet1".into(), 2, 3)]));
    assert_eq!(places("('It''s, mine'!$AA$1,Two!C4)"), Some(vec![("It's, mine".into(), 27, 1), ("Two".into(), 3, 4)]));
    for odd in
        ["", "Name", "Sheet1!Name", "[1]Sheet1!$A$1", "Sheet1!$A$1:$B$2", "Sheet1!$A$2:$A$1", "Data!#REF!", "S!$A$0", "S!$A$1:$A$1048576", "S!ZZZ9"]
    {
        assert_eq!(places(odd), None, "{odd}");
    }
    assert_eq!((book::column_name(0), book::column_name(26), book::column_name(701)), ("A".into(), "AA".into(), "ZZ".into()));
}

#[test]
fn what_cannot_be_read_is_refused() {
    let odd = space(&two()).replace("xmlns:c=", "xmlns:q=").replace("c:chartSpace", "q:chartSpace");
    for x in ["", "<a/>", odd.as_str(), &space(""), &space(&two())[..900]] {
        let (mut doc, source) = document_of(x, None);
        let _ = part_items(&doc, &source, 100.0, 100.0);
        let edit = with_data(PartData { categories: vec![], series: vec![PartSeries::default()] });
        assert!(edit_part(&mut doc, &source, &edit).is_err(), "{x}");
    }
    // A workbook that can't be read isn't replaced: it may hold more.
    let (mut doc, source) = document_of(&space(&two()), Some(b"old binary workbook".to_vec()));
    let chart = part_chart(&doc, &source).unwrap();
    assert!(!chart.editable_data);
    assert_eq!(edit_part(&mut doc, &source, &with_data(table(&chart))), Err(PartError::Data));
    assert!(edit_part(&mut doc, &source, &PartEdit { title: Some(None), ..Default::default() }).is_ok());
}
