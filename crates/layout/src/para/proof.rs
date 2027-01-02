use super::{CharProps, Document, ParaLayout, Paragraph, ResolvedChar};

/// One run's proofing: its bytes in the paragraph, its language (`w:lang`, resolved through the
/// styles: the document default, paragraph and character styles, direct formatting) and whether
/// it is left unchecked ("Do not check spelling or grammar", hidden text, hyperlinks).
#[derive(Clone, Debug, PartialEq)]
pub struct ProofRun {
    pub range: std::ops::Range<usize>,
    pub lang: wordcraft_proof::ProofLang,
    pub skip: bool,
}

impl ProofRun {
    pub(super) fn of(range: std::ops::Range<usize>, rc: &ResolvedChar) -> ProofRun {
        ProofRun { range, lang: wordcraft_proof::ProofLang::from_tag(rc.lang.as_deref()), skip: rc.no_proof || rc.hidden || rc.link.is_some() }
    }
}

/// The proofing runs of a paragraph, in order. `table` is the cell's table-style character
/// formatting ([`CellText::chr`]) for a paragraph in a table, as layout resolves it.
pub fn proof_runs(doc: &Document, p: &Paragraph, table: Option<&CharProps>) -> Vec<ProofRun> {
    let style = p.props.style.as_deref();
    p.run_ranges().map(|(r, c)| ProofRun::of(r, &doc.styles.resolve_char_in(style, table, c))).collect()
}

/// The language of the run holding byte `off` (English past the last run).
pub(super) fn lang_at(runs: &[ProofRun], off: usize) -> wordcraft_proof::ProofLang {
    let k = runs.partition_point(|r| r.range.end <= off);
    runs.get(k).filter(|r| r.range.start <= off).map(|r| r.lang).unwrap_or_default()
}

/// Spelling and grammar issues in a paragraph, in order: each word in its run's language
/// ([`wordcraft_proof::check_text_with`]: what spelling skips, and grammar only with `grammar`),
/// and none touching a run left unchecked.
///
/// `list_item` (see [`is_list_item`]) turns off the capital-first-word grammar rule.
pub fn paragraph_issues(
    p: &Paragraph,
    runs: &[ProofRun],
    spelling: &wordcraft_proof::Options,
    grammar: bool,
    list_item: bool,
) -> Vec<wordcraft_proof::Issue> {
    if p.text.trim().is_empty() || p.text.len() > 100_000 {
        return Vec::new();
    }
    let text = proof_text(p);
    let spans: Vec<(std::ops::Range<usize>, wordcraft_proof::ProofLang)> = runs.iter().map(|r| (r.range.clone(), r.lang)).collect();
    let skipped = skipped_ranges(runs);
    let mut issues = wordcraft_proof::check_text_with(&text, &spans, spelling, grammar, list_item);
    issues.retain(|i| i.kind != wordcraft_proof::IssueKind::Spelling || !text.get(i.start..i.end).is_some_and(|w| british_too(w, i.lang)));
    if skipped.is_empty() {
        return issues;
    }
    issues.into_iter().filter(|i| !overlaps(&skipped, i.start, i.end)).collect()
}

/// How words start that are right in British and Australian English, and whose dictionaries, with
/// one spelling a word, only have the other one (`amongst`, `enquiry`, `yoghurt`).
const BRITISH_TOO: &[&str] = &[
    "abettor",
    "abridgment",
    "acknowledgment",
    "advisor",
    "aging",
    "ambiance",
    "among",
    "bandana",
    "burqa",
    "chaperon",
    "clarinetist",
    "collectible",
    "colorant",
    "colorectal",
    "dreamt",
    "eon",
    "estradiol",
    "gibe",
    "glycerin",
    "guerilla",
    "hankie",
    "hippie",
    "honoree",
    "imposter",
    "inflection",
    "inquir",
    "lambaste",
    "lasagna",
    "lissome",
    "livable",
    "manila",
    "meow",
    "misjudgment",
    "myna",
    "naught",
    "nitroglycerin",
    "onward",
    "oversize",
    "penne",
    "percent",
    "performative",
    "prejudgment",
    "sheik",
    "sizable",
    "spoiled",
    "sulfate",
    "sulfide",
    "sulfur",
    "sweepstakes",
    "unshakable",
    "verandah",
    "whiskey",
    "whiz",
    "yogurt",
];

