//! The room Word's fonts take, for the ones no installed font was made to measure like.
//!
//! A missing font is drawn in another ([`crate::word::resolve`]). Most of the usual ones have a
//! metric twin and keep their lines; for the others, the substitute is narrower or wider and its
//! line taller or shorter, so paragraphs wrap and pages break elsewhere. Here is what each takes:
//! layout sets the substitute's characters closer or wider to fill the same room on average, each
//! one as wide as in the missing font where that was measured ([`Widths`]), and gives the line the
//! missing font's height.
//!
//! The figures are measurements, not font data. The average advance of running English text comes
//! from the character widths that public PDF files made with these fonts record (Comic Sans MS, from
//! Comic Relief, made to its widths). The line comes from the ascent and descent the same files
//! record; for Georgia, Open Sans, Segoe UI, Tahoma, Trebuchet MS and Verdana it agrees with the
//! metrics published in `@capsizecss/metrics` (MIT). Styles few files used repeat a near one.
use crate::word::{Resolved, charset_base_family, metric_compatible, resolve_in};
use crate::{FontDb, FontFace};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};

mod widths;

/// The width of each character of a missing font, in thousandths of an em (0 when not measured).
#[derive(Debug, PartialEq)]
pub struct Widths {
    /// The printable ASCII characters, from the space on.
    ascii: [u16; 95],
    /// The marks in [`widths::MARKS`].
    marks: [u16; widths::MARKS.len()],
}

impl Widths {
    /// The advance of `c` in em. An accented letter is as wide as its plain one.
    pub fn advance(&self, c: char) -> Option<f32> {
        let plain = |c: char| u32::from(c).checked_sub(32).and_then(|i| self.ascii.get(i as usize)).copied();
        let mark = |c: char| widths::MARKS.iter().position(|m| *m == c).and_then(|i| self.marks.get(i)).copied();
        let w = plain(c).or_else(|| mark(c)).or_else(|| plain(without_accent(c)?)).filter(|w| *w > 0)?;
        Some(f32::from(w) / 1000.0)
    }
}

/// A font's average advances (regular, bold, italic, bold italic; 0 when not measured) and line
/// (ascent with its gap, descent), in thousandths of an em.
struct Room {
    family: &'static str,
    advance: [u16; 4],
    line: (u16, u16),
}

const fn room(family: &'static str, advance: [u16; 4], line: (u16, u16)) -> Room {
    Room { family, advance, line }
}

const ROOMS: &[Room] = &[
    room("arial black", [550, 550, 550, 550], (1101, 310)),
    room("arial narrow", [361, 390, 361, 390], (936, 212)),
    room("arial rounded mt bold", [489, 489, 489, 489], (946, 211)),
    room("bookman old style", [490, 525, 481, 0], (942, 225)),
    room("cambria", [425, 456, 412, 446], (950, 222)),
    room("century gothic", [485, 484, 485, 484], (1006, 220)),
    room("comic sans ms", [467, 0, 467, 0], (1102, 292)),
    room("consolas", [550, 550, 550, 550], (914, 257)),
    room("foundry form sans", [392, 438, 390, 438], (895, 210)),
    room("franklin gothic book", [420, 0, 422, 0], (917, 217)),
    room("garamond", [386, 420, 0, 0], (862, 263)),
    room("georgia", [437, 510, 447, 0], (917, 219)),
    room("gill sans", [407, 466, 376, 0], (929, 230)),
    room("gill sans mt", [407, 466, 376, 0], (929, 230)),
    room("lucida sans unicode", [488, 0, 488, 0], (1096, 439)),
    room("open sans", [466, 500, 439, 0], (1069, 293)),
    room("segoe ui", [441, 472, 441, 472], (1079, 251)),
    room("tahoma", [444, 504, 444, 504], (1000, 207)),
    room("trebuchet ms", [450, 471, 0, 0], (939, 222)),
    room("verdana", [508, 566, 508, 566], (1005, 210)),
];

/// How often each character comes in running English text, spaces included.
const TEXT: [(char, u16); 27] = [
    (' ', 230),
    ('e', 127),
    ('t', 91),
    ('a', 82),
    ('o', 75),
    ('i', 70),
    ('n', 67),
    ('s', 63),
    ('h', 61),
    ('r', 60),
    ('d', 43),
    ('l', 40),
    ('c', 28),
    ('u', 28),
    ('m', 24),
    ('w', 24),
    ('f', 22),
    ('g', 20),
    ('y', 20),
    ('p', 19),
    ('b', 15),
    ('v', 10),
    ('k', 8),
    ('j', 2),
    ('x', 2),
    ('q', 1),
    ('z', 1),
];

