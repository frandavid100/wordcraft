use super::field::{CiteField, CiteRef};
use super::generated::update_generated;
use super::render::{Mark, authors, cite_all, cited_name, corporate, people};
use super::styles::{CiteStyle, Order, find_style, style};
use super::words::Language;
use super::{
    CmdError, CmdResult, Document, InlineObject, OBJ, Path, Pos, Selection, Session, Source, StoryRef, Value, delete_selection, json, p, sort_key,
};

/// The tag a new source gets, as Word makes it: the first three letters of the first author's
/// name and the last two digits of the year (`Smi20`), with `1`, `2`… added while it is taken.
fn auto_tag(doc: &Document, src: &Source) -> String {
    let base = auto_tag_base(src);
    let taken = |t: &str| doc.sources.iter().any(|x| x.tag == t);
    if !taken(&base) {
        return base;
    }
    (1u32..).map(|n| format!("{base}{n}")).find(|t| !taken(t)).unwrap_or(base)
}

/// The author of a source for matching untagged entries: the corporate author (which takes the
/// author's place when a source is saved), else the author, else the editor.
#[cfg(not(target_arch = "wasm32"))]
fn by_author(x: &Source) -> &str {
    [x.corporate.trim(), x.author.as_str(), x.editor.as_str()].into_iter().find(|w| !w.is_empty()).unwrap_or_default()
}

/// The stem of a new source's tag, before `1`, `2`… are added while it is taken: the first three
/// alphanumerics of the first author's name or the corporate author (nothing of the author's,
/// `Src`) and the last two digits of the year.
fn auto_tag_base(src: &Source) -> String {
    let first = corporate(src).map(str::to_string).or_else(|| authors(&src.author).first().map(|x| x.0.clone())).unwrap_or_default();
    let name: String = first.chars().filter(|c| c.is_alphanumeric()).take(3).collect();
    let name = if name.is_empty() { "Src".to_string() } else { name };
    let digits: Vec<char> = src.year.chars().filter(char::is_ascii_digit).collect();
    let year: String = digits.get(digits.len().saturating_sub(2)..).unwrap_or_default().iter().collect();
    format!("{name}{year}")
}

/// Manage Sources: applies `add`, `remove` and `import` (in that order) and returns the
/// document's sources. `import` reads a Word bibliography file (`b:Sources`, #2640).
pub(super) fn sources(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(a) = v.get("add") {
        add_source(s, a)?;
    }
    if let Some(t) = p::str(v, "remove") {
        let was = current(s);
        s.doc.sources.retain(|x| x.tag != t);
        carry(s, &was)?;
    }
    if let Some(path) = p::str(v, "import") {
        import_sources(s, path)?;
    }
    Ok(serde_json::to_value(&s.doc.sources).unwrap_or(Value::Null))
}

/// Adds a source, or edits the one with its tag, and returns that tag (#7443).
fn add_source(s: &mut Session, a: &Value) -> Result<String, CmdError> {
    let mut src: Source = serde_json::from_value(a.clone()).map_err(|e| CmdError::Params(e.to_string()))?;
    // A new source's tag is made from its author and year; an edit keeps the tag it has.
    if src.tag.is_empty() {
        src.tag = auto_tag(&s.doc, &src);
    }
    let tag = src.tag.clone();
    // Edit Source keeps the source's place in the list and refreshes its citations.
    match s.doc.sources.iter().position(|x| x.tag == src.tag) {
        Some(i) => {
            let was = current(s);
            if let Some(x) = s.doc.sources.get_mut(i) {
                // An edit that doesn't name what else the source has leaves it.
                if a.get("more").is_none() {
                    src.more = std::mem::take(&mut x.more);
                }
                if a.get("translator").is_none() {
                    src.translator = std::mem::take(&mut x.translator);
                }
                *x = src;
            }
            carry(s, &was)?;
        }
        None => {
            let was = current(s);
            s.doc.sources.push(src);
            carry(s, &was)?;
        }
    }
    s.touch();
    Ok(tag)
}

/// The largest bibliography sources file imported from disk.
#[cfg(not(target_arch = "wasm32"))]
const MAX_SOURCES_FILE: u64 = 32 << 20;

