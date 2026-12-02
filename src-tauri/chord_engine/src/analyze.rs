//! Candidate generation, scoring and naming.
use crate::key::Key;
use crate::pitch::Spell;
use crate::spelling::{choose_root, default_note, extra_bass, SpellOptions};
use crate::templates::{compiled, Compiled};
use crate::{Analysis, Chord, ChordTone, Kind, NoteInfo};

const GENERIC: [&str; 12] = ["1", "b2", "2", "b3", "3", "4", "b5", "5", "b6", "6", "b7", "7"];
const INTERVAL: [&str; 12] = ["P1", "m2", "M2", "m3", "M3", "P4", "TT", "P5", "m6", "M6", "m7", "M7"];
/// Letter step used to spell the upper note of an interval (tritone is spelled as an augmented 4th).
const INTERVAL_STEP: [u8; 12] = [1, 2, 2, 3, 3, 4, 4, 5, 6, 6, 7, 7];

// ---- scoring constants (see docs / CLAUDE.md "Ranking") ----
const BASS_IS_ROOT: i32 = 30;
const BASS_CHORD_TONE: i32 = -10;
const BASS_SUS_TONE: i32 = -12;
const BASS_TENSION: i32 = -22;
const BASS_NOT_IN_CHORD: i32 = -25;
const PER_EXTRA_TONE: i32 = 4;
const OMIT_FIFTH: i32 = 2;
const OMIT_OTHER: i32 = 6;
const KEY_FIT: i32 = 3;

fn rotate(mask: u16, root: u8) -> u16 {
    (((mask as u32) >> root) | ((mask as u32) << (12 - root as u32))) as u16 & 0xFFF
}

struct Cand {
    c: &'static Compiled,
    root: u8,
    chord_mask: u16,
    nonchord_bass: bool,
    score: i32,
}

fn bass_term(label: &str) -> i32 {
    match label {
        "1" => BASS_IS_ROOT,
        "2" | "4" => BASS_SUS_TONE,
        "9" | "b9" | "#9" | "11" | "#11" | "13" | "b13" => BASS_TENSION,
        _ => BASS_CHORD_TONE,
    }
}

fn gather(mask: u16, bass: u8, nonchord: bool, key: Option<Key>, out: &mut Vec<Cand>) {
    let n = mask.count_ones() as i32;
    for root in 0..12u8 {
        if mask & (1 << root) == 0 {
            continue;
        }
        let rel = rotate(mask, root);
        for c in compiled() {
            if !c.matches(rel) {
                continue;
            }
            let mut s = c.t.prior;
            s -= PER_EXTRA_TONE * (n - 3).max(0);
            for d in c.t.opt {
                if rel & (1 << d.semi) == 0 {
                    s -= if d.semi == 7 { OMIT_FIFTH } else { OMIT_OTHER };
                }
            }
            if nonchord {
                s += BASS_NOT_IN_CHORD;
            } else {
                let b = (bass + 12 - root) % 12;
                s += c.t.tone_at(b).map_or(BASS_CHORD_TONE, |t| bass_term(t.label));
            }
            if key.map_or(false, |k| k.contains_pc(root)) {
                s += KEY_FIT;
            }
            out.push(Cand { c, root, chord_mask: mask, nonchord_bass: nonchord, score: s });
        }
    }
}