/// The plain letter under a Western European accented one.
fn without_accent(c: char) -> Option<char> {
    const ACCENTED: [(&str, char); 21] = [
        ("àáâãäå", 'a'),
        ("ç", 'c'),
        ("èéêë", 'e'),
        ("ìíîï", 'i'),
        ("ñ", 'n'),
        ("òóôõö", 'o'),
        ("ùúûü", 'u'),
        ("ýÿ", 'y'),
        ("š", 's'),
        ("ž", 'z'),
        ("ÀÁÂÃÄÅ", 'A'),
        ("Ç", 'C'),
        ("ÈÉÊË", 'E'),
        ("ÌÍÎÏ", 'I'),
        ("Ñ", 'N'),
        ("ÒÓÔÕÖ", 'O'),
        ("ÙÚÛÜ", 'U'),
        ("Ý", 'Y'),
        ("Š", 'S'),
        ("Ž", 'Z'),
        ("\u{a0}", ' '),
    ];
    ACCENTED.iter().find(|(set, _)| set.contains(c)).map(|(_, plain)| *plain)
}

/// How a substitute is set to take the room of the missing font.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StandIn {
    /// Horizontal scale of the substitute's glyphs and advances.
    pub x_scale: f32,
    /// The missing font's (ascent, descent) in em.
    pub line: (f64, f64),
    /// The width of each character, for the fonts measured one by one: `x_scale` only shapes the
    /// letters then, and lines break where they would in the missing font.
    pub widths: Option<&'static Widths>,
}

/// The widths of `known` in a style. A bold or an italic that is only the regular thickened or
/// slanted (its average is the same) has the regular's.
fn widths_of(known: &Room, bold: bool, italic: bool) -> Option<&'static Widths> {
    let family = if known.family == "gill sans" { "gill sans mt" } else { known.family };
    let of = |style: (bool, bool)| widths::WIDTHS.iter().find(|(f, s, _)| *f == family && *s == style).map(|(_, _, w)| w);
    let average = |(bold, italic)| known.advance.get(usize::from(bold) + 2 * usize::from(italic)).copied().filter(|a| *a > 0);
    let wanted = average((bold, italic));
    of((bold, italic)).or_else(|| [(bold, false), (false, false)].into_iter().filter(|s| wanted.is_some() && average(*s) == wanted).find_map(of))
}

/// How `resolved`, standing in for the missing `family`, takes its room. `None` for an installed
/// font, for one whose measurements aren't known here, and when `resolved` was made to measure like
/// it. `looked_up` is the family `resolved` was found under: another installed font can be drawn for
/// a missing one.
pub fn stand_in(db: &FontDb, family: &str, looked_up: &str, resolved: &Resolved, (bold, italic): (bool, bool)) -> Option<StandIn> {
    let first = family.split(';').map(str::trim).find(|f| !f.is_empty())?;
    let base = charset_base_family(first);
    let known = ROOMS.iter().find(|r| r.family.eq_ignore_ascii_case(base))?;
    if db.has_family(first) || db.has_family(base) || metric_compatible(base, &resolved.face.family) {
        return None;
    }
    let wanted = known.advance.get(usize::from(bold) + 2 * usize::from(italic)).copied().unwrap_or(0);
    // A style that wasn't measured is taken to differ from the regular as the substitute's does.
    let (wanted, own) = if wanted > 0 {
        (wanted, average_advance(&resolved.face))
    } else {
        (known.advance.first().copied()?, average_advance(&resolve_in(db, looked_up, false, false).face))
    };
    let mut x_scale = (f64::from(wanted) / 1000.0 / own?) as f32;
    // Not so far that the letters look like another font, nor for a rounding.
    x_scale = x_scale.clamp(0.8, 1.2);
    if (x_scale - 1.0).abs() < 0.01 {
        x_scale = 1.0;
    }
    let (ascent, descent) = known.line;
    Some(StandIn { x_scale, line: (f64::from(ascent) / 1000.0, f64::from(descent) / 1000.0), widths: widths_of(known, bold, italic) })
}

/// The average advance of running text in `face`, in em. `None` when it lacks some letter.
fn average_advance(face: &FontFace) -> Option<f64> {
    static CACHE: OnceLock<Mutex<HashMap<u32, Option<f64>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(v) = cache.lock().unwrap_or_else(PoisonError::into_inner).get(&face.id()) {
        return *v;
    }
    let metrics = face.unscaled_metrics();
    let (mut sum, mut weights) = (0.0, 0.0);
    let complete = TEXT.iter().all(|&(c, weight)| {
        sum += f64::from(weight) * metrics.advance(face.glyph_for(c));
        weights += f64::from(weight);
        face.covers(c)
    });
    let average = (complete && sum > 0.0 && face.upem > 0.0).then_some(sum / weights / face.upem);
    cache.lock().unwrap_or_else(PoisonError::into_inner).insert(face.id(), average);
    average
}

#[cfg(test)]
mod tests {
    use super::*;

    const SANS: &[u8] = include_bytes!("../../../assets/fonts/SourceSans3-Regular.ttf");

    /// A database with only Source Sans 3, whose width no missing font shares.
    fn only_source_sans() -> FontDb {
        let db = FontDb::with_font_dirs(Vec::new());
        db.set_system_fallback(false);
        db
    }