/// Import the sources of a Word bibliography file (`b:Sources`: Word's own `Sources.xml`) into
/// this document (#2640). A tag already here is left alone — an import never overwrites an
/// edited source; a source with no tag is matched to an existing one by title and author, and
/// otherwise gets a tag the way a new source does.
fn import_sources(s: &mut Session, path: &str) -> Result<(), CmdError> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (s, path);
        return Err(CmdError::Failed("reading files by path isn't available on the web".into()));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        // Through `io`, which keeps automation inside its read root (#769).
        let bytes = crate::io::read_file_capped(path, MAX_SOURCES_FILE, "sources file").map_err(CmdError::Failed)?;
        let file = wordcraft_docx::read_sources(&bytes).map_err(|e| CmdError::Failed(e.to_string()))?;
        let mut added = false;
        // The tags and (title, author-or-editor) keys already here, once: an import of thousands
        // of untagged sources must not rescan the list per source. Tags follow `auto_tag`: the
        // stem, then 1, 2… while taken.
        let mut tags: std::collections::HashSet<String> = s.doc.sources.iter().map(|x| x.tag.clone()).collect();
        let mut keys: std::collections::HashSet<(String, String)> =
            s.doc.sources.iter().map(|x| (x.title.clone(), by_author(x).to_string())).collect();
        let mut next: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
        for mut src in file.sources {
            if s.doc.sources.len() >= wordcraft_docx::MAX_SOURCES {
                break;
            }
            if src.tag.is_empty() {
                // A source with no tag is matched to one already here by its title and author (or
                // editor), as repeated parts of a document are; otherwise it gets a tag the way a
                // new source does.
                if keys.contains(&(src.title.clone(), by_author(&src).to_string())) {
                    continue;
                }
                let base = auto_tag_base(&src);
                let n = next.entry(base.clone()).or_insert(0);
                let mut tag = if *n == 0 { base.clone() } else { format!("{base}{}", *n) };
                while tags.contains(&tag) {
                    *n += 1;
                    tag = format!("{base}{}", *n);
                }
                *n = n.saturating_add(1);
                src.tag = tag;
            }
            if !tags.insert(src.tag.clone()) {
                continue;
            }
            keys.insert((src.title.clone(), by_author(&src).to_string()));
            s.doc.sources.push(src);
            added = true;
        }
        if added {
            s.touch();
        }
        Ok(())
    }
}

/// Inserts a citation, or edits the one at the caret (`edit`): one source (`tag` or `source`, with
/// `pages`) or several (`items`).
pub(super) fn citation(s: &mut Session, v: &Value) -> CmdResult {
    let edited = if p::bool(v, "edit").unwrap_or(false) {
        Some(citation_at(s, &s.sel.focus.clone()).ok_or_else(|| CmdError::Params("there is no citation at the caret".into()))?)
    } else {
        None
    };
    // The source just added or edited is the one cited when no `tag` is given, wherever it sits
    // in the list (#7443).
    let added = match v.get("source") {
        Some(a) => Some(add_source(s, a)?),
        None => None,
    };
    let items: Vec<CiteRef> = match v.get("items") {
        Some(list) => serde_json::from_value(list.clone()).map_err(|e| CmdError::Params(e.to_string()))?,
        None => match (p::str(v, "tag"), added) {
            (Some(t), _) => vec![CiteRef { tag: t.to_string(), pages: p::str(v, "pages").unwrap_or("").to_string(), ..Default::default() }],
            (None, Some(t)) => vec![CiteRef { tag: t, pages: p::str(v, "pages").unwrap_or("").to_string(), ..Default::default() }],
            (None, None) => return Err(CmdError::Params("give `tag`, `items` or `source`".into())),
        },
    };
    let Some(tag) = items.first().map(|x| x.tag.clone()) else { return Err(CmdError::Params("a citation needs a source".into())) };
    if let Some(unknown) = items.iter().find(|x| !s.doc.sources.iter().any(|src| src.tag == x.tag)) {
        return Err(CmdError::Params(format!("no source `{}`", unknown.tag)));
    }
    let was = current(s);
    match edited {
        Some((at, mut field)) => {
            field.items = items;
            let para = s.doc.para_mut(at.story, &at.path)?;
            if let Some(InlineObject::Field { instr, result, .. }) = para.object_at_mut(at.off) {
                *instr = field.to_instr();
                let space: String = result.chars().take_while(|c| c.is_whitespace()).collect();
                *result = space;
            }
            para.touch();
            s.touch();
            s.sel = Selection::caret(Pos { off: at.off + OBJ.len_utf8(), ..at });
        }
        None => {
            let props = s.typing_props();
            let at = delete_selection(s)?;
            let lang = crate::cmd::default_lang(s);
            let field = CiteField { items, lcid: lang.as_deref().and_then(super::words::lcid), rest: String::new() };
            // Word puts the space before a citation in the citation.
            let before = s.doc.para_at(&at).and_then(|p| p.text.get(..at.off)?.chars().last());
            let space = if before.is_some_and(|c| c.is_alphanumeric() || matches!(c, '”' | '’' | '"' | '»' | ')' | '%')) { " " } else { "" };
            let end = s.doc.insert_object(
                &at,
                InlineObject::Field { instr: field.to_instr(), result: space.into(), locked: false, dirty: false, code: false, form: String::new() },
                &props,
            )?;
            s.sel = Selection::caret(end);
        }
    }
    // A new citation can change others: their numbers, or the letter after their year.
    carry(s, &was)?;
    Ok(json!({"tag": tag}))
}

