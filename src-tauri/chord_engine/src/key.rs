//! Musical key (major/minor) used for enharmonic spelling and a small ranking hint.
use crate::pitch::{Spell, NAT_PC};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    /// Key signature: +n sharps, −n flats (−7..=7).
    pub sig: i8,
    pub minor: bool,
}

const SHARP_ORDER: [u8; 7] = [3, 0, 4, 1, 5, 2, 6]; // F C G D A E B
const FLAT_ORDER: [u8; 7] = [6, 2, 5, 1, 4, 0, 3]; // B E A D G C F

impl Key {
    /// Parse "C", "Db", "F#", "Am", "C#m", "Bbm", "F# minor".
    pub fn parse(s: &str) -> Option<Key> {
        let s = s.trim();
        let mut chars = s.chars();
        let l = chars.next()?.to_ascii_uppercase();
        let fifths = match l {
            'C' => 0,
            'D' => 2,
            'E' => 4,
            'F' => -1,
            'G' => 1,
            'A' => 3,
            'B' => 5,
            _ => return None,
        };
        let rest: &str = chars.as_str();
        let (acc, rest) = match rest.chars().next() {
            Some('#') => (1, &rest[1..]),
            Some('b') => (-1, &rest[1..]),
            _ => (0, rest),
        };
        let rest = rest.trim().to_ascii_lowercase();
        let minor = match rest.as_str() {
            "" | "maj" | "major" => false,
            "m" | "min" | "minor" => true,
            _ => return None,
        };
        let sig = fifths + 7 * acc - if minor { 3 } else { 0 };
        if !(-7..=7).contains(&sig) {
            return None;
        }
        Some(Key { sig: sig as i8, minor })
    }

    fn major_tonic_pc(self) -> u8 {
        (self.sig as i32 * 7).rem_euclid(12) as u8
    }

    pub fn contains_pc(self, pc: u8) -> bool {
        let rel = (pc as i32 - self.major_tonic_pc() as i32).rem_euclid(12);
        matches!(rel, 0 | 2 | 4 | 5 | 7 | 9 | 11)
    }

    /// Name of a diatonic pitch class as spelled by the key signature.
    pub fn diatonic_spell(self, pc: u8) -> Option<Spell> {
        for letter in 0..7u8 {
            let acc: i8 = if self.sig > 0 && SHARP_ORDER[..self.sig as usize].contains(&letter) {
                1
            } else if self.sig < 0 && FLAT_ORDER[..(-self.sig) as usize].contains(&letter) {
                -1
            } else {
                0
            };
            if (NAT_PC[letter as usize] + acc as i32).rem_euclid(12) == pc as i32 {
                return Some(Spell::new(letter, acc));
            }
        }
        None
    }
}
