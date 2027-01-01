/// How a style orders its bibliography (and, for numbered styles, numbers its citations).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// Alphabetical by the first author's surname (the title when there is no author).
    Author,
    /// Alphabetical by title.
    Title,
    /// In order of first citation in the document.
    Cited,
}

/// How one author's name is written in a bibliography entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Name {
    /// Rivera, Alex
    LastFirst,
    /// Alex Rivera
    FirstLast,
    /// Rivera, A.
    LastInitials,
    /// A. Rivera
    InitialsLast,
    /// Rivera A.
    LastSpaceInitials,
    /// RIVERA, Alex
    UpperLastFirst,
    /// RIVERA A
    UpperLastBareInitials,
}

/// The author list of a bibliography entry.
#[derive(Clone, Copy, Debug)]
pub struct Names {
    /// The first author's form, and every later author's.
    pub first: Name,
    pub rest: Name,
    /// Between names; between exactly two; before the last of three or more. ` & ` and ` and ` are
    /// the document's language's word for it in the styles that translate it.
    pub sep: &'static str,
    pub two: &'static str,
    pub last: &'static str,
    /// List at most this many authors (0: list them all); with more, the first `show` and then
    /// `et_al`, or `, … ` and the last author with `ellipsis`.
    pub max: usize,
    pub show: usize,
    pub et_al: &'static str,
    pub ellipsis: bool,
}

/// The in-text citation.
#[derive(Clone, Copy, Debug)]
pub enum Cite {
    /// `(Who<year_sep>Year<pages_sep>p. Pages)`, or the pages alone without `label`.
    AuthorDate { year_sep: &'static str, label: bool },
    /// `(Who Pages)`.
    AuthorPage,
    /// `<open>n<close>`, every source in brackets of its own with `each`; with `label`, `p.` before
    /// the pages.
    Number { open: &'static str, close: &'static str, label: bool, each: bool },
}

/// A citation and bibliography style, as data.
///
/// Entry templates fill `{fields}` (see `render::Filler`): text between `⟦` and `⟧` is left out when
/// a field in it is empty, and groups nest; `{a|b}` is the first that isn't empty; `{+a}` and `{-a}`
/// show nothing and ask for `a` to be there or not; `{%word}` is a word in the document's language.
/// `*` turns italics on and off. A full stop never doubles up, nor follows a question mark.
#[derive(Debug)]
pub struct CiteStyle {
    /// The name shown in the style picker and stored in the session.
    pub name: &'static str,
    /// Lowercase letter/digit prefixes of Word's style names and style-sheet file names that mean
    /// this style (`gostname` matches "GOST - Name Sort"); the longest match wins.
    pub aliases: &'static [&'static str],
    pub cite: Cite,
    /// Joins two authors in a citation ("&" or "and"), and the last of several.
    pub two: &'static str,
    pub last: &'static str,
    /// Cite this many authors or more as "First et al.", with `et_al` after the first.
    pub et_al_from: usize,
    pub et_al: &'static str,
    /// The joining word and the dates follow the document's language, as the style's translations
    /// do. Word's own style sheets keep `&`.
    pub localized_and: bool,
    pub order: Order,
    pub names: Names,
    /// Entry templates by the type of source.
    pub book: &'static str,
    pub section: &'static str,
    pub article: &'static str,
    pub web: &'static str,
    pub report: &'static str,
    pub conference: &'static str,
    /// Default title of the bibliography, and whether it is "Works Cited" or "Bibliography".
    pub bib_title: &'static str,
}

impl CiteStyle {
    /// Numbered styles cite `[1]`/`(1)` and list entries without a hanging indent.
    pub fn numbered(&self) -> bool {
        matches!(self.cite, Cite::Number { .. })
    }

    /// Whether the same author and year of two sources are told apart with a letter (2020a).
    pub fn author_date(&self) -> bool {
        matches!(self.cite, Cite::AuthorDate { .. })
    }
}

const fn names(first: Name, rest: Name, sep: &'static str, two: &'static str, last: &'static str) -> Names {
    Names { first, rest, sep, two, last, max: 0, show: 0, et_al: "", ellipsis: false }
}