/// The citation the caret is at, just before it or just after it.
pub fn citation_at(s: &Session, at: &Pos) -> Option<(Pos, CiteField)> {
    let p = s.doc.para_at(at)?;
    [Some(at.off), at.off.checked_sub(OBJ.len_utf8())].into_iter().flatten().find_map(|off| {
        if !p.text.is_char_boundary(off) {
            return None;
        }
        let InlineObject::Field { instr, .. } = p.object_at(off)? else { return None };
        Some((Pos { off, ..at.clone() }, CiteField::parse(instr)?))
    })
}

/// The text `items` are cited with, before it is in the document: in a numbered style, a source not
/// cited yet takes the number after those that are.
pub fn citation_text(s: &Session, items: &[CiteRef]) -> String {
    let st = style(&s.bib_style);
    let tag = crate::cmd::default_lang(s);
    let lang = Language::new(tag.as_deref());
    let marks = marks(&s.doc, st, &bib_order(&s.doc, st, tag), lang);
    let cited = if st.order == Order::Cited { cited_tags(&s.doc) } else { Vec::new() };
    let mut next = cited.len();
    let found: Vec<(&Source, Mark, CiteRef)> = items
        .iter()
        .filter_map(|r| {
            let i = s.doc.sources.iter().position(|x| x.tag == r.tag)?;
            let mut mark = marks.get(i)?.clone();
            if st.order == Order::Cited && !cited.contains(&r.tag) {
                next += 1;
                mark.number = next;
            }
            Some((s.doc.sources.get(i)?, mark, r.clone()))
        })
        .collect();
    cite_all(&found, st, lang)
}

/// What a list of sources shows of `tag`: who it is cited by and its year.
pub fn source_label(s: &Session, tag: &str) -> String {
    let st = style("APA");
    let lang = Language::new(crate::cmd::default_lang(s).as_deref());
    let Some(src) = s.doc.sources.iter().find(|x| x.tag == tag) else { return String::new() };
    [cited_name(src, st, lang), src.year.trim().to_string()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ")
}

/// The stories with text of their own, in the order a reader meets them: the body with its notes
/// and text boxes where their marks are, then headers and the rest.
fn reading_order(doc: &Document) -> Vec<(StoryRef, Path, usize, CiteField)> {
    struct Walk<'a> {
        doc: &'a Document,
        seen: std::collections::HashSet<u32>,
        out: Vec<(StoryRef, Path, usize, CiteField)>,
    }
    impl Walk<'_> {
        fn story(&mut self, story: StoryRef) {
            for path in self.doc.para_paths(story) {
                let Some(p) = self.doc.para(story, &path) else { continue };
                for (k, o) in p.objects.iter().enumerate() {
                    match o {
                        InlineObject::Field { instr, .. } => {
                            if let Some(f) = CiteField::parse(instr) {
                                self.out.push((story, path.clone(), k, f));
                            }
                        }
                        InlineObject::NoteRef { id, .. } => self.part(*id),
                        o => o.text_boxes().into_iter().for_each(|id| self.part(id)),
                    }
                }
            }
        }
        fn part(&mut self, id: u32) {
            if self.doc.parts.contains_key(&id) && self.seen.insert(id) {
                self.story(StoryRef::Part(id));
            }
        }
    }
    let mut w = Walk { doc, seen: Default::default(), out: Vec::new() };
    w.story(StoryRef::Body);
    for id in doc.parts.keys() {
        w.part(*id);
    }
    w.out
}

/// How often each source is cited, by tag.
pub fn citation_counts(doc: &Document) -> std::collections::HashMap<String, usize> {
    let mut counts = std::collections::HashMap::new();
    for (.., f) in reading_order(doc) {
        for item in f.items {
            *counts.entry(item.tag).or_insert(0) += 1;
        }
    }
    counts
}

/// Tags cited in the document, in order of first citation.
fn cited_tags(doc: &Document) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    reading_order(doc).into_iter().flat_map(|(.., f)| f.items).map(|x| x.tag).filter(|t| seen.insert(t.clone())).collect()
}

