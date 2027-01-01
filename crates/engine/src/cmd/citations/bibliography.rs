//! The bibliography: a BIBLIOGRAPHY field around its entries (`FieldStart`…`FieldEnd`), as Word
//! keeps it, rebuilt where it is. Its title is a paragraph of the document's own above it.

use super::generated::take_old_entries;
use super::render::{Rich, entry_rich};
use super::sources::{bib_order, marks, style_is_known};
use super::styles::style;
use super::words::{Language, lcid};
use super::{
    Block, CharProps, CmdError, CmdResult, FieldCode, InlineObject, OBJ, Paragraph, Path, Pos, Selection, Session, StoryRef, TabAlign, TabLeader,
    TabStop, Value, delete_selection, p, sel_result,
};
use crate::cmd::references::take_breaks;
use std::sync::Arc;
use wordcraft_doc::control::{ContentControl, ControlKind};
use wordcraft_doc::{FieldRange, ParaProps};

/// Word's style for the entries.
const ENTRY_STYLE: &str = "Bibliography";

/// Word's gallery of bibliographies.
const GALLERY: &str = "Bibliographies";

/// How far an entry's later lines go in, and how far those of a numbered list.
const HANGING: f32 = 36.0;
const HANGING_NUMBER: f32 = 24.0;

pub(super) fn is_bibliography(instr: &str) -> bool {
    instr.split_whitespace().next().is_some_and(|w| w.eq_ignore_ascii_case("BIBLIOGRAPHY"))
}

/// Whether `o` starts a bibliography: its field, or the control around it and its title.
pub(super) fn starts(o: &InlineObject) -> bool {
    match o {
        InlineObject::Field { instr, .. } | InlineObject::FieldStart { instr, .. } => is_bibliography(instr),
        InlineObject::ControlStart { control } => matches!(&control.kind, ControlKind::Gallery { gallery, .. } if gallery == GALLERY),
        _ => false,
    }
}

/// The body's bibliographies, in document order; not one inside a table or another field.
fn ranges(s: &Session) -> Vec<FieldRange> {
    let mut v = s.doc.field_ranges(StoryRef::Body);
    v.retain(|r| r.depth == 0 && is_bibliography(&r.instr) && r.start.path.depth() == 0 && r.end.path.depth() == 0);
    v
}

/// Where the document's bibliography is, its first entry, when it has one.
pub fn bibliography_at(s: &Session) -> Option<Pos> {
    ranges(s).into_iter().next().map(|r| r.start).or_else(|| {
        let plain = |p: &Paragraph| p.objects.iter().any(|o| matches!(o, InlineObject::Field { instr, .. } if is_bibliography(instr)));
        s.doc.body.iter().position(|b| b.as_para().is_some_and(plain)).map(|i| Pos::body(i, 0))
    })
}

/// The style id of bibliography entries, added when the document hasn't it.
fn entry_style(s: &mut Session) -> String {
    if let Some(st) = s.doc.styles.get(ENTRY_STYLE).or_else(|| s.doc.styles.find(ENTRY_STYLE)) {
        return st.id.clone();
    }
    Arc::make_mut(&mut s.doc.styles).upsert(wordcraft_doc::Style {
        id: ENTRY_STYLE.into(),
        name: ENTRY_STYLE.into(),
        kind: wordcraft_doc::StyleKind::Paragraph,
        based_on: Some("Normal".into()),
        next: Some("Normal".into()),
        priority: Some(37),
        builtin: true,
        ..Default::default()
    });
    ENTRY_STYLE.into()
}