/// Whether `word`, which the dictionary of `lang` doesn't have, is right there all the same
/// ([`BRITISH_TOO`]): one of those words, or a form of it that American English has.
fn british_too(word: &str, lang: wordcraft_proof::ProofLang) -> bool {
    use wordcraft_proof::ProofLang;
    if !matches!(lang, ProofLang::EnGb | ProofLang::EnAu) {
        return false;
    }
    let lower = word.to_lowercase();
    BRITISH_TOO.iter().any(|w| lower == *w || (lower.starts_with(w) && wordcraft_proof::is_correct_in(&lower, ProofLang::En)))
}

/// The byte ranges of the runs left unchecked, in order, those that overlap merged: their
/// starts and ends both rise, so [`overlaps`] finds an issue's by binary search instead of
/// looking at every run for every issue.
fn skipped_ranges(runs: &[ProofRun]) -> Vec<(usize, usize)> {
    let mut ranges: Vec<(usize, usize)> = runs.iter().filter(|r| r.skip).map(|r| (r.range.start, r.range.end)).collect();
    ranges.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(ranges.len());
    for (s, e) in ranges {
        crate::work::steps(1);
        match merged.last_mut() {
            Some(last) if s < last.1 => last.1 = last.1.max(e),
            _ => merged.push((s, e)),
        }
    }
    merged
}

/// Whether bytes `a..b` overlap one of `skipped` ([`skipped_ranges`]): the first range ending
/// after `a` is the only one that can, as every later one starts no earlier.
fn overlaps(skipped: &[(usize, usize)], a: usize, b: usize) -> bool {
    crate::work::steps(1);
    let k = skipped.partition_point(|&(_, e)| e <= a);
    skipped.get(k).is_some_and(|&(s, _)| s < b)
}

/// Whether the paragraph is a list item: its own numbering, or its style's, names a list (not 0).
pub fn is_list_item(doc: &Document, p: &Paragraph) -> bool {
    p.props.numbering.or_else(|| doc.styles.resolve_para(&p.props).numbering).is_some_and(|n| n.num != 0)
}

/// A laid-out paragraph's spelling and grammar, checked when it is first drawn: nothing it finds
/// moves text, and checking a long document while it is laid out keeps its first page waiting.
/// What the check depends on besides the text is taken from the layout.
#[derive(Clone, Debug)]
pub(crate) struct Proofing {
    /// The paragraph's runs, neighbours checked alike joined.
    runs: Box<[ProofRun]>,
    opts: crate::ProofOptions,
    typing: Option<(usize, usize)>,
    list_item: bool,
    found: std::sync::OnceLock<Box<[(usize, usize, bool)]>>,
}

impl Proofing {
    /// `None` when there is no text to check.
    pub(super) fn of(
        p: &Paragraph,
        runs: &[ProofRun],
        opts: crate::ProofOptions,
        typing: Option<(usize, usize)>,
        list_item: bool,
    ) -> Option<Box<Proofing>> {
        if p.text.trim().is_empty() {
            return None;
        }
        let mut joined: Vec<ProofRun> = Vec::with_capacity(1);
        for run in runs {
            match joined.last_mut() {
                Some(last) if (last.lang, last.skip, last.range.end) == (run.lang, run.skip, run.range.start) => last.range.end = run.range.end,
                _ => joined.push(run.clone()),
            }
        }
        Some(Box::new(Proofing { runs: joined.into(), opts, typing, list_item, found: std::sync::OnceLock::new() }))
    }

    #[cfg(test)]
    pub(crate) fn is_checked(&self) -> bool {
        self.found.get().is_some()
    }
}

