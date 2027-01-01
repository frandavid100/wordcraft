use super::Source;
use super::field::CiteRef;
use super::styles::{Cite, CiteStyle, Name, Names, style};
use super::words::Language;

/// Text with italic stretches: a bibliography entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rich(pub Vec<(String, bool)>);

impl Rich {
    fn push(&mut self, s: &str, italic: bool) {
        // A full stop never doubles up, nor follows a question mark: "M." + ". ", "Why?" + ".".
        let closed = self.last().is_some_and(|c| matches!(c, '.' | '?' | '!' | '…'));
        let s = if closed { s.strip_prefix('.').unwrap_or(s) } else { s };
        // (A field left out can leave the space before it and the one after.)
        let s = if self.last().is_none_or(|c| c == ' ') { s.trim_start_matches(' ') } else { s };
        if s.is_empty() {
            return;
        }
        match self.0.last_mut() {
            Some((text, i)) if *i == italic => text.push_str(s),
            _ => self.0.push((s.to_string(), italic)),
        }
    }

    fn last(&self) -> Option<char> {
        self.0.last().and_then(|(t, _)| t.chars().last())
    }

    pub fn plain(&self) -> String {
        self.0.iter().map(|(t, _)| t.as_str()).collect()
    }
}

/// A source's corporate author, when it has one: written as it is in place of the person names
/// (Word's Corporate Author, #4848).
pub(super) fn corporate(src: &Source) -> Option<&str> {
    Some(src.corporate.trim()).filter(|c| !c.is_empty())
}

/// Roles whose names stand in for an author in the sources that have none (a film, a patent).
const MAKERS: [&str; 9] = ["Director", "Artist", "Inventor", "Composer", "Performer", "Interviewee", "Writer", "Counsel", "Compiler"];

/// Who a source is listed under: its authors, else its editors (`true`), else who made it.
pub(super) fn people(src: &Source) -> (Vec<(String, String)>, bool) {
    let au = authors(&src.author);
    if !au.is_empty() || corporate(src).is_some() {
        return (au, false);
    }
    let editors = authors(&src.editor);
    if !editors.is_empty() {
        return (editors, true);
    }
    (MAKERS.iter().filter_map(|r| src.more.get(*r)).map(|n| authors(n)).find(|n| !n.is_empty()).unwrap_or_default(), false)
}

pub(super) fn authors(a: &str) -> Vec<(String, String)> {
    a.split(';')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(|x| match x.split_once(',') {
            Some((last, first)) => (last.trim().to_string(), first.trim().to_string()),
            None => match x.rsplit_once(' ') {
                Some((first, last)) => (last.trim().to_string(), first.trim().to_string()),
                None => (x.to_string(), String::new()),
            },
        })
        .collect()
}

/// "Alex Mei" → "A. M." (`dots`), or "A M" without them; "Jean-Paul" → "J.-P.".
fn initials(first: &str, dots: bool) -> String {
    let dot = if dots { "." } else { "" };
    let word = |w: &str| w.split('-').filter_map(|w| w.chars().next()).map(|c| format!("{c}{dot}")).collect::<Vec<_>>().join("-");
    first.split_whitespace().map(word).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

fn name(form: Name, last: &str, first: &str) -> String {
    let join = |a: String, sep: &str, b: String| if a.is_empty() || b.is_empty() { format!("{a}{b}") } else { format!("{a}{sep}{b}") };
    match form {
        Name::LastFirst => join(last.to_string(), ", ", first.to_string()),
        Name::FirstLast => join(first.to_string(), " ", last.to_string()),
        Name::LastInitials => join(last.to_string(), ", ", initials(first, true)),
        Name::InitialsLast => join(initials(first, true), " ", last.to_string()),
        Name::LastSpaceInitials => join(last.to_string(), " ", initials(first, true)),
        Name::UpperLastFirst => join(last.to_uppercase(), ", ", first.to_string()),
        Name::UpperLastBareInitials => join(last.to_uppercase(), " ", initials(first, false)),
    }
}

fn name_list(au: &[(String, String)], form: &Names, join: &dyn Fn(&str, &str) -> String) -> String {
    let cut = form.max > 0 && au.len() > form.max;
    let shown = if cut { au.get(..form.show).unwrap_or(au) } else { au };
    let written = |i: usize, (l, f): &(String, String)| name(if i == 0 { form.first } else { form.rest }, l, f);
    let parts: Vec<String> = shown.iter().enumerate().map(|(i, a)| written(i, a)).collect();
    if cut {
        let list = parts.join(form.sep);
        return match au.last() {
            Some(last) if form.ellipsis => format!("{list}, … {}", written(1, last)),
            _ => format!("{list}{}", form.et_al),
        };
    }
    match parts.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] => format!("{a}{}{b}", join(form.two, b)),
        [init @ .., z] => format!("{}{}{z}", init.join(form.sep), join(form.last, z)),
    }
}