/// Insert the bibliography at the caret: its title and, below it, its entries, in the content
/// controls Word puts around them so that it offers to update them.
pub(super) fn insert(s: &mut Session, v: &Value) -> CmdResult {
    let st = style(&s.bib_style);
    let tag = crate::cmd::default_lang(s);
    let lang = Language::new(tag.as_deref());
    let title = p::str(v, "title").unwrap_or(lang.word(st.bib_title)).to_string();
    let at = delete_selection(s)?;
    if at.story != StoryRef::Body || at.path.depth() > 0 {
        return Err(CmdError::Failed("lists go in the main text".into()));
    }
    let after = s.doc.split_paragraph(&at)?;
    // (An empty paragraph at the caret goes; the one after the list is where writing goes on.)
    let mut i = after.path.last();
    if s.doc.body.get(i - 1).and_then(|b| b.as_para()).is_some_and(|p| p.is_empty() && p.section.is_none()) {
        s.doc.remove_block(StoryRef::Body, &Path::top(i - 1))?;
        i -= 1;
    }
    let props = CharProps::default();
    let control = |kind: ControlKind, extra: Vec<String>| {
        let mut c = ContentControl::new(kind);
        c.block = true;
        c.extra = extra;
        InlineObject::ControlStart { control: Box::new(c) }
    };
    let outer = control(ControlKind::Gallery { gallery: GALLERY.into(), category: String::new(), unique: true, list: false }, Vec::new());
    let mut list = Paragraph::new().styled(&entry_style(s));
    let width = OBJ.len_utf8();
    let instr = match tag.as_deref().and_then(lcid) {
        Some(n) => format!("BIBLIOGRAPHY \\l {n}"),
        None => "BIBLIOGRAPHY".into(),
    };
    let mut first = i;
    if title.is_empty() {
        list.insert_object(0, outer, &props)?;
    } else {
        crate::cmd::para::ensure_builtin_style(s, "Heading1");
        let mut head = Paragraph::with_text(&title, props.clone()).styled("Heading1");
        head.insert_object(0, outer, &props)?;
        s.doc.insert_block(StoryRef::Body, &Path::top(i), Block::Para(head))?;
        first += 1;
    }
    let inner = control(ControlKind::RichText, vec!["<w:bibliography/>".into()]);
    for o in [
        inner,
        InlineObject::FieldStart { instr, locked: false, dirty: false },
        InlineObject::FieldEnd,
        InlineObject::ControlEnd,
        InlineObject::ControlEnd,
    ] {
        list.insert_object(list.len(), o, &props)?;
    }
    let start = Pos::body(first, list.object_offsets().into_iter().rev().nth(3).unwrap_or(width));
    s.doc.insert_block(StoryRef::Body, &Path::top(first), Block::Para(list))?;
    s.touch();
    let end = match ranges(s).into_iter().find(|r| r.start == start) {
        Some(r) => rebuild(s, &r)?,
        None => first,
    };
    s.sel = Selection::caret(Pos::body(end + 1, 0));
    s.goal_x = None;
    s.clamp_selection();
    sel_result(s)
}

/// Rebuild the document's bibliographies. A locked one stays as it is.
pub(super) fn update(s: &mut Session) -> Result<(), CmdError> {
    if s.doc.sources.is_empty() || !style_is_known(s) {
        return Ok(());
    }
    own_ranges(s)?;
    for k in 0..ranges(s).len() {
        if let Some(r) = ranges(s).into_iter().nth(k).filter(|r| !r.locked) {
            rebuild(s, &r)?;
        }
    }
    Ok(())
}

/// A bibliography held as a field alone in its paragraph, with the entries below it (as documents
/// of earlier versions have it) or in its text, made a field around its entries.
fn own_ranges(s: &mut Session) -> Result<(), CmdError> {
    let mut i = 0;
    while i < s.doc.body.len() {
        let found = s.doc.body.get(i).and_then(|b| b.as_para()).and_then(|p| {
            p.objects_with_offsets().find_map(|(off, o)| match o {
                InlineObject::Field { instr, locked: false, .. } if is_bibliography(instr) => Some((
                    off,
                    instr.clone(),
                    p.props_of_char(off).clone(),
                    off > 0 && !p.text.get(..off).is_some_and(|t| t.chars().all(|c| c == OBJ)),
                )),
                _ => None,
            })
        });
        let Some((off, instr, props, titled)) = found else {
            i += 1;
            continue;
        };
        take_old_entries(s, i)?;
        let width = OBJ.len_utf8();
        let p = s.doc.para_mut(StoryRef::Body, &Path::top(i))?;
        p.delete(off, off + width)?;
        p.insert_object(off, InlineObject::FieldEnd, &props)?;
        p.insert_object(off, InlineObject::FieldStart { instr, locked: false, dirty: false }, &props)?;
        if titled {
            let mut list = p.split_off(off)?;
            list.props = ParaProps::default();
            list.section = s.doc.para_mut(StoryRef::Body, &Path::top(i))?.section.take();
            let id = entry_style(s);
            s.doc.insert_block(StoryRef::Body, &Path::top(i + 1), Block::Para(list.styled(&id)))?;
            i += 1;
        }
        s.touch();
        i += 1;
    }
    Ok(())
}