impl ParaLayout {
    /// The spelling and grammar issues of `p`, the paragraph laid out here: (byte start, byte end,
    /// grammar?). None when they aren't marked, or when `p` has changed since.
    pub fn issues(&self, p: &Paragraph) -> &[(usize, usize, bool)] {
        let Some(proofing) = self.proofing.as_ref().filter(|_| p.text.len() == self.text_len) else { return &[] };
        proofing.found.get_or_init(|| proof_issues(p, &proofing.runs, &proofing.opts, proofing.typing, proofing.list_item).into())
    }
}

/// Spelling and grammar issues as squiggles (start, end, is grammar), less spelling issues overlapping `typing`.
fn proof_issues(
    p: &Paragraph,
    runs: &[ProofRun],
    opts: &crate::ProofOptions,
    typing: Option<(usize, usize)>,
    list_item: bool,
) -> Vec<(usize, usize, bool)> {
    paragraph_issues(p, runs, &opts.spelling, opts.grammar, list_item)
        .into_iter()
        .map(|i| (i.start, i.end, i.kind == wordcraft_proof::IssueKind::Grammar))
        .filter(|&(a, b, grammar)| grammar || !typing.is_some_and(|(s, e)| a < e && s < b))
        .collect()
}

/// Text for proofing with the same byte offsets: inline objects and tracked deletions become
/// U+0001 bytes (neither words nor spaces).
pub fn proof_text(p: &wordcraft_doc::Paragraph) -> String {
    let mut out = String::with_capacity(p.text.len());
    // The run holding each character ([`Paragraph::props_of_char`]), found by walking the runs
    // along with the text rather than from the first run for every character.
    let mut runs = p.runs.iter();
    let mut run = runs.next();
    let mut end = run.map_or(0, |r| r.len);
    // Each run this walk looks at is a step ([`crate::work`]), so the linear-time test counts
    // them instead of timing the walk: a caller that went back to the first run for every
    // character would count the runs once per character and show up as a quadratic count (#5185).
    crate::work::steps(usize::from(run.is_some()));
    for (i, c) in p.text.char_indices() {
        while run.is_some() && i >= end {
            run = runs.next();
            end = end.saturating_add(run.map_or(0, |r| r.len));
            crate::work::steps(usize::from(run.is_some()));
        }
        let props = run.map_or(&p.mark, |r| &r.props);
        let deleted = c == wordcraft_doc::para::OBJ || props.del.is_some();
        if deleted {
            for _ in 0..c.len_utf8() {
                out.push('\u{1}');
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn british_english_takes_the_words_its_dictionary_leaves_out() {
        let lang = wordcraft_proof::ProofLang::EnGb;
        for right in ["among", "Among", "inquiries", "yogurts", "advisor", "dreamt"] {
            assert!(british_too(right, lang), "{right}");
        }
        for wrong in ["amongg", "color", "inquirry", "center"] {
            assert!(!british_too(wrong, lang), "{wrong}");
        }
        assert!(!british_too("dreamt", wordcraft_proof::ProofLang::En));
    }

    fn run(range: std::ops::Range<usize>, skip: bool) -> ProofRun {
        ProofRun { range, lang: Default::default(), skip }
    }

    /// The lookup finds what a look at every run finds, overlapping and empty runs included.
    #[test]
    fn skipped_lookup_matches_a_scan_of_every_run() {
        let runs = [run(0..4, false), run(4..9, true), run(5..6, true), run(9..9, true), run(9..12, false), run(12..20, true), run(14..30, true)];
        let skipped = skipped_ranges(&runs);
        for a in 0..32 {
            for b in a..32 {
                let scan = runs.iter().any(|r| r.skip && r.range.start < b && a < r.range.end);
                assert_eq!(overlaps(&skipped, a, b), scan, "{a}..{b}");
            }
        }
        assert!(skipped_ranges(&[run(0..5, false)]).is_empty());
    }
}