fn build_chord(cand: &Cand, bass: u8, o: &SpellOptions) -> (Chord, u32) {
    let rel = rotate(cand.chord_mask, cand.root);
    let present: Vec<(u8, u8, &'static str)> = cand
        .c
        .t
        .tones()
        .filter(|t| rel & (1 << t.semi) != 0)
        .map(|t| (t.semi, t.step, t.label))
        .collect();
    let steps: Vec<(u8, u8)> = present.iter().map(|&(s, st, _)| (s, st)).collect();
    let root = choose_root(cand.root, &steps, o);
    let mut cost = root.cost();
    let mut spells: Vec<(Spell, u8, &'static str)> = Vec::new(); // (spell, semi, label)
    for &(semi, step, label) in &present {
        let sp = root.above(semi, step);
        cost += sp.cost();
        spells.push((sp, semi, label));
    }
    if cand.nonchord_bass {
        let all: Vec<Spell> = spells.iter().map(|x| x.0).collect();
        let sp = extra_bass(bass, &all, o);
        cost += sp.cost();
        let semi = (bass + 12 - cand.root) % 12;
        spells.push((sp, semi, GENERIC[semi as usize]));
    }
    spells.sort_by_key(|x| x.1);
    let bass_name = spells.iter().find(|x| x.0.pc() == bass).map(|x| x.0.name()).unwrap_or_default();
    let root_name = root.name();
    let slash = bass != cand.root;
    let mut name = format!("{}{}{}", root_name, cand.c.t.quality, cand.c.t.ext);
    if slash {
        name.push('/');
        name.push_str(&bass_name);
    }
    let chord = Chord {
        name,
        root: root_name,
        quality: cand.c.t.quality.to_string(),
        ext: cand.c.t.ext.to_string(),
        bass: slash.then(|| bass_name),
        root_pc: cand.root,
        bass_pc: bass,
        tones: spells
            .iter()
            .map(|&(sp, _, label)| ChordTone { name: sp.name(), pc: sp.pc(), label: label.to_string() })
            .collect(),
        score: cand.score,
    };
    (chord, cost)
}

fn interval_chord(bass: u8, d: u8, o: &SpellOptions) -> Chord {
    let step = INTERVAL_STEP[d as usize];
    let b = choose_root(bass, &[(d, step)], o);
    let u = b.above(d, step);
    let name = INTERVAL[d as usize].to_string();
    Chord {
        name: name.clone(),
        root: name,
        quality: String::new(),
        ext: String::new(),
        bass: None,
        root_pc: bass,
        bass_pc: bass,
        tones: vec![
            ChordTone { name: b.name(), pc: bass, label: "1".into() },
            ChordTone { name: u.name(), pc: u.pc(), label: GENERIC[d as usize].into() },
        ],
        score: 0,
    }
}

fn power_chord(root_pc: u8, bass: u8, o: &SpellOptions) -> Chord {
    let r = choose_root(root_pc, &[(7, 5)], o);
    let f = r.above(7, 5);
    let slash = bass != root_pc;
    let bass_name = if slash { f.name() } else { String::new() };
    let mut name = format!("{}5", r.name());
    if slash {
        name.push('/');
        name.push_str(&bass_name);
    }
    Chord {
        name,
        root: r.name(),
        quality: "5".into(),
        ext: String::new(),
        bass: slash.then(|| bass_name),
        root_pc,
        bass_pc: bass,
        tones: vec![
            ChordTone { name: r.name(), pc: root_pc, label: "1".into() },
            ChordTone { name: f.name(), pc: f.pc(), label: "5".into() },
        ],
        score: 0,
    }
}

fn single(pc: u8, o: &SpellOptions) -> Chord {
    let n = default_note(pc, o).name();
    Chord {
        name: n.clone(),
        root: n.clone(),
        quality: String::new(),
        ext: String::new(),
        bass: None,
        root_pc: pc,
        bass_pc: pc,
        tones: vec![ChordTone { name: n, pc, label: "1".into() }],
        score: 0,
    }
}

/// Core analysis on a pitch-class set. `bass` must be a member of `mask`.
pub(crate) fn analyze_mask(mask: u16, bass: u8, o: &SpellOptions) -> Analysis {
    let n = mask.count_ones();
    let mut a = Analysis::empty();
    match n {
        0 => return a,
        1 => {
            a.kind = Kind::Single;
            a.best = Some(single(bass, o));
        }
        2 => {
            let other = (0..12u8).find(|&p| p != bass && mask & (1 << p) != 0).unwrap();
            let d = (other + 12 - bass) % 12;
            a.kind = if d == 7 { Kind::Chord } else { Kind::Interval };
            match d {
                7 => {
                    a.best = Some(power_chord(bass, bass, o));
                    a.alternatives.push(interval_chord(bass, d, o));
                }
                5 => {
                    a.best = Some(interval_chord(bass, d, o));
                    a.alternatives.push(power_chord(other, bass, o));
                }
                _ => a.best = Some(interval_chord(bass, d, o)),
            }
        }
        _ => {
            let mut cands = Vec::new();
            gather(mask, bass, false, o.key, &mut cands);
            if n >= 4 {
                gather(mask & !(1 << bass), bass, true, o.key, &mut cands);
            }
            let mut built: Vec<(Chord, u32)> = cands.iter().map(|c| build_chord(c, bass, o)).collect();
            built.sort_by(|a, b| {
                b.0.score
                    .cmp(&a.0.score)
                    .then(a.1.cmp(&b.1))
                    .then(a.0.root_pc.cmp(&b.0.root_pc))
                    .then(a.0.name.cmp(&b.0.name))
            });
            let mut seen = std::collections::HashSet::new();
            let mut it = built.into_iter().map(|x| x.0).filter(|c| seen.insert(c.name.clone()));
            if let Some(best) = it.next() {
                a.kind = Kind::Chord;
                a.best = Some(best);
                a.alternatives = it.take(3).collect();
            } else {
                a.kind = Kind::Unknown;
            }
        }
    }
    a
}

/// Names for every pitch class present, from the best chord's spelling (or policy defaults).
pub(crate) fn pc_names(mask: u16, a: &Analysis, o: &SpellOptions) -> [String; 12] {
    let mut names: [String; 12] = Default::default();
    if let Some(best) = &a.best {
        for t in &best.tones {
            names[t.pc as usize] = t.name.clone();
        }
    }
    for pc in 0..12u8 {
        if mask & (1 << pc) != 0 && names[pc as usize].is_empty() {
            names[pc as usize] = default_note(pc, o).name();
        }
    }
    names
}

pub fn analyze_notes(notes: &[u8], o: &SpellOptions) -> Analysis {
    let mut v: Vec<u8> = notes.iter().copied().filter(|&n| n < 128).collect();
    v.sort_unstable();
    v.dedup();
    if v.is_empty() {
        return Analysis::empty();
    }
    let mask = v.iter().fold(0u16, |m, &n| m | (1 << (n % 12)));
    let bass = v[0] % 12;
    let mut a = analyze_mask(mask, bass, o);
    let names = pc_names(mask, &a, o);
    a.notes = v
        .iter()
        .map(|&m| NoteInfo { midi: Some(m), pc: m % 12, name: names[(m % 12) as usize].clone() })
        .collect();
    a
}

/// Chroma entry point (Stage 2): `weights[pc]` is the energy of each pitch class.
/// Pitch classes above 25 % of the strongest count as present. `bass_pc` defaults to the strongest.
pub fn analyze_pcs(weights: &[f32; 12], bass_pc: Option<u8>, o: &SpellOptions) -> Analysis {
    let max = weights.iter().copied().fold(0.0f32, f32::max);
    if max <= 0.0 {
        return Analysis::empty();
    }
    let mut mask = 0u16;
    for (pc, &w) in weights.iter().enumerate() {
        if w >= 0.25 * max {
            mask |= 1 << pc;
        }
    }
    let strongest = weights.iter().position(|&w| w == max).unwrap() as u8;
    let bass = bass_pc.map(|b| b % 12).filter(|&b| mask & (1 << b) != 0).unwrap_or(strongest);
    let mut a = analyze_mask(mask, bass, o);
    let names = pc_names(mask, &a, o);
    a.notes = (0..12u8)
        .map(|i| (bass + i) % 12)
        .filter(|&pc| mask & (1 << pc) != 0)
        .map(|pc| NoteInfo { midi: None, pc, name: names[pc as usize].clone() })
        .collect();
    a
}
