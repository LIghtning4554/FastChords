//! Enharmonic spelling policy: Auto / Sharps / Flats, optionally guided by a key.
use crate::key::Key;
use crate::pitch::{options, pick_pref, Spell};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Accidentals {
    #[default]
    Auto,
    Sharps,
    Flats,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpellOptions {
    pub accidentals: Accidentals,
    pub key: Option<Key>,
}

/// Spell a chord root so the whole chord reads with the fewest/cleanest accidentals.
/// `tones` are `(semitones above root, letter step)` for the chord tones present.
pub fn choose_root(pc: u8, tones: &[(u8, u8)], o: &SpellOptions) -> Spell {
    match o.accidentals {
        Accidentals::Sharps => return pick_pref(pc, true),
        Accidentals::Flats => return pick_pref(pc, false),
        Accidentals::Auto => {}
    }
    let mut prefer_sharp = false;
    if let Some(k) = o.key {
        if let Some(s) = k.diatonic_spell(pc) {
            return s;
        }
        prefer_sharp = k.sig > 0;
    }
    let mut opts: Vec<Spell> = options(pc).to_vec();
    if prefer_sharp {
        opts.sort_by_key(|s| -(s.acc as i32)); // sharp first
    }
    let mut best = opts[0];
    let mut best_cost = u32::MAX;
    for r in opts {
        let cost = r.cost() + tones.iter().map(|&(semi, step)| r.above(semi, step).cost()).sum::<u32>();
        if cost < best_cost {
            best_cost = cost;
            best = r;
        }
    }
    best
}

/// Spell a lone pitch class (single note, unrecognised cluster) using policy defaults.
pub fn default_note(pc: u8, o: &SpellOptions) -> Spell {
    match o.accidentals {
        Accidentals::Sharps => return pick_pref(pc, true),
        Accidentals::Flats => return pick_pref(pc, false),
        Accidentals::Auto => {}
    }
    if let Some(k) = o.key {
        if let Some(s) = k.diatonic_spell(pc) {
            return s;
        }
        if k.sig > 0 {
            return pick_pref(pc, true);
        }
        if k.sig < 0 {
            return pick_pref(pc, false);
        }
    }
    if pc == 1 {
        return pick_pref(1, true); // lone "C#" reads better than "Db"
    }
    options(pc)[0]
}

/// Spell a bass note that is not part of the chord, matching the chord's accidental flavour.
pub fn extra_bass(pc: u8, chord: &[Spell], o: &SpellOptions) -> Spell {
    if o.accidentals == Accidentals::Auto && o.key.is_none() {
        if chord.iter().any(|s| s.acc < 0) {
            return pick_pref(pc, false);
        }
        if chord.iter().any(|s| s.acc > 0) {
            return pick_pref(pc, true);
        }
    }
    default_note(pc, o)
}