/// A source's place in an author-sorted bibliography: who it is listed under, else its title, then
/// its year and its title.
fn author_key(src: &Source) -> String {
    let (people, _) = people(src);
    let who = corporate(src).map(str::to_lowercase).unwrap_or_else(|| {
        people.iter().map(|(last, first)| format!("{} {}", last.to_lowercase(), first.to_lowercase())).collect::<Vec<_>>().join(" ")
    });
    if who.trim().is_empty() {
        format!("{} {}", src.title.to_lowercase(), src.year)
    } else {
        format!("{who} {} {}", src.year, src.title.to_lowercase())
    }
}

/// Indices into `doc.sources` in bibliography order: every source of the document, as Word lists
/// its current list. Sorted, or in order of first citation with those not cited at the end.
pub(super) fn bib_order(doc: &Document, st: &CiteStyle, lang: Option<String>) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..doc.sources.len()).collect();
    // Sorted in the document's language (Polish authors `Łukasiewicz` before `Mazur`).
    let key = |i: &usize, by_title: bool| {
        sort_key(&doc.sources.get(*i).map(|x| if by_title { x.title.clone() } else { author_key(x) }).unwrap_or_default(), lang.as_deref())
    };
    match st.order {
        Order::Author => idx.sort_by_cached_key(|i| key(i, false)),
        Order::Title => idx.sort_by_cached_key(|i| key(i, true)),
        Order::Cited => {
            let mut place = std::collections::HashMap::new();
            for (n, tag) in cited_tags(doc).into_iter().enumerate() {
                place.entry(tag).or_insert(n);
            }
            // Only the first source with a tag is the cited one.
            let mut taken = std::collections::HashSet::new();
            let places: Vec<usize> =
                doc.sources.iter().map(|x| place.get(&x.tag).copied().filter(|_| taken.insert(x.tag.as_str())).unwrap_or(usize::MAX)).collect();
            idx.sort_by_key(|i| places.get(*i).copied().unwrap_or(usize::MAX));
        }
    }
    idx
}

/// A letter for the `n`th of several: a, b… z, aa.
fn letter(n: usize) -> String {
    let c = char::from(b'a' + u8::try_from(n % 26).unwrap_or(0));
    if n < 26 { c.to_string() } else { format!("{}{c}", letter(n / 26 - 1)) }
}

/// Every source's [`Mark`], by its index: its number, and what tells it from others by the same
/// authors (a letter when the year is the same too, the title in a style that shows no year).
pub(super) fn marks(doc: &Document, st: &CiteStyle, order: &[usize], lang: Language) -> Vec<Mark> {
    let mut marks = vec![Mark::default(); doc.sources.len()];
    let mut same: std::collections::HashMap<(String, String), Vec<usize>> = std::collections::HashMap::new();
    for (n, &i) in order.iter().enumerate() {
        let (Some(src), Some(mark)) = (doc.sources.get(i), marks.get_mut(i)) else { continue };
        mark.number = n.saturating_add(1);
        let who = cited_name(src, st, lang);
        if !who.is_empty() && !st.numbered() {
            let year = if st.author_date() { src.year.trim().to_string() } else { String::new() };
            same.entry((who, year)).or_default().push(i);
        }
    }
    for group in same.into_values().filter(|g| g.len() > 1) {
        for (n, i) in group.into_iter().enumerate() {
            if let Some(mark) = marks.get_mut(i) {
                if st.author_date() {
                    mark.letter = letter(n);
                } else {
                    mark.with_title = true;
                }
            }
        }
    }
    marks
}

/// Whether the document's style is one of ours. Citations in another style (one of Word's users'
/// own style sheets) keep the text they have until the document is given a style.
pub(super) fn style_is_known(s: &Session) -> bool {
    s.doc.settings.bib_style.as_deref().map(str::trim).filter(|n| !n.is_empty()).is_none_or(|n| find_style(n).is_some())
}

/// Refresh CITATION results and generated lists.
pub fn update_citations(s: &mut Session) -> Result<(), CmdError> {
    refresh_citations(s)?;
    update_generated(s)
}

/// Put the sources of one citation in the order the style lists them: by name, or by number.
pub fn arrange(s: &Session, items: &mut [CiteRef]) {
    let order = bib_order(&s.doc, style(&s.bib_style), crate::cmd::default_lang(s));
    items.sort_by_cached_key(|item| order.iter().position(|&i| s.doc.sources.get(i).is_some_and(|x| x.tag == item.tag)).unwrap_or(usize::MAX));
}

