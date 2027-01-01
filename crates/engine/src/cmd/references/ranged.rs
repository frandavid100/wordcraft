//! Tables held as a field around their entries (`FieldStart`…`FieldEnd`), rebuilt where they are.
//!
//! The document's table of contents is the engine's own: a field in its heading and the entries
//! after it (`super::toc`). A document can hold more: a contents of one chapter (`\b`), lists of
//! figures and of tables (`\c`). Those stay the fields their file has, so each keeps its own
//! instruction and its exact end, and the DOCX writer saves every one of them around its entries.

use super::toc::{EntryLook, EntryPage, TocEntry, bookmark_heading, column_width, entry_paragraph, take_breaks, toc_entries, toc_range};
use super::{
    Block, CharProps, CmdError, FieldCode, InlineObject, OBJ, Paragraph, Path, Pos, Selection, Session, StoryRef, TabAlign, TabLeader, TabStop,
    page_at, page_formats, page_text,
};
use wordcraft_doc::FieldRange;

/// The style of a table of figures' entries, Word's "table of figures".
const FIGURES_STYLE: &str = "TableofFigures";

/// The body's tables of contents held as a range field, in document order. Not a table of figures,
/// one inside another field or a table cell, or a locked one.
pub(super) fn contents_ranges(s: &Session) -> Vec<FieldRange> {
    let mut v = s.doc.field_ranges(StoryRef::Body);
    v.retain(|r| {
        let f = FieldCode::parse(&r.instr);
        f.name == "TOC" && !f.is_table_of_figures() && top_level(r)
    });
    v
}

fn top_level(r: &FieldRange) -> bool {
    r.depth == 0 && !r.locked && r.start.path.depth() == 0 && r.end.path.depth() == 0
}

/// Whether the range shows nothing: a table whose entries were deleted.
pub(super) fn is_blank(s: &Session, r: &FieldRange) -> bool {
    let (a, b) = (r.start.path.last(), r.end.path.last());
    s.doc.body.get(a..=b).is_none_or(|blocks| {
        blocks.iter().enumerate().all(|(k, block)| {
            let Some(p) = block.as_para() else { return false };
            let from = if k == 0 { r.start.off } else { 0 };
            let to = if a + k == b { r.end.off } else { p.len() };
            p.text.get(from..to).is_none_or(|t| t.chars().all(|c| c == OBJ || c.is_whitespace()))
                && p.objects_with_offsets().all(|(off, o)| off < from || off >= to || o.is_marker())
        })
    })
}

/// Rebuild every table of contents besides the engine's own. One that shows nothing stays empty:
/// its author deleted the entries, and the field left behind isn't a second copy of the table.
pub(super) fn update_contents(s: &mut Session) -> Result<(), CmdError> {
    for k in 0..contents_ranges(s).len() {
        if let Some(r) = contents_ranges(s).into_iter().nth(k).filter(|r| !is_blank(s, r)) {
            rebuild(s, &r)?;
        }
    }
    Ok(())
}

/// The table of figures whose range field starts at `start`, rebuilt. `None` when it is locked or
/// isn't a complete field of its own; otherwise the block it now ends in.
pub(crate) fn update_figures(s: &mut Session, start: &Pos) -> Result<Option<usize>, CmdError> {
    let Some(r) = s.doc.field_ranges(StoryRef::Body).into_iter().find(|r| r.start == *start && top_level(r)) else { return Ok(None) };
    rebuild(s, &r).map(Some)
}

/// The paragraphs between bookmark `name`'s ends (`\b`), any case, as Word matches it. `None`
/// when the document has no such bookmark.
fn bookmarked(s: &Session, name: &str) -> Option<(Path, Path)> {
    let (mut start, mut end) = (None, None);
    for path in s.doc.para_paths(StoryRef::Body) {
        let Some(p) = s.doc.para(StoryRef::Body, &path) else { continue };
        for o in &p.objects {
            match o {
                InlineObject::BookmarkStart { name: n } if start.is_none() && n.eq_ignore_ascii_case(name) => start = Some(path.clone()),
                InlineObject::BookmarkEnd { name: n } if end.is_none() && n.eq_ignore_ascii_case(name) => end = Some(path.clone()),
                _ => {}
            }
        }
    }
    Some((start?, end?))
}

