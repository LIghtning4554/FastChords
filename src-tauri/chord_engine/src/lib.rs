//! Pure chord-detection engine. No UI, no Tauri, no I/O.
//!
//! Entry points:
//! * [`analyze_notes`] – MIDI note numbers currently sounding (lowest note = bass).
//! * [`analyze_pcs`]   – a 12-bin chroma vector (reserved for Stage 2 audio analysis).
//!
//! Ranking (higher score wins): template commonness prior, −4 per tone beyond a triad,
//! −2/−6 per omitted optional 5th/other tone, bass hint (+30 root in bass, −10 chord tone,
//! −12 sus tone, −22 tension, −25 bass outside the chord), +3 for a diatonic root in the chosen key.
//! Ties: fewer/cleaner accidentals, then lower root pitch class.

mod analyze;
mod key;
mod pitch;
mod spelling;
mod templates;

pub use analyze::{analyze_notes, analyze_pcs};
pub use key::Key;
pub use spelling::{Accidentals, SpellOptions};

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Empty,
    Single,
    Interval,
    Chord,
    /// Three or more pitch classes that match no known chord.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChordTone {
    pub name: String,
    pub pc: u8,
    /// Interval from the root: "1", "b3", "5", "b7", "9", "#11", "13" …
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Chord {
    /// Full symbol, e.g. "Am7/G".
    pub name: String,
    /// Large display part: root letter (or interval name for intervals).
    pub root: String,
    /// "" | "m" | "dim" | "aug" | "sus2" | "sus4" | "5"
    pub quality: String,
    /// Small display part: "7", "maj7", "7b9", "add9", …
    pub ext: String,
    /// Slash bass note when the bass is not the root.
    pub bass: Option<String>,
    pub root_pc: u8,
    pub bass_pc: u8,
    /// Tones sorted by interval from the root.
    pub tones: Vec<ChordTone>,
    pub score: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NoteInfo {
    pub midi: Option<u8>,
    pub pc: u8,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Analysis {
    pub kind: Kind,
    pub best: Option<Chord>,
    /// Up to 3 other interpretations, best first.
    pub alternatives: Vec<Chord>,
    /// Sounding notes, lowest first.
    pub notes: Vec<NoteInfo>,
}

impl Analysis {
    pub fn empty() -> Self {
        Analysis { kind: Kind::Empty, best: None, alternatives: Vec::new(), notes: Vec::new() }
    }
    pub fn name(&self) -> Option<&str> {
        self.best.as_ref().map(|c| c.name.as_str())
    }
}