    #[test]
    fn a_substitute_takes_the_room_of_the_missing_font() {
        let db = only_source_sans();
        for (family, advance, line) in
            [("Verdana", 0.508, (1.005, 0.21)), ("tahoma", 0.444, (1.0, 0.207)), ("Trebuchet MS;Arial", 0.45, (0.939, 0.222))]
        {
            let r = resolve_in(&db, family, false, false);
            let s = stand_in(&db, family, family, &r, (false, false)).unwrap();
            assert_eq!(s.line, line, "{family}");
            let filled = average_advance(&r.face).unwrap() * f64::from(s.x_scale);
            assert!((filled - advance).abs() < 0.006 || s.x_scale == 1.2 || s.x_scale == 0.8, "{family}: {filled}");
        }
    }

    #[test]
    fn a_font_with_only_a_heavy_face_is_replaced_by_a_bold_one() {
        let db = only_source_sans();
        let weight = |family| resolve_in(&db, family, false, false);
        for family in ["Arial Black", "Arial Rounded MT Bold"] {
            let (plain, heavy) = (weight("Arial"), weight(family));
            assert!(heavy.synth_bold || heavy.face.weight > plain.face.weight, "{family}");
        }
        let r = weight("Arial Black");
        let widths = |bold, italic| stand_in(&db, "Arial Black", "Arial Black", &r, (bold, italic)).unwrap().widths;
        assert!(widths(false, false).is_some());
        assert_eq!(widths(true, true), widths(false, false));
    }

    #[test]
    fn an_installed_or_unknown_font_keeps_its_own_room() {
        let db = only_source_sans();
        assert_eq!(db.add_document_fonts(vec![(SANS.to_vec(), "Verdana".to_owned())]), 1);
        for family in ["Verdana", "Source Sans 3", "No Such Brand Font", "Arial", ""] {
            let r = resolve_in(&db, family, false, false);
            assert_eq!(stand_in(&db, family, family, &r, (false, false)), None, "{family}");
        }
    }

    #[test]
    fn a_style_that_was_not_measured_follows_the_regular() {
        let db = only_source_sans();
        let regular = resolve_in(&db, "Comic Sans MS", false, false);
        let bold = resolve_in(&db, "Comic Sans MS", true, false);
        let scale = |r: &Resolved, bold| stand_in(&db, "Comic Sans MS", "Comic Sans MS", r, (bold, false)).unwrap().x_scale;
        assert_eq!(scale(&regular, false), scale(&bold, true));
    }

    #[test]
    fn what_stands_in_is_judged_by_the_missing_font() {
        let db = only_source_sans();
        let of = |family: &str, looked_up: &str| stand_in(&db, family, looked_up, &resolve_in(&db, looked_up, false, false), (false, false));
        // A name for another character set is the same font.
        assert_eq!(of("Tahoma CE", "Tahoma CE"), of("Tahoma", "Tahoma"));
        // An installed font drawn for a missing one, whether listed or looked up, still takes its room.
        assert_eq!(db.add_document_fonts(vec![(SANS.to_vec(), "Arial".to_owned())]), 1);
        assert!(of("Trebuchet MS;Arial", "Trebuchet MS;Arial").is_some() && of("Gill Sans MT", "Arial").is_some());
        // One made to measure like the missing font is left alone.
        assert!(of("Cambria", "Cambria").is_some());
        assert_eq!(db.add_document_fonts(vec![(SANS.to_vec(), "Caladea".to_owned())]), 1);
        assert_eq!(of("Cambria", "Cambria"), None);
    }

    #[test]
    fn each_character_takes_its_room_in_the_missing_font() {
        // The table agrees with the averages, which were measured apart.
        for (family, (bold, italic), w) in widths::WIDTHS {
            let room = ROOMS.iter().find(|r| r.family == *family).unwrap();
            let known = room.advance[usize::from(*bold) + 2 * usize::from(*italic)];
            let measured: Option<f32> = TEXT.iter().map(|&(c, n)| Some(w.advance(c)? * f32::from(n))).sum();
            if let (Some(sum), true) = (measured, known > 0) {
                let average = sum / TEXT.iter().map(|t| f32::from(t.1)).sum::<f32>();
                assert!((average - f32::from(known) / 1000.0).abs() < 0.02, "{family} {bold} {italic}: {average} {known}");
            }
        }
        let db = only_source_sans();
        let of = |family: &str, style: (bool, bool)| stand_in(&db, family, family, &resolve_in(&db, family, style.0, style.1), style).unwrap().widths;
        let verdana = of("Verdana", (false, false)).unwrap();
        assert_eq!(verdana.advance('é'), verdana.advance('e'));
        assert_eq!(verdana.advance('\u{a0}'), verdana.advance(' '));
        assert_eq!(verdana.advance('語'), None);
        // Tahoma has no italic of its own; Cambria was only measured as a whole.
        assert_eq!(of("Tahoma", (false, true)), of("Tahoma", (false, false)));
        assert_eq!(of("Cambria", (false, false)), None);
    }
}