/// The entries `f` collects outside blocks `own`, the table's old entries. `None` when its
/// bookmark is gone, so there is nothing to rebuild the table from.
fn entries(s: &Session, f: &FieldCode, own: &std::ops::RangeInclusive<usize>) -> Option<Vec<TocEntry>> {
    let mut entries = if f.is_table_of_figures() {
        crate::cmd::citations::caption_entries(s, f)
            .into_iter()
            .map(|(path, text)| {
                let lead = s.doc.para(StoryRef::Body, &path).map_or(0, |p| p.text.bytes().take_while(|b| *b == 0x0C).count());
                TocEntry { path, level: 0, text, lead }
            })
            .collect()
    } else {
        toc_entries(s, f)
    };
    if let Some(name) = f.arg('b') {
        let (start, end) = bookmarked(s, name)?;
        entries.retain(|e| start <= e.path && e.path <= end);
    }
    entries.retain(|e| !e.path.0.first().is_some_and(|top| own.contains(&(*top as usize))));
    Some(entries)
}

/// Rebuild the table in range `r` from its own instruction, in place: what comes before the field
/// in its first paragraph and after it in its last stays, and so does a section break inside it.
/// Returns the block it ends in.
fn rebuild(s: &mut Session, r: &FieldRange) -> Result<usize, CmdError> {
    let f = FieldCode::parse(&r.instr);
    let (first, last) = (r.start.path.last(), r.end.path.last());
    let Some(entries) = entries(s, &f, &(first..=last)) else { return Ok(last) };
    let figures = f.is_table_of_figures();

    // How the entries look now: each level's style, tabs and leader.
    let old: Vec<Paragraph> = s.doc.body.get(first..=last).unwrap_or_default().iter().filter_map(|b| b.as_para()).cloned().collect();
    let style = |level: u8| if figures { FIGURES_STYLE.to_string() } else { format!("TOC{}", level.saturating_add(1)) };
    let tabs_of = |style: &str| {
        let entry = old.iter().find(|p| p.props.style.as_deref() == Some(style) && p.text.contains('\t'))?;
        let direct = entry.props.tabs.clone()?;
        direct.iter().any(|t| !matches!(t.align, TabAlign::Right)).then_some(direct)
    };
    let leader = old
        .iter()
        .filter_map(|p| p.props.tabs.as_ref())
        .find_map(|t| t.iter().rev().find(|t| matches!(t.align, TabAlign::Right)))
        .map_or(TabLeader::Dot, |t| t.leader);
    for level in entries.iter().map(|e| e.level).collect::<std::collections::BTreeSet<_>>() {
        crate::cmd::para::ensure_builtin_style(s, &style(level));
    }
    // Every page number is a field that follows its heading, as Word writes it.
    let mut marks = Vec::with_capacity(entries.len());
    for e in &entries {
        let lead = s.doc.para(StoryRef::Body, &e.path).map_or(0, |p| p.text.bytes().take_while(|b| *b == 0x0C).count());
        marks.push(bookmark_heading(s, &e.path, lead)?);
    }

    // Take the old entries out. Word ends the field in a paragraph of its own after the entries:
    // that one stays as it is. Otherwise what follows the field keeps its paragraph.
    let width = OBJ.len_utf8();
    let blank = |t: &str| t.chars().all(|c| c == OBJ || c.is_whitespace());
    let own_end = last > first && s.doc.para_at(&r.end).and_then(|p| p.text.get(..r.end.off)).is_some_and(|t| t.chars().all(|c| c == OBJ));
    let blocks_before = s.doc.body.len();
    let mut tail = None;
    let mut section = None;
    if !own_end {
        let end = s.doc.para_mut(StoryRef::Body, &r.end.path)?;
        tail = Some(end.split_off(r.end.off)?);
    }
    let mut head = s.doc.para(StoryRef::Body, &r.start.path).cloned().ok_or_else(|| CmdError::Failed("the table is gone".into()))?;
    let code_props = head.props_of_char(r.start.off).clone();
    if let Some(taken) = take_breaks(s, first..last + usize::from(!own_end))? {
        section = Some(taken);
    }
    if let Some(mut own) = tail.as_mut().and_then(|t| t.section.take()) {
        if let Some(inside) = &section {
            own.absorb(inside);
        }
        section = Some(own);
    }
    head.section = None;
    let after_head = head.split_off(r.start.off)?;
    let start_mark = after_head.object_at(0).cloned().ok_or_else(|| CmdError::Failed("the table is gone".into()))?;
    for i in (first..last + usize::from(!own_end)).rev() {
        s.doc.remove_block(StoryRef::Body, &Path::top(i))?;
    }
    let mut at = first;
    // Text before the field is the document's, not an entry's; markers go into the first entry.
    if !blank(&head.text) {
        s.doc.insert_block(StoryRef::Body, &Path::top(at), Block::Para(std::mem::replace(&mut head, Paragraph::new())))?;
        at += 1;
    }

    // The new entries, with a page number to be filled in once the pages are laid out with them.
    let column = match &section {
        Some(own) => column_width(own),
        None => s.doc.sections().get(s.doc.section_index_of(at)).map_or_else(|| column_width(&crate::cmd::page::sect(s)), |(_, x)| column_width(x)),
    };
    let hidden = f.has('n').then(|| f.arg('n').and_then(super::level_range).unwrap_or((1, 9)));
    let sep = f.arg('p').unwrap_or("\t").to_string();
    let count = entries.len();
    let mut numbered: Vec<(usize, usize)> = Vec::new();
    for (k, (e, mark)) in entries.iter().zip(&marks).enumerate() {
        let show_page = hidden.is_none_or(|(a, b)| !(a..=b).contains(&e.level.saturating_add(1)));
        let link = f.has('h').then(|| format!("#{mark}"));
        let page = if show_page { EntryPage::Field { instr: format!("PAGEREF {mark} \\h"), result: "1".into() } } else { EntryPage::Hidden };
        let style = style(e.level);
        let tabs = tabs_of(&style);
        let mut p = entry_paragraph(s, &e.text, EntryLook { style, link, sep: &sep, page, tabs, width: column, leader })?;
        if show_page {
            numbered.push((k, p.len() - width));
        }
        if k == 0 {
            p.insert_object(0, start_mark.clone(), &code_props)?;
            if let Some(n) = numbered.last_mut().filter(|n| n.0 == 0) {
                n.1 += width;
            }
            if !head.is_empty() {
                let before = head.len();
                let mut first_entry = std::mem::replace(&mut head, Paragraph::new());
                first_entry.props = p.props.clone();
                first_entry.mark = p.mark.clone();
                first_entry.append(p);
                p = first_entry;
                if let Some(n) = numbered.last_mut().filter(|n| n.0 == 0) {
                    n.1 += before;
                }
            }
        }
        s.doc.insert_block(StoryRef::Body, &Path::top(at + k), Block::Para(p))?;
    }
    if count == 0 {
        // Nothing to list: an empty table, still there for when there is.
        let mut p = head;
        p.props.style = Some(style(0));
        p.insert_object(p.len(), start_mark, &code_props)?;
        s.doc.insert_block(StoryRef::Body, &Path::top(at), Block::Para(p))?;
    }
    let mut end = at + count.max(1) - 1;
    match tail {
        // Text after the field stays in a paragraph of its own, with what it held.
        Some(mut rest) => {
            let follows = rest.split_off(width)?;
            let closing = s.doc.para_mut(StoryRef::Body, &Path::top(end))?;
            closing.append(rest);
            if blank(&follows.text) && follows.objects.iter().all(InlineObject::is_marker) {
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

    // What was below the table has moved with its new length.
    let (before, after) = (blocks_before, s.doc.body.len());
    let moved = |top: u32| {
        if top as usize > last { u32::try_from((top as usize + after).saturating_sub(before)).unwrap_or(top) } else { top }
    };
    let shift = |mut p: Pos| {
        if p.story == StoryRef::Body
            && let Some(top) = p.path.0.first_mut()
        {
            if (first..=last).contains(&(*top as usize)) {
                return Pos::body(at, 0);
            }
            *top = moved(*top);
        }
        p
    };
    s.sel = Selection { anchor: shift(s.sel.anchor.clone()), focus: shift(s.sel.focus.clone()) };
    s.clamp_selection();

    s.touch();
    let layout = s.page_layout();
    let formats = page_formats(s);
    for (k, off) in numbered {
        let Some(e) = entries.get(k) else { continue };
        let mut path = e.path.clone();
        if let Some(top) = path.0.first_mut() {
            *top = moved(*top);
        }
        let Some((_, n, format)) = page_at(&layout, &formats, &Pos { story: StoryRef::Body, path, off: e.lead }) else { continue };
        let p = s.doc.para_mut(StoryRef::Body, &Path::top(at + k))?;
        if let Some(InlineObject::Field { result, .. }) = p.object_at_mut(off) {
            *result = page_text(n, format);
        }
        p.touch();
    }
    s.touch();
    Ok(end)
}

/// The body's tables of contents and of figures held as a range field, in document order.
fn tables(s: &Session) -> Vec<FieldRange> {
    s.doc.field_ranges(StoryRef::Body).into_iter().filter(|r| top_level(r) && FieldCode::parse(&r.instr).name == "TOC").collect()
}

/// Insert another table of contents, or a table of figures, at the caret, below the table the caret is in, with its title
/// in a paragraph of its own above it.
pub(crate) fn insert(s: &mut Session, at: &Pos, title: &str, instr: &str, leader: TabLeader) -> Result<(), CmdError> {
    let inside = toc_range(s)
        .into_iter()
        .chain(tables(s).iter().map(|r| (r.start.path.last(), r.end.path.last())))
        .find(|(a, b)| (*a..=*b).contains(&at.path.last()));
    let i = match inside {
        Some((_, end)) => end + 1,
        None if at.off == 0 => at.path.last(),
        None => s.doc.split_paragraph(at)?.path.last(),
    };
    let replaced = inside.is_none() && s.doc.body.get(i).and_then(|b| b.as_para()).is_some_and(|p| p.is_empty() && p.section.is_none());
    let mut i = i;
    if !title.is_empty() {
        crate::cmd::para::ensure_builtin_style(s, "TOCHeading");
        let head = Paragraph::with_text(title, CharProps::default()).styled("TOCHeading");
        s.doc.insert_block(StoryRef::Body, &Path::top(i), Block::Para(head))?;
        i += 1;
    }
    let figures = FieldCode::parse(instr).is_table_of_figures();
    let style = if figures { FIGURES_STYLE } else { "TOC1" };
    crate::cmd::para::ensure_builtin_style(s, style);
    let mut table = Paragraph::new().styled(style);
    table.props.tabs = Some(vec![TabStop { pos: 0.0, align: TabAlign::Right, leader }]);
    let props = CharProps::default();
    table.insert_object(0, InlineObject::FieldStart { instr: instr.to_string(), locked: false, dirty: false }, &props)?;
    table.insert_object(OBJ.len_utf8(), InlineObject::FieldEnd, &props)?;
    s.doc.insert_block(StoryRef::Body, &Path::top(i), Block::Para(table))?;
    s.touch();
    let start = Pos::body(i, 0);
    let end = match tables(s).into_iter().find(|r| r.start == start) {
        Some(r) => rebuild(s, &r)?,
        None => i,
    };
    // The empty paragraph the caret was in serves for typing on, as any paragraph below does.
    let below = s.doc.body.get(end + 1).and_then(|b| b.as_para());
    if !replaced
        && !below.is_some_and(|p| {
            !crate::cmd::citations::starts_generated_list(p) && !p.objects.iter().any(|o| matches!(o, InlineObject::FieldStart { .. }))
        })
    {
        s.doc.insert_block(StoryRef::Body, &Path::top(end + 1), Block::Para(Paragraph::new()))?;
        s.touch();
    }
    s.sel = Selection::caret(Pos::body(end + 1, 0));
    s.clamp_selection();
    Ok(())
}