/// What each CITATION field of the document should show, in reading order. Not one that cites a
/// source the document doesn't have.
fn rendered(s: &Session) -> Vec<(StoryRef, Path, usize, String)> {
    if s.doc.sources.is_empty() {
        return Vec::new();
    }
    let fields = reading_order(&s.doc);
    if fields.is_empty() {
        return Vec::new();
    }
    let st = style(&s.bib_style);
    let tag = crate::cmd::default_lang(s);
    let lang = Language::new(tag.as_deref());
    let order = bib_order(&s.doc, st, tag);
    let marks = marks(&s.doc, st, &order, lang);
    // Native data can repeat tags: the first source with a tag is the one cited.
    let mut by_tag: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for (i, source) in s.doc.sources.iter().enumerate() {
        by_tag.entry(source.tag.as_str()).or_insert(i);
    }
    // Its number is its tag's first place in the list.
    let mut numbers: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for (n, source) in order.iter().enumerate().filter_map(|(n, i)| Some((n, s.doc.sources.get(*i)?))) {
        numbers.entry(source.tag.as_str()).or_insert(n.saturating_add(1));
    }
    let mut out = Vec::with_capacity(fields.len());
    for (story, path, k, f) in fields {
        let items: Option<Vec<(&Source, Mark, CiteRef)>> = f
            .items
            .into_iter()
            .map(|r| {
                let i = *by_tag.get(r.tag.as_str())?;
                let mark = Mark { number: *numbers.get(r.tag.as_str())?, ..marks.get(i)?.clone() };
                Some((s.doc.sources.get(i)?, mark, r))
            })
            .collect();
        if let Some(items) = items {
            out.push((story, path, k, cite_all(&items, st, lang)));
        }
    }
    out
}

/// The citations and bibliographies that show what this engine writes, before a change to the
/// sources or the citations. The change is carried to these; the ones with another text (an
/// application's own, or one corrected by hand) stay until the document is updated.
pub(super) struct Current {
    citations: std::collections::HashSet<(String, String)>,
    bibliography: bool,
}

pub(super) fn current(s: &Session) -> Current {
    let mut citations = std::collections::HashSet::new();
    for (story, path, k, text) in rendered(s) {
        if let Some(InlineObject::Field { instr, result, .. }) = s.doc.para(story, &path).and_then(|p| p.objects.get(k))
            && result.trim_start() == text
        {
            citations.insert((instr.clone(), result.clone()));
        }
    }
    Current { citations, bibliography: super::bibliography::is_current(s) }
}

/// Carry a change to what was [`current`] before it. A numbered style numbers every citation.
pub(super) fn carry(s: &mut Session, was: &Current) -> Result<(), CmdError> {
    let all = style(&s.bib_style).numbered();
    refresh(s, |instr, result| all || was.citations.contains(&(instr.to_string(), result.to_string())))?;
    if was.bibliography { super::bibliography::update(s) } else { Ok(()) }
}

/// Refresh the results of the document's CITATION fields, wherever they are. One that is locked, or
/// that cites a source the document doesn't have, keeps its text.
pub(super) fn refresh_citations(s: &mut Session) -> Result<(), CmdError> {
    refresh(s, |_, _| true)
}

fn refresh(s: &mut Session, mut wanted: impl FnMut(&str, &str) -> bool) -> Result<(), CmdError> {
    let known = style_is_known(s);
    let updates = rendered(s);
    let mut i = 0;
    while let Some((story, path)) = updates.get(i).map(|(story, path, ..)| (*story, path.clone())) {
        let mut changes: Vec<(usize, String)> = Vec::new();
        let Some(p) = s.doc.para(story, &path) else { break };
        while let Some((_, _, k, text)) = updates.get(i).filter(|(st, p, ..)| *st == story && *p == path) {
            i += 1;
            if let Some(InlineObject::Field { instr, result, locked: false, .. }) = p.objects.get(*k) {
                // (The space before a citation can be its own.)
                let space: String = result.chars().take_while(|c| c.is_whitespace()).collect();
                let text = format!("{space}{text}");
                if *result != text && (result.trim().is_empty() || (known && wanted(instr, result))) {
                    changes.push((*k, text));
                }
            }
        }
        if changes.is_empty() {
            continue;
        }
        let para = s.doc.para_mut(story, &path)?;
        for (k, text) in changes {
            if let Some(InlineObject::Field { result, .. }) = para.objects.get_mut(k) {
                *result = text;
            }
        }
        para.touch();
    }
    Ok(())
}