/// Fill `template` into a text. Returns false when a field asked for, outside an inner group, is
/// empty.
fn fill(chars: &mut std::iter::Peekable<std::str::Chars>, field: &dyn Fn(&str) -> String, italic: &mut bool, out: &mut Rich) -> bool {
    let mut whole = true;
    let mut text = String::new();
    while let Some(c) = chars.next() {
        if matches!(c, '⟦' | '⟧' | '{' | '*') && !text.is_empty() {
            out.push(&std::mem::take(&mut text), *italic);
        }
        match c {
            '*' => *italic = !*italic,
            '⟧' => return whole,
            '⟦' => {
                let (mut inner, was) = (out.clone(), *italic);
                if fill(chars, field, italic, &mut inner) {
                    *out = inner;
                } else {
                    *italic = was;
                }
            }
            '{' => {
                let key: String = chars.by_ref().take_while(|c| *c != '}').collect();
                if let Some(wanted) = key.strip_prefix('+') {
                    whole &= !field(wanted).is_empty();
                } else if let Some(unwanted) = key.strip_prefix('-') {
                    whole &= field(unwanted).is_empty();
                } else {
                    let value = key.split('|').map(field).find(|v| !v.is_empty()).unwrap_or_default();
                    whole &= !value.is_empty();
                    out.push(&value, *italic);
                }
            }
            c => text.push(c),
        }
    }
    if !text.is_empty() {
        out.push(&text, *italic);
    }
    whole
}

fn render(template: &str, field: &dyn Fn(&str) -> String) -> Rich {
    let mut out = Rich::default();
    fill(&mut template.chars().peekable(), field, &mut false, &mut out);
    if let Some((text, _)) = out.0.last_mut() {
        text.truncate(text.trim_end().len());
    }
    out
}

/// `p.` or `pp.` before `pages`, unless they already say what they are ("párr. 3", "cap. 2").
fn page_label<'a>(pages: &str, words: &'a (String, String)) -> &'a str {
    if pages.trim_start().starts_with(|c: char| c.is_alphabetic() && !is_roman(pages)) {
        ""
    } else if pages.contains(['-', '–', ',', ';']) {
        &words.1
    } else {
        &words.0
    }
}

/// Front matter pages: `iv`, `x–xii`.
fn is_roman(pages: &str) -> bool {
    pages.split(['-', '–', ',', ';', ' ']).all(|w| w.chars().all(|c| matches!(c.to_ascii_lowercase(), 'i' | 'v' | 'x' | 'l' | 'c' | 'd' | 'm')))
}

fn labelled(pages: &str, lang: Language) -> String {
    let pages = pages.trim();
    if pages.is_empty() {
        return String::new();
    }
    let words = (format!("{} ", lang.word("p.")), format!("{} ", lang.word("pp.")));
    format!("{}{pages}", page_label(pages, &words))
}

/// How a source is cited: its number in numbered styles, the letter that tells it from another of
/// the same author and year, and whether its title is needed to tell it from another of theirs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mark {
    pub number: usize,
    pub letter: String,
    pub with_title: bool,
}

/// The name a source is cited by.
pub(super) fn cited_name(src: &Source, st: &CiteStyle, lang: Language) -> String {
    if let Some(c) = corporate(src) {
        return c.to_string();
    }
    let (au, _) = people(src);
    let lasts: Vec<&str> = au.iter().map(|a| a.0.as_str()).collect();
    let join = |text: &str, next: &str| if st.localized_and { lang.join(text, next) } else { text.to_string() };
    match lasts.as_slice() {
        [] => String::new(),
        [one] => (*one).to_string(),
        [first, ..] if lasts.len() >= st.et_al_from.max(2) => format!("{first}{}", st.et_al),
        [a, b] => format!("{a}{}{b}", join(st.two, b)),
        [init @ .., z] => format!("{}{}{z}", init.join(", "), join(st.last, z)),
    }
}

