//! Chord quality templates. A template matches a root-relative pitch-class set when
//! `req ⊆ set ⊆ req ∪ opt ∪ any` and at least `any_min` of the `any` tones are present.
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug)]
pub struct Tone {
    pub semi: u8,
    /// Letter step above the root (1 = root, 3 = third, 5 = fifth, 2 = ninth …) used for spelling.
    pub step: u8,
    pub label: &'static str,
}

const fn t(semi: u8, step: u8, label: &'static str) -> Tone {
    Tone { semi, step, label }
}

const R: Tone = t(0, 1, "1");
const M2: Tone = t(2, 2, "2");
const MN3: Tone = t(3, 3, "b3");
const M3: Tone = t(4, 3, "3");
const P4: Tone = t(5, 4, "4");
const B5: Tone = t(6, 5, "b5");
const P5: Tone = t(7, 5, "5");
const S5: Tone = t(8, 5, "#5");
const M6: Tone = t(9, 6, "6");
const BB7: Tone = t(9, 7, "bb7");
const B7: Tone = t(10, 7, "b7");
const M7: Tone = t(11, 7, "7");
const B9: Tone = t(1, 2, "b9");
const M9: Tone = t(2, 2, "9");
const S9: Tone = t(3, 2, "#9");
const P11: Tone = t(5, 4, "11");
const S11: Tone = t(6, 4, "#11");
const B13: Tone = t(8, 6, "b13");
const M13: Tone = t(9, 6, "13");

pub struct Template {
    /// Large part of the symbol after the root ("", "m", "dim", "aug", "sus4"…).
    pub quality: &'static str,
    /// Small part ("7", "maj7", "7b9", "add9"…). Full name = root + quality + ext.
    pub ext: &'static str,
    /// Commonness prior (higher = more likely to be the intended name).
    pub prior: i32,
    pub req: &'static [Tone],
    pub opt: &'static [Tone],
    pub any: &'static [Tone],
    pub any_min: u32,
}

const fn tpl(quality: &'static str, ext: &'static str, prior: i32, req: &'static [Tone], opt: &'static [Tone]) -> Template {
    Template { quality, ext, prior, req, opt, any: &[], any_min: 0 }
}

pub static TEMPLATES: &[Template] = &[
    // triads
    tpl("", "", 100, &[R, M3], &[P5]),
    tpl("m", "", 98, &[R, MN3], &[P5]),
    tpl("dim", "", 84, &[R, MN3, B5], &[]),
    tpl("aug", "", 83, &[R, M3, S5], &[]),
    tpl("sus2", "", 87, &[R, M2, P5], &[]),
    tpl("sus4", "", 88, &[R, P4, P5], &[]),
    // sixths (5th required so plain minor/major triads are never read as 6 chords)
    tpl("", "6", 86, &[R, M3, M6, P5], &[]),
    tpl("m", "6", 84, &[R, MN3, M6, P5], &[]),
    // sevenths
    tpl("", "7", 95, &[R, M3, B7], &[P5]),
    tpl("", "maj7", 92, &[R, M3, M7], &[P5]),
    tpl("m", "7", 93, &[R, MN3, B7], &[P5]),
    tpl("m", "(maj7)", 78, &[R, MN3, M7], &[P5]),
    tpl("dim", "7", 80, &[R, MN3, B5, BB7], &[]),
    tpl("m", "7b5", 80, &[R, MN3, B5, B7], &[]),
    tpl("", "7sus4", 82, &[R, P4, B7], &[P5]),
    tpl("", "9sus4", 70, &[R, M9, P4, B7], &[P5]),
    // added tones
    tpl("", "add9", 78, &[R, M3, M9], &[P5]),
    tpl("m", "add9", 77, &[R, MN3, M9], &[P5]),
    // ninths
    tpl("", "9", 80, &[R, M3, B7, M9], &[P5]),
    tpl("", "maj9", 80, &[R, M3, M7, M9], &[P5]),
    tpl("m", "9", 80, &[R, MN3, B7, M9], &[P5]),
    tpl("", "6/9", 75, &[R, M3, M6, M9], &[P5]),
    tpl("m", "6/9", 70, &[R, MN3, M6, M9], &[P5]),
    // elevenths / thirteenths (3rd/9th/5th/11th droppable as in common voicings)
    tpl("", "11", 72, &[R, B7, P11], &[M3, M9, P5]),
    tpl("m", "11", 72, &[R, MN3, B7, P11], &[M9, P5]),
    tpl("", "13", 72, &[R, M3, B7, M13], &[M9, P11, P5]),
    tpl("", "maj13", 70, &[R, M3, M7, M13], &[M9, P11, P5]),
    tpl("m", "13", 70, &[R, MN3, B7, M13], &[M9, P11, P5]),
    // altered / coloured
    tpl("", "7b5", 70, &[R, M3, B5, B7], &[]),
    tpl("", "7#5", 78, &[R, M3, S5, B7], &[]),
    tpl("", "maj7#5", 66, &[R, M3, S5, M7], &[]),
    tpl("", "maj7#11", 66, &[R, M3, M7, S11], &[P5]),
    tpl("", "7b9", 66, &[R, M3, B7, B9], &[P5]),
    tpl("", "7#9", 66, &[R, M3, B7, S9], &[P5]),
    tpl("", "7#11", 68, &[R, M3, B7, S11], &[P5]),
    tpl("", "7b13", 62, &[R, M3, B7, B13], &[P5]),
    // 7alt: dominant with no natural 5th/9th and at least two altered tones
    Template { quality: "", ext: "7alt", prior: 60, req: &[R, M3, B7], opt: &[], any: &[B9, S9, B5, S5], any_min: 2 },
];

pub struct Compiled {
    pub t: &'static Template,
    pub req: u16,
    pub opt: u16,
    pub any: u16,
}

fn mask(tones: &[Tone]) -> u16 {
    tones.iter().fold(0, |m, t| m | (1 << t.semi))
}

pub fn compiled() -> &'static [Compiled] {
    static C: OnceLock<Vec<Compiled>> = OnceLock::new();
    C.get_or_init(|| {
        TEMPLATES
            .iter()
            .map(|t| Compiled { t, req: mask(t.req), opt: mask(t.opt), any: mask(t.any) })
            .collect()
    })
}

impl Compiled {
    /// `rel` has bit `i` set when the pitch class `i` semitones above the candidate root is present.
    pub fn matches(&self, rel: u16) -> bool {
        rel & self.req == self.req
            && rel & !(self.req | self.opt | self.any) == 0
            && (rel & self.any).count_ones() >= self.t.any_min
    }
}

impl Template {
    pub fn tones(&self) -> impl Iterator<Item = &Tone> {
        self.req.iter().chain(self.opt.iter()).chain(self.any.iter())
    }
    pub fn tone_at(&self, semi: u8) -> Option<&Tone> {
        self.tones().find(|t| t.semi == semi)
    }
}
