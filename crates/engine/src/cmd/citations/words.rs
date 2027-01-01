//! The words, ordinals and dates a bibliography writes in the document's language.

/// A language's words. English when the document's isn't here.
struct Words {
    lang: &'static str,
    months: [&'static str; 12],
    /// By the English word, as the templates name them.
    words: &'static [(&'static str, &'static str)],
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// Word's three-letter month names, which a source file can hold.
const SHORT: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

static LANGUAGES: [Words; 7] = [
    Words {
        lang: "es",
        months: ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"],
        words: &[
            ("References", "Referencias"),
            ("Works Cited", "Obras citadas"),
            ("Bibliography", "Bibliografía"),
            ("and", "y"),
            ("n.d.", "s.f."),
            ("In", "En"),
            ("in", "en"),
            ("from", "de"),
            ("Retrieved", "Obtenido de"),
            ("RetrievedOn", "Recuperado el"),
            ("Available at:", "Disponible en:"),
            ("Available from:", "Disponible en:"),
            ("Available:", "Disponible en:"),
            ("Accessed", "Consultado el"),
            ("viewed", "consulta:"),
            ("online", "en línea"),
            ("edited by", "editado por"),
            ("no.", "n.º"),
            ("Ed.", "Ed."),
            ("Eds.", "Eds."),
            ("ed.", "ed."),
        ],
    },
    Words {
        lang: "ca",
        months: ["gener", "febrer", "març", "abril", "maig", "juny", "juliol", "agost", "setembre", "octubre", "novembre", "desembre"],
        words: &[
            ("References", "Referències"),
            ("Works Cited", "Obres citades"),
            ("Bibliography", "Bibliografia"),
            ("and", "i"),
            ("n.d.", "s.d."),
            ("In", "Dins"),
            ("in", "dins"),
            ("from", "de"),
            ("Retrieved", "Recollit de"),
            ("RetrievedOn", "Recuperat el"),
            ("Available at:", "Disponible a:"),
            ("Available from:", "Disponible a:"),
            ("Available:", "Disponible a:"),
            ("Accessed", "Consultat el"),
            ("viewed", "consulta:"),
            ("online", "en línia"),
            ("edited by", "editat per"),
            ("no.", "núm."),
            ("Ed.", "Ed."),
            ("Eds.", "Eds."),
            ("ed.", "ed."),
        ],
    },
    Words {
        lang: "gl",
        months: ["xaneiro", "febreiro", "marzo", "abril", "maio", "xuño", "xullo", "agosto", "setembro", "outubro", "novembro", "decembro"],
        words: &[
            ("References", "Referencias"),
            ("Works Cited", "Obras citadas"),
            ("Bibliography", "Bibliografía"),
            ("and", "e"),
            ("n.d.", "s.d."),
            ("In", "En"),
            ("in", "en"),
            ("from", "de"),
            ("Retrieved", "Obtido de"),
            ("RetrievedOn", "Recuperado o"),
            ("Available at:", "Dispoñible en:"),
            ("Available from:", "Dispoñible en:"),
            ("Available:", "Dispoñible en:"),
            ("Accessed", "Consultado o"),
            ("viewed", "consulta:"),
            ("online", "en liña"),
            ("edited by", "editado por"),
            ("no.", "n.º"),
            ("Ed.", "Ed."),
            ("Eds.", "Eds."),
            ("ed.", "ed."),
        ],
    },
    Words {
        lang: "pt",
        months: ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"],
        words: &[
            ("References", "Referências"),
            ("Works Cited", "Obras citadas"),
            ("Bibliography", "Bibliografia"),
            ("and", "e"),
            ("n.d.", "s.d."),
            ("In", "Em"),
            ("in", "em"),
            ("from", "de"),
            ("Retrieved", "Obtido de"),
            ("RetrievedOn", "Recuperado em"),
            ("Available at:", "Disponível em:"),
            ("Available from:", "Disponível em:"),
            ("Available:", "Disponível em:"),
            ("Accessed", "Acedido em"),
            ("viewed", "consulta:"),
            ("online", "em linha"),
            ("edited by", "editado por"),
            ("no.", "n.º"),
            ("Ed.", "Ed."),
            ("Eds.", "Eds."),
            ("ed.", "ed."),
        ],
    },
    Words {
        lang: "fr",
        months: ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"],
        words: &[
            ("References", "Références"),
            ("Works Cited", "Ouvrages cités"),
            ("Bibliography", "Bibliographie"),
            ("and", "et"),
            ("n.d.", "s. d."),
            ("In", "Dans"),
            ("in", "dans"),
            ("from", "sur"),
            ("Retrieved", "Récupéré sur"),
            ("RetrievedOn", "Consulté le"),
            ("Available at:", "Disponible à l’adresse :"),
            ("Available from:", "Disponible à l’adresse :"),
            ("Available:", "Disponible :"),
            ("Accessed", "Consulté le"),
            ("viewed", "consulté le"),
            ("online", "en ligne"),
            ("edited by", "édité par"),
            ("no.", "nº"),
            ("Ed.", "éd."),
            ("Eds.", "éds"),
            ("ed.", "éd."),
        ],
    },
    Words {
        lang: "it",
        months: ["gennaio", "febbraio", "marzo", "aprile", "maggio", "giugno", "luglio", "agosto", "settembre", "ottobre", "novembre", "dicembre"],
        words: &[
            ("References", "Riferimenti"),
            ("Works Cited", "Opere citate"),
            ("Bibliography", "Bibliografia"),
            ("and", "e"),
            ("n.d.", "s.d."),
            ("In", "In"),
            ("in", "in"),
            ("from", "da"),
            ("Retrieved", "Tratto da"),
            ("RetrievedOn", "Tratto il giorno"),
            ("Available at:", "Disponibile su:"),
            ("Available from:", "Disponibile su:"),
            ("Available:", "Disponibile su:"),
            ("Accessed", "Consultato il"),
            ("viewed", "consultato il"),
            ("online", "online"),
            ("edited by", "a cura di"),
            ("no.", "n."),
            ("Ed.", "a cura di"),
            ("Eds.", "a cura di"),
            ("ed.", "ed."),
        ],
    },
    Words {
        lang: "de",
        months: ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"],
        words: &[
            ("References", "Literaturverzeichnis"),
            ("Works Cited", "Zitierte Werke"),
            ("Bibliography", "Literaturverzeichnis"),
            ("and", "und"),
            ("n.d.", "o. J."),
            ("In", "In"),
            ("in", "in"),
            ("from", "von"),
            ("Retrieved", "Von"),
            ("RetrievedOn", "Abgerufen am"),
            ("Available at:", "Verfügbar unter:"),
            ("Available from:", "Verfügbar unter:"),
            ("Available:", "Verfügbar unter:"),
            ("Accessed", "Zugriff am"),
            ("viewed", "Zugriff am"),
            ("online", "online"),
            ("edited by", "herausgegeben von"),
            ("p.", "S."),
            ("pp.", "S."),
            ("vol.", "Bd."),
            ("Vol.", "Bd."),
            ("no.", "Nr."),
            ("Ed.", "Hrsg."),
            ("Eds.", "Hrsg."),
            ("ed.", "Aufl."),
        ],
    },
];

/// The language bibliography text is written in.
#[derive(Clone, Copy)]
pub struct Language(Option<&'static Words>);

impl Language {
    /// By its tag (`es`, `es-ES`, `pt_BR`).
    pub fn new(tag: Option<&str>) -> Language {
        let primary = tag.unwrap_or("").trim().split(['-', '_']).next().unwrap_or("");
        Language(LANGUAGES.iter().find(|w| w.lang.eq_ignore_ascii_case(primary)))
    }

    fn lang(self) -> &'static str {
        self.0.map_or("en", |w| w.lang)
    }

    /// The word the templates call `key`.
    pub(super) fn word(self, key: &str) -> &str {
        let own = self.0.and_then(|w| w.words.iter().find(|(k, _)| *k == key)).map(|(_, v)| *v);
        own.unwrap_or(match key {
            "Retrieved" => "Retrieved from",
            "RetrievedOn" => "Retrieved",
            _ => key,
        })
    }

    /// A joining text with ` & ` or ` and ` in this language, before `next`. Only English puts a
    /// comma before it.
    pub(super) fn join(self, text: &str, next: &str) -> String {
        if self.0.is_none() || !(text.contains('&') || text.contains("and")) {
            return text.to_string();
        }
        let next: String = next.chars().take(3).flat_map(char::to_lowercase).collect();
        // García e Ibáñez, but Pérez y Hierro.
        let vowel =
            ["i", "í", "hi", "hí"].iter().any(|v| next.starts_with(v)) && !["hia", "hie", "ia", "ie", "io"].iter().any(|v| next.starts_with(v));
        let word = if self.lang() == "es" && vowel { "e" } else { self.word("and") };
        format!(" {word} ")
    }

    /// Month `m`, a number or a name, as a number.
    fn month_number(self, m: &str) -> Option<usize> {
        let m = m.trim().trim_end_matches('.');
        if let Ok(n) = m.parse::<usize>() {
            return (1..=12).contains(&n).then_some(n);
        }
        let low = m.to_lowercase();
        let named = |months: &[&str; 12]| months.iter().position(|x| x.to_lowercase() == low);
        named(&MONTHS)
            .or_else(|| named(&SHORT))
            .or_else(|| (low == "sept").then_some(8))
            .or_else(|| LANGUAGES.iter().find_map(|w| named(&w.months)))
            .map(|i| i + 1)
    }

    /// Month `m` by its name; as it is when it isn't one ("Spring").
    pub(super) fn month(self, m: &str) -> String {
        match self.month_number(m).and_then(|n| self.0.map_or(&MONTHS, |w| &w.months).get(n - 1)) {
            Some(name) => (*name).to_string(),
            None => m.trim().to_string(),
        }
    }

    /// A day and a month: `March 22` (`22 March` with `day_first`), `22 de marzo`.
    pub(super) fn day_month(self, day: &str, month: &str, day_first: bool) -> String {
        let (day, name) = (day.trim().trim_start_matches('0'), self.month(month));
        if name.is_empty() || day.is_empty() {
            return name;
        }
        match self.lang() {
            "es" | "gl" | "pt" => format!("{day} de {name}"),
            "ca" if name.starts_with(['a', 'o']) => format!("{day} d’{name}"),
            "ca" => format!("{day} de {name}"),
            "de" => format!("{day}. {name}"),
            "fr" | "it" => format!("{day} {name}"),
            _ if day_first => format!("{day} {name}"),
            _ => format!("{name} {day}"),
        }
    }

    /// A whole date, of what there is of it.
    pub(super) fn date(self, year: &str, month: &str, day: &str, day_first: bool) -> String {
        let md = self.day_month(day, month, day_first);
        match (md.is_empty(), year.is_empty()) {
            (true, _) => year.to_string(),
            (_, true) => md,
            _ => match self.lang() {
                "es" | "gl" | "pt" | "ca" => format!("{md} de {year}"),
                "en" if !day_first && !day.trim().is_empty() => format!("{md}, {year}"),
                _ => format!("{md} {year}"),
            },
        }
    }

    /// Edition `e` as the style says it: `2` is `2nd ed.`, `2.ª ed.`; what already says it is an
    /// edition stays as it was written, and a first edition isn't said.
    pub(super) fn edition(self, e: &str) -> String {
        let e = e.trim();
        if e.is_empty() || e == "1" {
            return String::new();
        }
        let ed = self.word("ed.");
        let digits = e.trim_end_matches(|c: char| !c.is_ascii_digit());
        let rest = e.get(digits.len()..).unwrap_or("").trim().trim_matches('.').to_lowercase();
        let ordinal = !digits.is_empty()
            && digits.chars().all(|c| c.is_ascii_digit())
            && ["", "st", "nd", "rd", "th", "ª", "a", "º", "e", "ème", "eme"].contains(&rest.as_str());
        if !ordinal {
            let said = e.to_lowercase().split_whitespace().any(|w| ["ed", "éd", "aufl"].iter().any(|said| w.starts_with(said)));
            return if said { e.to_string() } else { format!("{e} {ed}") };
        }
        match self.lang() {
            "es" | "gl" | "pt" => format!("{digits}.ª {ed}"),
            "it" => format!("{digits}ª {ed}"),
            "ca" => format!("{digits}a {ed}"),
            "fr" => format!("{digits}e {ed}"),
            "de" => format!("{digits}. {ed}"),
            _ => {
                let suffix = match (digits.ends_with("11") || digits.ends_with("12") || digits.ends_with("13"), digits.chars().last()) {
                    (false, Some('1')) => "st",
                    (false, Some('2')) => "nd",
                    (false, Some('3')) => "rd",
                    _ => "th",
                };
                format!("{digits}{suffix} {ed}")
            }
        }
    }
}

/// Word's number for a language (`\l` in its citation fields), for the languages it is most used in.
const LCIDS: &[(&str, u32)] = &[
    ("en-US", 1033),
    ("en-GB", 2057),
    ("en-AU", 3081),
    ("en-CA", 4105),
    ("en-NZ", 5129),
    ("en-IE", 6153),
    ("es-ES", 3082),
    ("es-MX", 2058),
    ("es-AR", 11274),
    ("es-CO", 9226),
    ("es-CL", 13322),
    ("es-PE", 10250),
    ("es-VE", 8202),
    ("es-UY", 14346),
    ("es-US", 21514),
    ("ca-ES", 1027),
    ("gl-ES", 1110),
    ("eu-ES", 1069),
    ("pt-PT", 2070),
    ("pt-BR", 1046),
    ("fr-FR", 1036),
    ("fr-BE", 2060),
    ("fr-CA", 3084),
    ("fr-CH", 4108),
    ("it-IT", 1040),
    ("it-CH", 2064),
    ("de-DE", 1031),
    ("de-AT", 3079),
    ("de-CH", 2055),
    ("nl-NL", 1043),
    ("nl-BE", 2067),
    ("da-DK", 1030),
    ("sv-SE", 1053),
    ("nb-NO", 1044),
    ("fi-FI", 1035),
    ("pl-PL", 1045),
    ("cs-CZ", 1029),
    ("sk-SK", 1051),
    ("hu-HU", 1038),
    ("ro-RO", 1048),
    ("bg-BG", 1026),
    ("el-GR", 1032),
    ("tr-TR", 1055),
    ("ru-RU", 1049),
    ("uk-UA", 1058),
    ("ar-SA", 1025),
    ("he-IL", 1037),
    ("ja-JP", 1041),
    ("ko-KR", 1042),
    ("zh-CN", 2052),
    ("zh-TW", 1028),
];

/// The number of language `tag`; the first of its language when the region isn't here.
pub(super) fn lcid(tag: &str) -> Option<u32> {
    let tag = tag.trim().replace('_', "-");
    let primary = tag.split('-').next().unwrap_or("");
    let same = |t: &str| t.split('-').next().is_some_and(|p| p.eq_ignore_ascii_case(primary));
    LCIDS.iter().find(|(t, _)| t.eq_ignore_ascii_case(&tag)).or_else(|| LCIDS.iter().find(|(t, _)| same(t))).map(|(_, n)| *n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_editions_and_joining_words_follow_the_language() {
        let (en, es, ca) = (Language::new(Some("en-GB")), Language::new(Some("es-ES")), Language::new(Some("ca")));
        assert_eq!(en.date("2020", "3", "22", false), "March 22, 2020");
        assert_eq!(en.date("2020", "March", "22", true), "22 March 2020");
        assert_eq!(es.date("2020", "March", "22", false), "22 de marzo de 2020");
        assert_eq!(ca.date("2020", "abril", "2", false), "2 d’abril de 2020");
        assert_eq!(en.date("2020", "Spring", "", false), "Spring 2020");
        assert_eq!([en.edition("2"), en.edition("3rd"), en.edition("11"), en.edition("Revised")], ["2nd ed.", "3rd ed.", "11th ed.", "Revised ed."]);
        assert_eq!([es.edition("2"), es.edition("2ª ed."), es.edition("1")], ["2.ª ed.", "2ª ed.", ""]);
        assert_eq!((es.join(", & ", "Ibáñez"), es.join(" and ", "Hierro"), es.join(", ", "X")), (" e ".into(), " y ".into(), ", ".into()));
        assert_eq!(en.join(", & ", "Ibáñez"), ", & ");
        assert_eq!((lcid("es-ES"), lcid("es_419"), lcid("xx")), (Some(3082), Some(3082), None));
    }
}