fn short_title(src: &Source) -> &str {
    src.more.get("ShortTitle").map(|t| t.trim()).filter(|t| !t.is_empty()).unwrap_or(src.title.trim())
}

/// The year as a style shows it, with the letter that tells it from another.
fn year_of(src: &Source, letter: &str, lang: Language) -> String {
    let year = src.year.trim();
    match (year.is_empty(), letter.is_empty()) {
        (true, true) => lang.word("n.d.").to_string(),
        (true, false) => format!("{}-{letter}", lang.word("n.d.")),
        _ => format!("{year}{letter}"),
    }
}

/// One source of a citation, without the brackets.
fn cite_one(src: &Source, st: &CiteStyle, mark: &Mark, r: &CiteRef, lang: Language) -> String {
    let who = cited_name(src, st, lang);
    let title = short_title(src);
    let named = !who.is_empty();
    let who = match (named, r.no_author, r.no_title) {
        (true, false, _) => who,
        (false, _, false) => title.to_string(),
        _ => String::new(),
    };
    let volume = if r.volume.is_empty() { String::new() } else { format!("{} {}", lang.word("Vol."), r.volume) };
    let mut parts: Vec<String> = Vec::new();
    let text = match st.cite {
        Cite::AuthorPage => {
            parts.push(who);
            if named && !r.no_title && mark.with_title {
                parts.push(title.to_string());
            }
            parts.retain(|p| !p.is_empty());
            let mut text = parts.join(", ");
            let place = match (r.volume.is_empty(), r.pages.is_empty()) {
                (true, _) => r.pages.clone(),
                (false, true) => volume,
                (false, false) => format!("{}: {}", r.volume, r.pages),
            };
            if !text.is_empty() && !place.is_empty() {
                text.push(' ');
            }
            text + &place
        }
        Cite::AuthorDate { year_sep, label } => {
            let year = if r.no_year { String::new() } else { year_of(src, &mark.letter, lang) };
            let head = if who.is_empty() || year.is_empty() { format!("{who}{year}") } else { format!("{who}{year_sep}{year}") };
            parts.push(head);
            parts.push(volume);
            parts.push(if label { labelled(&r.pages, lang) } else { r.pages.clone() });
            parts.retain(|p| !p.is_empty());
            parts.join(", ")
        }
        Cite::Number { label, .. } => {
            parts.push(mark.number.to_string());
            parts.push(volume);
            parts.push(if label { labelled(&r.pages, lang) } else { r.pages.clone() });
            parts.retain(|p| !p.is_empty());
            parts.join(", ")
        }
    };
    let glue = |a: &str, b: &str| match (a.is_empty(), b.is_empty()) {
        (false, false) if !a.ends_with(' ') && !b.starts_with([' ', ',', ';', '.', ':']) => format!("{a} {b}"),
        _ => format!("{a}{b}"),
    };
    glue(&glue(&r.prefix, &text), &r.suffix)
}

/// The in-text citation of several sources: `(Rivera, 2021; Chen, 2020, p. 4)`, `[1], [3, p. 4]`.
pub(super) fn cite_all(items: &[(&Source, Mark, CiteRef)], st: &CiteStyle, lang: Language) -> String {
    let each: Vec<String> = items.iter().map(|(src, mark, r)| cite_one(src, st, mark, r, lang)).filter(|t| !t.is_empty()).collect();
    if each.is_empty() {
        return String::new();
    }
    match st.cite {
        Cite::Number { open, close, each: true, .. } => each.iter().map(|t| format!("{open}{t}{close}")).collect::<Vec<_>>().join(", "),
        Cite::Number { open, close, .. } => format!("{open}{}{close}", each.join(if each.iter().any(|t| t.contains(',')) { "; " } else { ", " })),
        _ => format!("({})", each.join("; ")),
    }
}

/// In-text citation for a style; `n` is the source's number in numbered styles.
pub fn cite(src: &Source, style_name: &str, n: usize, pages: &str) -> String {
    let mark = Mark { number: n, ..Default::default() };
    cite_all(
        &[(src, mark, CiteRef { tag: src.tag.clone(), pages: pages.trim().to_string(), ..Default::default() })],
        style(style_name),
        Language::new(None),
    )
}