/// Every style, in picker order (alphabetical). Formats follow the published style guides'
/// rules for the source types WordCraft records, written in our own words.
pub static STYLES: [CiteStyle; 13] = [
    // The seventh edition, the current one.
    CiteStyle {
        name: "APA",
        aliases: &["apa7", "apaseventh"],
        cite: Cite::AuthorDate { year_sep: ", ", label: true },
        two: " & ",
        last: ", & ",
        et_al_from: 3,
        et_al: " et al.",
        localized_and: true,
        order: Order::Author,
        names: Names { max: 20, show: 19, ellipsis: true, ..names(Name::LastInitials, Name::LastInitials, ", ", ", & ", ", & ") },
        // The names end with a full stop: an initial's, or one added after a group author or a
        // name without initials ("World Health Organization. (2021).", #4848).
        book: "⟦{names}. ⟧⟦{-names}*{title}*⟦ ({edition})⟧. ⟧({date}).⟦{+names} *{title}*⟦ ({edition})⟧.⟧⟦ {maker}.⟧⟦ {link}⟧",
        section: "⟦{names}. ⟧⟦{-names}{title}. ⟧({date}).⟦{+names} {title}.⟧⟦ {%In} ⟦{in-editors}, ⟧*{container}*⟦ ({edition}⟦, {pp}⟧)⟧⟦{-edition} ({pp})⟧.⟧⟦ {maker}.⟧⟦ {link}⟧",
        article: "⟦{names}. ⟧⟦{-names}{title}. ⟧({date}).⟦{+names} {title}.⟧⟦ *{journal}⟦, {volume}⟧*⟦({issue})⟧⟦, {pages}⟧.⟧⟦ {link}⟧",
        web: "⟦{names}. ⟧⟦{-names}*{title}*. ⟧({date}).⟦{+names} *{title}*.⟧⟦ {site}.⟧⟦ {link}⟧",
        report: "⟦{names}. ⟧⟦{-names}*{title}*. ⟧({date}).⟦{+names} *{title}*⟦{-thesis} ({kind})⟧⟦{+thesis} [{kind}⟦, {maker}⟧]⟧.⟧⟦{-thesis} {maker}.⟧⟦ {link}⟧",
        conference: "⟦{names}. ⟧⟦{-names}{title}. ⟧({date}).⟦{+names} {title}.⟧⟦ {%In} ⟦{in-editors}, ⟧*{conference|container}*⟦ ({pp})⟧.⟧⟦ {maker}.⟧⟦ {link}⟧",
        bib_title: "References",
    },
    // The sixth edition, as Word's own style sheet writes it.
    CiteStyle {
        name: "APA 6",
        aliases: &["apa"],
        cite: Cite::AuthorDate { year_sep: ", ", label: true },
        two: " & ",
        last: ", & ",
        et_al_from: 7,
        et_al: ", et al.",
        localized_and: false,
        order: Order::Author,
        names: Names { max: 6, show: 6, et_al: ", et al.", ..names(Name::LastInitials, Name::LastInitials, ", ", ", & ", ", & ") },
        book: "⟦{names}. ⟧⟦{-names}*{title}*⟦ ({edition})⟧. ⟧({date}).⟦{+names} *{title}*⟦ ({edition})⟧.⟧⟦ {pub}.⟧⟦ {%Retrieved} {link}⟧",
        section: "⟦{names}. ⟧⟦{-names}{title}. ⟧({date}).⟦{+names} {title}.⟧⟦ {%In} ⟦{in-editors-plain}, ⟧*{container}*⟦ ({edition}⟦, {pp}⟧)⟧⟦{-edition} ({pp})⟧.⟧⟦ {pub}.⟧⟦ {%Retrieved} {link}⟧",
        article: "⟦{names}. ⟧⟦{-names}{title}. ⟧({date}).⟦{+names} {title}.⟧⟦ *{journal}⟦, {volume}⟧*⟦({issue})⟧⟦, {pages}⟧.⟧⟦ {%Retrieved} {link}⟧",
        web: "⟦{names}. ⟧⟦{-names}*{title}*. ⟧({date}).⟦{+names} *{title}*.⟧⟦{-accessed} {%Retrieved} ⟦{site}: ⟧{link}⟧⟦ {%RetrievedOn} {accessed}, {%from} ⟦{site}: ⟧{link}⟧",
        report: "⟦{names}. ⟧⟦{-names}*{title}*. ⟧({date}).⟦{+names} *{title}.*⟧⟦ ⟦{kind}, ⟧{pub}.⟧⟦ {%Retrieved} {link}⟧",
        conference: "⟦{names}. ⟧⟦{-names}{title}. ⟧({date}).⟦{+names} {title}.⟧⟦ *{conference|container}*⟦ ({pp})⟧.⟧⟦ {pub}.⟧⟦ {%Retrieved} {link}⟧",
        bib_title: "References",
    },
    CiteStyle {
        name: "Chicago",
        aliases: &["chicago"],
        cite: Cite::AuthorDate { year_sep: " ", label: false },
        two: " and ",
        last: ", and ",
        et_al_from: 3,
        et_al: " et al.",
        localized_and: true,
        order: Order::Author,
        names: Names { max: 10, show: 7, et_al: ", et al.", ..names(Name::LastFirst, Name::FirstLast, ", ", ", and ", ", and ") },
        book: "⟦{names}. ⟧⟦{-names}*{title}*. ⟧{year}.⟦{+names} *{title}*.⟧⟦ {edition}.⟧⟦ {pub}.⟧⟦ {link}.⟧",
        section: "⟦{names}. ⟧⟦{-names}“{title}.” ⟧{year}.⟦{+names} “{title}.”⟧⟦ {%In} *{container}*⟦, {%edited by} {editors}⟧⟦, {pages}⟧.⟧⟦ {pub}.⟧⟦ {link}.⟧",
        article: "⟦{names}. ⟧⟦{-names}“{title}.” ⟧{year}.⟦{+names} “{title}.”⟧⟦ *{journal}*⟦ {volume}⟧⟦ ({issue})⟧⟦: {pages}⟧.⟧⟦ {link}.⟧",
        web: "⟦{names}. ⟧⟦{-names}“{title}.” ⟧{year}.⟦{+names} “{title}.”⟧⟦ {site}.⟧⟦ {month-day}.⟧⟦{-month-day} {%Accessed} {accessed}.⟧⟦ {link}.⟧",
        report: "⟦{names}. ⟧⟦{-names}*{title}*. ⟧{year}.⟦{+names} *{title}*.⟧⟦ {kind}.⟧⟦ {pub}.⟧⟦ {link}.⟧",
        conference: "⟦{names}. ⟧⟦{-names}“{title}.” ⟧{year}.⟦{+names} “{title}.”⟧⟦ {%In} *{conference|container}*⟦, {%edited by} {editors}⟧⟦, {pages}⟧.⟧⟦ {pub}.⟧⟦ {link}.⟧",
        bib_title: "References",
    },
    // GB/T 7714 sequence-coding: numbered by first citation, surnames in capitals with bare
    // initials, at most three authors, a document type code after the title.
    CiteStyle {
        name: "GB/T 7714",
        aliases: &["gb"],
        cite: Cite::Number { open: "[", close: "]", label: false, each: false },
        two: " and ",
        last: " and ",
        et_al_from: 3,
        et_al: " et al.",
        localized_and: false,
        order: Order::Cited,
        names: Names { max: 3, show: 3, et_al: ", et al.", ..names(Name::UpperLastBareInitials, Name::UpperLastBareInitials, ", ", ", ", ", ") },
        book: GB_BOOK,
        section: "[{n}] ⟦{names}. ⟧{title}[{type}]//⟦{editors}. ⟧{container}.⟦ {pub},⟧ {year}⟦: {pages}⟧.⟦ {link}.⟧",
        article: "[{n}] ⟦{names}. ⟧{title}[{type}]. {journal}, {year}⟦, {volume}⟧⟦({issue})⟧⟦: {pages}⟧.⟦ {link}.⟧",
        web: "[{n}] ⟦{names}. ⟧{title}[{type}].⟦ {site}.⟧⟦ ({date})⟧⟦ [{accessed-iso}]⟧.⟦ {link}.⟧",
        report: GB_BOOK,
        conference: "[{n}] ⟦{names}. ⟧{title}[{type}]//{conference|container}.⟦ {pub},⟧ {year}⟦: {pages}⟧.⟦ {link}.⟧",
        bib_title: "References",
    },
    // GOST 7.1: a numbered list in alphabetical order (by author or by title); areas separated
    // by " – ", the container after "//".
    gost("GOST (name sort)", &["gost", "gostname"], Order::Author),
    gost("GOST (title sort)", &["gosttitle"], Order::Title),
    // Harvard as taught by Anglia Ruskin: "Surname, I., Year. Title. Place: Publisher."
    CiteStyle {
        name: "Harvard (Anglia)",
        aliases: &["harvard"],
        cite: Cite::AuthorDate { year_sep: ", ", label: true },
        two: " and ",
        last: " and ",
        et_al_from: 4,
        et_al: " et al.",
        localized_and: true,
        order: Order::Author,
        names: names(Name::LastInitials, Name::LastInitials, ", ", " and ", " and "),
        book: "⟦{names}, ⟧⟦{-names}*{title}*, ⟧{year}.⟦{+names} *{title}*.⟧⟦ {edition}.⟧⟦ {pub}.⟧⟦ {%Available at:} {link}.⟧",
        section: "⟦{names}, ⟧⟦{-names}{title}, ⟧{year}.⟦{+names} {title}.⟧⟦ {%In}: ⟦{in-editors-last}. ⟧*{container}*.⟧⟦ {edition}.⟧⟦ {pub}⟦, {pp}⟧.⟧⟦ {%Available at:} {link}.⟧",
        article: "⟦{names}, ⟧⟦{-names}{title}, ⟧{year}.⟦{+names} {title}.⟧⟦ *{journal}*⟦, {volume}⟧⟦({issue})⟧⟦, {pp}⟧.⟧⟦ {%Available at:} {link}.⟧",
        web: "⟦{names}, ⟧⟦{-names}*{title}*, ⟧{year}.⟦{+names} *{title}*.⟧⟦ {site}.⟧⟦ [{%online}] {%Available at:} {link}⟧⟦ [{%Accessed} {accessed-day}]⟧.",
        report: "⟦{names}, ⟧⟦{-names}*{title}*, ⟧{year}.⟦{+names} *{title}*.⟧⟦ {kind}.⟧⟦ {pub}.⟧⟦ {%Available at:} {link}.⟧",
        conference: "⟦{names}, ⟧⟦{-names}{title}, ⟧{year}.⟦{+names} {title}.⟧⟦ {%In}: ⟦{in-editors-last}. ⟧*{conference|container}*.⟧⟦ {pub}⟦, {pp}⟧.⟧⟦ {%Available at:} {link}.⟧",
        bib_title: "References",
    },
    CiteStyle {
        name: "IEEE",
        aliases: &["ieee"],
        cite: Cite::Number { open: "[", close: "]", label: true, each: true },
        two: " and ",
        last: ", and ",
        et_al_from: 3,
        et_al: " et al.",
        localized_and: true,
        order: Order::Cited,
        names: Names { max: 6, show: 1, et_al: " et al.", ..names(Name::InitialsLast, Name::InitialsLast, ", ", " and ", ", and ") },
        book: "[{n}] ⟦{names}, ⟧⟦*{title}*,⟧⟦ {edition},⟧⟦ {pub},⟧ {year}.⟦ [Online]. {%Available:} {link}⟧",
        section: "[{n}] ⟦{names}, ⟧⟦“{title},”⟧⟦ {%in} *{container}*,⟧⟦ {edition},⟧⟦ {editors-short},⟧⟦ {pub},⟧ {year}⟦, {pp}⟧.⟦ [Online]. {%Available:} {link}⟧",
        article: "[{n}] ⟦{names}, ⟧⟦“{title},”⟧⟦ *{journal}*,⟧⟦ vol. {volume},⟧⟦ no. {issue},⟧⟦ {pp},⟧⟦ {month}⟧ {year}.⟦ [Online]. {%Available:} {link}⟧",
        web: "[{n}] ⟦{names}, ⟧⟦“{title},”⟧⟦ {site},⟧ {long-date}.⟦ [Online]. {%Available:} {link}.⟧⟦ [{%Accessed}: {accessed}].⟧",
        report: "[{n}] ⟦{names}, ⟧⟦“{title},”⟧⟦ {kind},⟧⟦ {pub},⟧ {year}.⟦ [Online]. {%Available:} {link}⟧",
        conference: "[{n}] ⟦{names}, ⟧⟦“{title},”⟧⟦ {%in} *{conference|container}*,⟧⟦ {pub},⟧ {year}⟦, {pp}⟧.⟦ [Online]. {%Available:} {link}⟧",
        bib_title: "References",
    },
    // ISO 690 first element and date: surnames in capitals, the year after the names.
    CiteStyle {
        name: "ISO 690 (author-date)",
        aliases: &["iso690"],
        cite: Cite::AuthorDate { year_sep: " ", label: true },
        two: " and ",
        last: " and ",
        et_al_from: 4,
        et_al: " et al.",
        localized_and: true,
        order: Order::Author,
        names: ISO_NAMES,
        book: "⟦{names}, ⟧⟦{-names}*{title}*, ⟧{year}.⟦{+names} *{title}*.⟧⟦ {edition}.⟧⟦ {pub}.⟧⟦ {%Available from:} {link}⟧",
        section: "⟦{names}, ⟧⟦{-names}{title}, ⟧{year}.⟦{+names} {title}.⟧⟦ {%In}: ⟦{in-editors-last}. ⟧*{container}*.⟧⟦ {edition}.⟧⟦ {pub}⟦, {pp}⟧.⟧⟦ {%Available from:} {link}⟧",
        article: "⟦{names}, ⟧⟦{-names}{title}, ⟧{year}.⟦{+names} {title}.⟧⟦ *{journal}*⟦, vol. {volume}⟧⟦, {%no.} {issue}⟧⟦, {pp}⟧.⟧⟦ {%Available from:} {link}⟧",
        web: "⟦{names}, ⟧⟦{-names}*{title}*, ⟧{year}.⟦{+names} *{title}*⟧ [{%online}].⟦ {site}.⟧⟦ [{%viewed} {accessed-day}].⟧⟦ {%Available from:} {link}⟧",
        report: "⟦{names}, ⟧⟦{-names}*{title}*, ⟧{year}.⟦{+names} *{title}*.⟧⟦ {kind}.⟧⟦ {pub}.⟧⟦ {%Available from:} {link}⟧",
        conference: "⟦{names}, ⟧⟦{-names}{title}, ⟧{year}.⟦{+names} {title}.⟧⟦ {%In}: ⟦{in-editors-last}. ⟧*{conference|container}*.⟧⟦ {pub}⟦, {pp}⟧.⟧⟦ {%Available from:} {link}⟧",
        bib_title: "References",
    },
    // ISO 690 numeric reference: numbered by first citation, the year with the imprint.
    CiteStyle {
        name: "ISO 690 (numerical)",
        aliases: &["iso690num", "iso690nmerical"],
        cite: Cite::Number { open: "(", close: ")", label: true, each: false },
        two: " and ",
        last: " and ",
        et_al_from: 4,
        et_al: " et al.",
        localized_and: true,
        order: Order::Cited,
        names: ISO_NAMES,
        book: "{n}. ⟦{names}. ⟧⟦*{title}*.⟧⟦ {edition}.⟧⟦ {pub},⟧ {year}.⟦ {%Available from:} {link}⟧",
        section: "{n}. ⟦{names}. ⟧{title}.⟦ {%In}: ⟦{in-editors-last}. ⟧*{container}*.⟧⟦ {edition}.⟧⟦ {pub},⟧ {year}⟦, {pp}⟧.⟦ {%Available from:} {link}⟧",
        article: "{n}. ⟦{names}. ⟧{title}.⟦ *{journal}*.⟧ {year}⟦, vol. {volume}⟧⟦, {%no.} {issue}⟧⟦, {pp}⟧.⟦ {%Available from:} {link}⟧",
        web: "{n}. ⟦{names}. ⟧*{title}* [{%online}].⟦ {site}.⟧ {long-date}.⟦ [{%viewed} {accessed-day}].⟧⟦ {%Available from:} {link}⟧",
        report: "{n}. ⟦{names}. ⟧⟦*{title}*.⟧⟦ {kind}.⟧⟦ {pub},⟧ {year}.⟦ {%Available from:} {link}⟧",
        conference: "{n}. ⟦{names}. ⟧{title}.⟦ {%In}: ⟦{in-editors-last}. ⟧*{conference|container}*.⟧⟦ {pub},⟧ {year}⟦, {pp}⟧.⟦ {%Available from:} {link}⟧",
        bib_title: "References",
    },
    // The ninth edition: the work, then its container with everything that places it there.
    CiteStyle {
        name: "MLA",
        aliases: &["mla"],
        cite: Cite::AuthorPage,
        two: " and ",
        last: ", and ",
        et_al_from: 3,
        et_al: " et al.",
        localized_and: true,
        order: Order::Author,
        names: Names { max: 2, show: 1, et_al: ", et al.", ..names(Name::LastFirst, Name::FirstLast, ", ", ", and ", ", and ") },
        book: "⟦{names}. ⟧⟦*{title}*.⟧⟦ {edition},⟧⟦ {maker},⟧ {year-only}.⟦ {link}.⟧",
        section: "⟦{names}. ⟧⟦“{title}.”⟧⟦ *{container}*,⟧⟦ {%edited by} {editors},⟧⟦ {edition},⟧⟦ {maker},⟧ {year-only}⟦, {pp}⟧.⟦ {link}.⟧",
        article: "⟦{names}. ⟧⟦“{title}.”⟧⟦ *{journal}*,⟧⟦ vol. {volume},⟧⟦ {%no.} {issue},⟧⟦ {month}⟧ {year-only}⟦, {pp}⟧.⟦ {link}.⟧",
        web: "⟦{names}. ⟧⟦“{title}.”⟧⟦ *{site}*,⟧⟦ {maker},⟧ {long-date-only}⟦, {link}⟧.⟦ {%Accessed} {accessed-day}.⟧",
        report: "⟦{names}. ⟧⟦*{title}*.⟧⟦ {maker},⟧ {year-only}.⟦ {kind}.⟧⟦ {link}.⟧",
        conference: "⟦{names}. ⟧⟦“{title}.”⟧⟦ *{conference|container}*,⟧⟦ {%edited by} {editors},⟧⟦ {maker},⟧ {year-only}⟦, {pp}⟧.⟦ {link}.⟧",
        bib_title: "Works Cited",
    },
    // SIST 02: numbered by first citation, full names separated by semicolons.
    CiteStyle {
        name: "SIST02",
        aliases: &["sist"],
        cite: Cite::Number { open: "(", close: ")", label: true, each: false },
        two: " and ",
        last: " and ",
        et_al_from: 3,
        et_al: " et al.",
        localized_and: false,
        order: Order::Cited,
        names: names(Name::LastFirst, Name::LastFirst, "; ", "; ", "; "),
        book: SIST_BOOK,
        section: "{n}) ⟦{names}. ⟧“{title}”.⟦ {container}.⟧⟦ {editors}.⟧⟦ {city},⟧⟦ {maker},⟧ {year}⟦, p. {pages}⟧.⟦ {link}⟧",
        article: "{n}) ⟦{names}. ⟧{title}. {journal}. {year}⟦, vol. {volume}⟧⟦, no. {issue}⟧⟦, p. {pages}⟧.⟦ {link}⟧",
        web: "{n}) ⟦{names}. ⟧“{title}”.⟦ {site}.⟧ {year}.⟦ {link}⟧⟦, ({%Accessed} {accessed-iso})⟧",
        report: SIST_BOOK,
        conference: "{n}) ⟦{names}. ⟧“{title}”.⟦ {conference|container}.⟧⟦ {city},⟧⟦ {maker},⟧ {year}⟦, p. {pages}⟧.⟦ {link}⟧",
        bib_title: "References",
    },
    // Turabian: author-date citations, a bibliography with the year in the imprint.
    CiteStyle {
        name: "Turabian",
        aliases: &["turabian"],
        cite: Cite::AuthorDate { year_sep: " ", label: false },
        two: " and ",
        last: ", and ",
        et_al_from: 4,
        et_al: " et al.",
        localized_and: true,
        order: Order::Author,
        names: Names { max: 10, show: 7, et_al: ", et al.", ..names(Name::LastFirst, Name::FirstLast, ", ", ", and ", ", and ") },
        book: "⟦{names}. ⟧⟦*{title}*.⟧⟦ {edition}.⟧⟦ {pub},⟧ {year}.⟦ {link}.⟧",
        section: "⟦{names}. ⟧⟦“{title}.”⟧⟦ {%In} *{container}*⟦, {%edited by} {editors}⟧⟦, {pages}⟧.⟧⟦ {pub},⟧ {year}.⟦ {link}.⟧",
        article: "⟦{names}. ⟧⟦“{title}.”⟧⟦ *{journal}*⟧⟦ {volume}⟧⟦, no. {issue}⟧ ({year})⟦: {pages}⟧.⟦ {link}.⟧",
        web: "⟦{names}. ⟧⟦“{title}.”⟧⟦ {site}.⟧ {long-date}.⟦ {%Accessed} {accessed}.⟧⟦ {link}.⟧",
        report: "⟦{names}. ⟧⟦*{title}*.⟧⟦ {kind}.⟧⟦ {pub},⟧ {year}.⟦ {link}.⟧",
        conference: "⟦{names}. ⟧⟦“{title}.”⟧⟦ {%In} *{conference|container}*⟦, {pages}⟧.⟧⟦ {pub},⟧ {year}.⟦ {link}.⟧",
        bib_title: "Bibliography",
    },
];