/// The bibliography's entries, as `instr` asks: every source, or those its `\m` switches name.
fn entries(s: &Session, instr: &str) -> Vec<Rich> {
    let st = style(&s.bib_style);
    let tag = crate::cmd::default_lang(s);
    let lang = Language::new(tag.as_deref());
    let code = FieldCode::parse(instr);
    let only: std::collections::HashSet<&str> = code.switches.iter().filter(|(c, _)| *c == 'm').filter_map(|(_, a)| a.as_deref()).collect();
    let order = bib_order(&s.doc, st, tag);
    let marks = marks(&s.doc, st, &order, lang);
    order
        .iter()
        .filter_map(|i| Some((s.doc.sources.get(*i)?, marks.get(*i)?)))
        .filter(|(src, _)| only.is_empty() || only.contains(src.tag.as_str()))
        .map(|(src, mark)| entry_rich(src, st, mark, lang))
        .collect()
}

/// Whether every bibliography shows the entries it would be given now.
pub(super) fn is_current(s: &Session) -> bool {
    let ranges = ranges(s);
    !ranges.is_empty()
        && ranges.iter().all(|r| {
            let (first, last) = (r.start.path.last(), r.end.path.last());
            let squeeze = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
            let mut shown: Vec<String> = Vec::new();
            for (k, b) in s.doc.body.get(first..=last).unwrap_or_default().iter().enumerate() {
                let Some(p) = b.as_para() else { return false };
                let from = if k == 0 { r.start.off } else { 0 };
                let to = if first + k == last { r.end.off } else { p.len() };
                let text: String = p.text.get(from..to).unwrap_or("").chars().filter(|c| *c != OBJ).collect();
                shown.push(squeeze(&text));
            }
            shown.retain(|t| !t.is_empty());
            shown == entries(s, &r.instr).iter().map(|e| squeeze(&e.plain())).collect::<Vec<_>>()
        })
}

/// Put `entry` into paragraph `p`, its number followed by a tab.
fn write_entry(p: &mut Paragraph, entry: &Rich, numbered: bool, props: &CharProps) -> Result<(), CmdError> {
    let mut number = numbered;
    for (text, italic) in &entry.0 {
        let text = if std::mem::take(&mut number) { text.replacen(' ', "\t", 1) } else { text.clone() };
        let props = if *italic { CharProps { italic: Some(true), ..props.clone() } } else { props.clone() };
        p.insert_text(p.len(), &text, &props)?;
    }
    Ok(())
}