/// GB/T 7714 document type code: M book, J journal article, C proceedings, R report, D thesis,
/// EB/OL web page, Z other; "/OL" marks a source read online.
fn gb_type(src: &Source, kind: Kind) -> String {
    let code = match kind {
        Kind::Web => return "EB/OL".into(),
        Kind::Article => "J",
        Kind::Conference => "C",
        Kind::Report if is_thesis(src) => "D",
        Kind::Report => "R",
        Kind::Book | Kind::Section if matches!(src.kind.to_ascii_lowercase().as_str(), "book" | "booksection" | "") => "M",
        _ => "Z",
    };
    if src.url.is_empty() { code.into() } else { format!("{code}/OL") }
}

/// Which template a source takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Book,
    Section,
    Article,
    Web,
    Report,
    Conference,
}

fn kind_of(src: &Source) -> Kind {
    match src.kind.to_ascii_lowercase().as_str() {
        "booksection" | "chapter" => Kind::Section,
        "article" | "journal" | "journalarticle" | "periodical" | "articleinaperiodical" => Kind::Article,
        "website" | "web" | "site" | "internetsite" | "documentfrominternetsite" | "electronicsource" => Kind::Web,
        "report" | "thesis" => Kind::Report,
        "conference" | "proceedings" | "conferenceproceedings" => Kind::Conference,
        _ if !src.journal.is_empty() => Kind::Article,
        _ => Kind::Book,
    }
}

/// Whether a report is a thesis, by the kind of report it says it is.
pub fn is_thesis(src: &Source) -> bool {
    let kind = src.more.get("ThesisType").map(|k| k.to_lowercase()).unwrap_or_default();
    src.kind.eq_ignore_ascii_case("thesis")
        || ["thesis", "tesis", "tesi", "tese", "thèse", "dissertation", "trabajo fin", "trabajo de fin", "treball"].iter().any(|w| kind.contains(w))
}

/// Year, month and day of an access date (`2024-5-17`, `2024-May-17`).
fn accessed(src: &Source) -> (String, String, String) {
    let mut parts = src.accessed.trim().splitn(3, ['-', '/']).map(|p| p.trim().to_string());
    let (a, b, c) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    (a, b, c)
}

/// The DOI as a link, when it is one and not another standard number, else the address.
fn link(src: &Source) -> String {
    let doi = src.doi.trim();
    let bare = doi.to_ascii_lowercase().find("10.").filter(|i| *i == 0 || doi.to_ascii_lowercase().contains("doi")).and_then(|i| doi.get(i..));
    bare.map_or_else(|| src.url.trim().to_string(), |d| format!("https://doi.org/{d}"))
}

