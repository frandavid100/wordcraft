//! The CITATION field's instruction (ECMA-376 §17.16.5.9): the sources it cites, each with its
//! pages, prefix, suffix and volume, and what of them it leaves out.

use crate::cmd::references::{field_arg, field_words, quoted};
use serde::{Deserialize, Serialize};

/// One source in a citation.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CiteRef {
    /// The source's tag.
    pub tag: String,
    pub pages: String,
    /// Text before and after it: "see", "emphasis added".
    pub prefix: String,
    pub suffix: String,
    pub volume: String,
    /// What it doesn't show.
    pub no_author: bool,
    pub no_year: bool,
    pub no_title: bool,
}

/// A CITATION field.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CiteField {
    pub items: Vec<CiteRef>,
    /// The language it is written in, by Word's number.
    pub lcid: Option<u32>,
    /// Its other switches, as they were.
    pub rest: String,
}

impl CiteField {
    /// `None` for any other field.
    pub fn parse(instr: &str) -> Option<CiteField> {
        let word = instr.split_whitespace().next()?;
        if !word.eq_ignore_ascii_case("CITATION") {
            return None;
        }
        let mut words = field_words(instr).into_iter().skip(1).peekable();
        let mut f = CiteField::default();
        let first = words.next_if(|(w, quoted)| *quoted || !w.starts_with('\\'))?;
        f.items.push(CiteRef { tag: first.0, ..Default::default() });
        while let Some((switch, _)) = words.next() {
            let mut arg = String::new();
            while let Some((w, _)) = words.next_if(|(w, quoted)| *quoted || !w.starts_with('\\')) {
                if !arg.is_empty() {
                    arg.push(' ');
                }
                arg.push_str(&w);
            }
            let item = f.items.last_mut()?;
            match switch.to_ascii_lowercase().as_str() {
                "\\m" if !arg.is_empty() => f.items.push(CiteRef { tag: arg, ..Default::default() }),
                "\\p" => item.pages = arg,
                "\\f" => item.prefix = arg,
                "\\s" => item.suffix = arg,
                "\\v" => item.volume = arg,
                "\\n" => item.no_author = true,
                "\\y" => item.no_year = true,
                "\\t" => item.no_title = true,
                "\\l" => f.lcid = arg.trim().parse().ok(),
                _ => {
                    f.rest.push(' ');
                    f.rest.push_str(&switch);
                    if !arg.is_empty() {
                        f.rest.push(' ');
                        f.rest.push_str(&field_arg(&arg));
                    }
                }
            }
        }
        Some(f)
    }

    /// The instruction, as Word writes it.
    pub fn to_instr(&self) -> String {
        let mut out = String::from("CITATION");
        for (i, x) in self.items.iter().enumerate() {
            if i > 0 {
                out.push_str(" \\m");
            }
            out.push(' ');
            out.push_str(&field_arg(&x.tag));
            for (switch, text) in [("p", &x.pages), ("v", &x.volume)] {
                if !text.is_empty() {
                    out.push_str(&format!(" \\{switch} {}", field_arg(text)));
                }
            }
            for (switch, text) in [("f", &x.prefix), ("s", &x.suffix)] {
                if !text.is_empty() {
                    out.push_str(&format!(" \\{switch} {}", quoted(text)));
                }
            }
            for (switch, on) in [("n", x.no_author), ("y", x.no_year), ("t", x.no_title)] {
                if on {
                    out.push_str(&format!(" \\{switch}"));
                }
            }
            if let Some(lcid) = self.lcid.filter(|_| i == 0) {
                out.push_str(&format!(" \\l {lcid}"));
            }
        }
        out.push_str(&self.rest);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_citations_read_and_write_back() {
        let f = CiteField::parse(r#" CITATION Mon07 \p 12-14, 20 \f "see " \l 2057   \m Moo10 \n  \y \m "A B" \v 2 \* MERGEFORMAT "#).unwrap();
        assert_eq!(f.lcid, Some(2057));
        assert_eq!(f.items.iter().map(|x| x.tag.as_str()).collect::<Vec<_>>(), ["Mon07", "Moo10", "A B"]);
        assert_eq!((f.items[0].pages.as_str(), f.items[0].prefix.as_str()), ("12-14, 20", "see "));
        assert!(f.items[1].no_author && f.items[1].no_year && !f.items[1].no_title);
        let written = f.to_instr();
        assert_eq!(written, r#"CITATION Mon07 \p "12-14, 20" \f "see " \l 2057 \m Moo10 \n \y \m "A B" \v 2 \* MERGEFORMAT"#);
        assert_eq!(CiteField::parse(&written), Some(f));
        assert_eq!(CiteField::parse("REF Mon07"), None);
        assert_eq!(CiteField::parse("CITATION"), None);
    }
}