/// Rebuild the bibliography in range `r`, in place, with the look its first entry has: what comes
/// before the field in its first paragraph and after it in its last stays, and so does a section
/// break inside it. Returns the block it ends in.
fn rebuild(s: &mut Session, r: &FieldRange) -> Result<usize, CmdError> {
    let gone = || CmdError::Failed("the bibliography is gone".into());
    let (first, last) = (r.start.path.last(), r.end.path.last());
    let width = OBJ.len_utf8();
    let numbered = style(&s.bib_style).numbered();
    let list = entries(s, &r.instr);
    let id = entry_style(s);
    let blocks_before = s.doc.body.len();

    // How the entries look now, without the italics and links of the first one's text.
    let shown = |p: &Paragraph, from: usize| p.text.get(from..).is_some_and(|t| t.chars().any(|c| c != OBJ && !c.is_whitespace()));
    let old = s.doc.body.get(first..=last).unwrap_or_default().iter().enumerate().find_map(|(k, b)| {
        let p = b.as_para()?;
        let from = if k == 0 { r.start.off } else { 0 };
        shown(p, from).then(|| {
            let at = from + p.text.get(from..).and_then(|t| t.find(|c: char| c != OBJ)).unwrap_or(0);
            (p.props.clone(), p.mark.clone(), p.props_of_char(at).clone())
        })
    });
    let (mut props, mark, chr) =
        old.unwrap_or_else(|| (ParaProps { style: Some(id), ..Default::default() }, CharProps::default(), CharProps::default()));
    let chr = CharProps { italic: None, underline: None, link: None, ..chr };
    // The indent is the style's: a list that was numbered has the numbers' room, or none.
    let hanging = if numbered { HANGING_NUMBER } else { HANGING };
    let was = (props.indent_left, props.indent_first);
    let ours = [HANGING, HANGING_NUMBER].iter().any(|h| was == (Some(*h), Some(-*h)));
    if ours || was.1.is_none_or(|f| f >= 0.0) {
        (props.indent_left, props.indent_first) = (Some(hanging), Some(-hanging));
    }
    props.tabs = numbered.then(|| vec![TabStop { pos: props.indent_left.unwrap_or(hanging), align: TabAlign::Left, leader: TabLeader::None }]);

    // Take the old entries out. A field that ends in a paragraph of its own after the entries
    // (Word's) keeps that paragraph; otherwise what follows the field comes after the last entry.
    let own_end = last > first && s.doc.para_at(&r.end).and_then(|p| p.text.get(..r.end.off)).is_some_and(|t| t.chars().all(|c| c == OBJ));
    let cut = last + usize::from(!own_end);
    let mut tail = if own_end { None } else { Some(s.doc.para_mut(StoryRef::Body, &r.end.path)?.split_off(r.end.off)?) };
    let mut section = take_breaks(s, first..cut)?;
    if let Some(mut own) = tail.as_mut().and_then(|t| t.section.take()) {
        if let Some(inside) = &section {
            own.absorb(inside);
        }
        section = Some(own);
    }
    let mut head = s.doc.para(StoryRef::Body, &r.start.path).cloned().ok_or_else(gone)?;
    let code_props = head.props_of_char(r.start.off).clone();
    let start_mark = head.split_off(r.start.off)?.object_at(0).cloned().ok_or_else(gone)?;
    for i in (first..cut).rev() {
        s.doc.remove_block(StoryRef::Body, &Path::top(i))?;
    }
    let mut at = first;
    // Text before the field is the document's, not an entry's; markers go into the first entry.
    let mut lead = Paragraph::new();
    if head.text.chars().any(|c| c != OBJ && !c.is_whitespace()) {
        s.doc.insert_block(StoryRef::Body, &Path::top(at), Block::Para(head))?;
        at += 1;
    } else {
        lead = head;
    }

    let count = list.len().max(1);
    for k in 0..count {
        let mut p = if k == 0 { std::mem::take(&mut lead) } else { Paragraph::new() };
        p.props = props.clone();
        p.mark = mark.clone();
        if k == 0 {
            p.insert_object(p.len(), start_mark.clone(), &code_props)?;
        }
        if let Some(entry) = list.get(k) {
            write_entry(&mut p, entry, numbered, &chr)?;
        }
        s.doc.insert_block(StoryRef::Body, &Path::top(at + k), Block::Para(p))?;
    }
    let mut end = at + count - 1;
    match tail {
        Some(mut rest) => {
            let follows = rest.split_off(width)?;
            let closing = s.doc.para_mut(StoryRef::Body, &Path::top(end))?;
            closing.append(rest);
            if follows.text.chars().all(|c| c == OBJ || c.is_whitespace()) && follows.objects.iter().all(InlineObject::is_marker) {
                closing.append(follows);
                closing.section = section;
            } else {
                s.doc.insert_block(StoryRef::Body, &Path::top(end + 1), Block::Para(Paragraph { section, ..follows }))?;
            }
        }
        None => {
            s.doc.para_mut(StoryRef::Body, &Path::top(end))?.section = section;
            end += 1;
        }
    }

    // What was below has moved with its new length.
    let (before, after) = (blocks_before, s.doc.body.len());
    let shift = |mut p: Pos| {
        if p.story == StoryRef::Body
            && let Some(top) = p.path.0.first_mut()
        {
            if *top as usize > last {
                *top = u32::try_from((*top as usize + after).saturating_sub(before)).unwrap_or(*top);
            } else if *top as usize >= first {
                return Pos::body(at, 0);
            }
        }
        p
    };
    s.sel = Selection { anchor: shift(s.sel.anchor.clone()), focus: shift(s.sel.focus.clone()) };
    s.clamp_selection();
    s.touch();
    Ok(end)
}