const ISO_NAMES: Names = names(Name::UpperLastFirst, Name::UpperLastFirst, ", ", " and ", " and ");

const GB_BOOK: &str = "[{n}] ⟦{names}. ⟧{title}[{type}].⟦ {edition}.⟧⟦ {pub},⟧ {year}.⟦ {link}.⟧";

const SIST_BOOK: &str = "{n}) ⟦{names}. ⟧{title}.⟦ {edition},⟧⟦ {city},⟧⟦ {maker},⟧ {year}.⟦ {link}⟧";

const GOST_BOOK: &str = "{n}. ⟦{names} ⟧{title}. –⟦ {edition}. –⟧⟦ {city} :⟧⟦ {maker},⟧ {year}.⟦ – URL: {link}.⟧";

const fn gost(name: &'static str, aliases: &'static [&'static str], order: Order) -> CiteStyle {
    CiteStyle {
        name,
        aliases,
        cite: Cite::Number { open: "[", close: "]", label: true, each: false },
        two: " and ",
        last: " and ",
        et_al_from: 3,
        et_al: " et al.",
        localized_and: false,
        order,
        names: names(Name::LastSpaceInitials, Name::LastSpaceInitials, ", ", ", ", ", "),
        book: GOST_BOOK,
        section: "{n}. ⟦{names} ⟧{title} // {container}. –⟦ {city} :⟧⟦ {maker},⟧ {year}.⟦ – P. {pages}.⟧⟦ – URL: {link}.⟧",
        article: "{n}. ⟦{names} ⟧{title} // {journal}. – {year}.⟦ – Vol. {volume}.⟧⟦ – No. {issue}.⟧⟦ – P. {pages}.⟧⟦ – URL: {link}.⟧",
        web: "{n}. ⟦{names} ⟧{title} [{%online}]⟦ // {site}⟧. – {year}.⟦ – URL: {link}⟦ ({%Accessed}: {accessed-iso})⟧.⟧",
        report: GOST_BOOK,
        conference: "{n}. ⟦{names} ⟧{title} // {conference|container}. –⟦ {city} :⟧⟦ {maker},⟧ {year}.⟦ – P. {pages}.⟧⟦ – URL: {link}.⟧",
        bib_title: "References",
    }
}

/// The style called `name`: one of ours (any case), or Word's style name or style-sheet file
/// name (`Harvard - Anglia`, `\GostTitle.XSL`).
pub fn find_style(name: &str) -> Option<&'static CiteStyle> {
    if let Some(st) = STYLES.iter().find(|x| x.name.eq_ignore_ascii_case(name.trim())) {
        return Some(st);
    }
    let key: String = name.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect();
    let key = key.strip_suffix("xsl").unwrap_or(&key);
    STYLES
        .iter()
        .flat_map(|st| st.aliases.iter().map(move |a| (st, *a)))
        .filter(|(_, a)| key.starts_with(a))
        .max_by_key(|(_, a)| a.len())
        .map(|(st, _)| st)
}

/// The session's style; APA when the name is unknown.
pub fn style(name: &str) -> &'static CiteStyle {
    find_style(name).unwrap_or(&STYLES[0])
}