/// The bibliography entry of `src`.
pub(super) fn entry_rich(src: &Source, st: &CiteStyle, mark: &Mark, lang: Language) -> Rich {
    let kind = kind_of(src);
    let join = |text: &str, next: &str| if st.localized_and { lang.join(text, next) } else { text.to_string() };
    let (au, edited) = people(src);
    let more = |k: &str| src.more.get(k).map(|v| v.trim().to_string()).unwrap_or_default();
    let first = |keys: &[&str]| keys.iter().map(|k| more(k)).find(|v| !v.is_empty()).unwrap_or_default();
    let eds = |n: usize| lang.word(if n > 1 { "Eds." } else { "Ed." }).to_string();
    let maker = || {
        let publisher = src.publisher.trim();
        if publisher.is_empty() {
            first(&["Institution", "ProductionCompany", "Distributor", "Broadcaster", "Theater"])
        } else {
            publisher.to_string()
        }
    };
    let place = || {
        [src.city.trim().to_string(), more("StateProvince"), more("CountryRegion")]
            .into_iter()
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    };
    // The book's or proceedings' editors, unless the source is already listed under them.
    let inner = || {
        if edited {
            Vec::new()
        } else {
            authors(if src.editor.trim().is_empty() { src.more.get("BookAuthor").map_or("", |v| v) } else { &src.editor })
        }
    };
    let year_only = || if src.year.trim().is_empty() && st.name != "MLA" { lang.word("n.d.").to_string() } else { src.year.trim().to_string() };
    let field = |key: &str| -> String {
        if let Some(word) = key.strip_prefix('%') {
            return lang.word(word).to_string();
        }
        match key {
            "n" => mark.number.to_string(),
            "names" => {
                let list = corporate(src).map_or_else(|| name_list(&au, &st.names, &join), str::to_string);
                if edited { format!("{list} ({})", eds(au.len())) } else { list }
            }
            "year" => year_of(src, &mark.letter, lang),
            "year-only" => year_only(),
            // With the month and the day in what comes out on a day (APA's "2020, March 22").
            "date" => {
                let year = year_of(src, &mark.letter, lang);
                let dated = kind == Kind::Web || src.kind.eq_ignore_ascii_case("periodical") || (kind == Kind::Article && !src.day.trim().is_empty());
                let md = if dated && !src.year.trim().is_empty() { lang.day_month(&src.day, &src.month, false) } else { String::new() };
                if md.is_empty() { year } else { format!("{year}, {md}") }
            }
            "long-date" => {
                if src.year.trim().is_empty() {
                    year_only()
                } else {
                    lang.date(src.year.trim(), &src.month, &src.day, true)
                }
            }
            "long-date-only" => lang.date(src.year.trim(), &src.month, &src.day, true),
            "month-day" => lang.day_month(&src.day, &src.month, false),
            "month" => lang.month(&src.month),
            "title" => src.title.trim().to_string(),
            "city" => place(),
            "maker" => maker(),
            "pub" => [place(), maker()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(": "),
            "journal" => {
                let journal = src.journal.trim();
                if journal.is_empty() { first(&["PeriodicalTitle", "PublicationTitle"]) } else { journal.to_string() }
            }
            "container" => {
                let book = first(&["BookTitle", "PublicationTitle", "AlbumTitle", "BroadcastTitle"]);
                if book.is_empty() { src.journal.trim().to_string() } else { book }
            }
            "conference" => more("ConferenceName"),
            "site" => first(&["InternetSiteTitle", "ProductionCompany"]),
            "kind" => first(&["ThesisType", "Medium"]),
            "thesis" => {
                if is_thesis(src) {
                    "1".into()
                } else {
                    String::new()
                }
            }
            "volume" => src.volume.trim().to_string(),
            "issue" => src.issue.trim().to_string(),
            "pages" => src.pages.trim().to_string(),
            "pp" => labelled(&src.pages, lang),
            "edition" => lang.edition(&src.edition),
            "editors" => name_list(&inner(), &Names { first: st.names.rest, max: 0, ..st.names }, &join),
            // "A. Rivera (Ed.)", "A. Rivera (Ed.)" of the sixth edition and "RIVERA, A. (ed.)".
            "in-editors" | "in-editors-plain" => {
                let list = inner();
                let form = Names { first: Name::InitialsLast, rest: Name::InitialsLast, max: 0, ..st.names };
                let names = name_list(&list, &form, &join);
                match (names.is_empty(), src.editor.trim().is_empty()) {
                    (true, _) => String::new(),
                    (_, true) => names,
                    _ => format!("{names} ({})", eds(list.len())),
                }
            }
            "in-editors-last" => {
                let list = inner();
                let names = name_list(&list, &Names { max: 0, ..st.names }, &join);
                match (names.is_empty(), src.editor.trim().is_empty()) {
                    (true, _) => String::new(),
                    (_, true) => names,
                    _ => format!("{names}, {}", eds(list.len()).to_lowercase()),
                }
            }
            "editors-short" => {
                let list = inner();
                let names = name_list(&list, &st.names, &join);
                if names.is_empty() { names } else { format!("{names}, {}", eds(list.len())) }
            }
            "url" => src.url.trim().to_string(),
            "link" => link(src),
            "accessed" | "accessed-day" => {
                let (y, m, d) = accessed(src);
                lang.date(&y, &m, &d, key == "accessed-day")
            }
            "accessed-iso" => {
                let (y, m, d) = accessed(src);
                [y, m, d].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("-")
            }
            "type" => gb_type(src, kind),
            _ => String::new(),
        }
    };
    let template = match kind {
        Kind::Book => st.book,
        Kind::Section => st.section,
        Kind::Article => st.article,
        Kind::Web => st.web,
        Kind::Report => st.report,
        Kind::Conference => st.conference,
    };
    render(template, &field)
}

/// Bibliography entry for a style; `n` is the source's number in numbered styles.
pub fn entry(src: &Source, style_name: &str, n: usize) -> String {
    entry_rich(src, style(style_name), &Mark { number: n, ..Default::default() }, Language::new(None)).plain()
}
