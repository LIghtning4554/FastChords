//! Letter+accidental note spelling primitives.

pub const NAT_PC: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
const LETTERS: [char; 7] = ['C', 'D', 'E', 'F', 'G', 'A', 'B'];

/// A spelled pitch class: letter index (C=0 … B=6) plus accidental count (+sharps / −flats).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spell {
    pub letter: u8,
    pub acc: i8,
}

impl Spell {
    pub const fn new(letter: u8, acc: i8) -> Self {
        Spell { letter, acc }
    }

    pub fn pc(self) -> u8 {
        (NAT_PC[self.letter as usize] + self.acc as i32).rem_euclid(12) as u8
    }

    pub fn name(self) -> String {
        let mut s = String::with_capacity(3);
        s.push(LETTERS[self.letter as usize]);
        let c = if self.acc > 0 { '#' } else { 'b' };
        for _ in 0..self.acc.unsigned_abs() {
            s.push(c);
        }
        s
    }

    /// Spell the note `semi` semitones above `self`, `step` letter-steps up (1 = same letter, 3 = a third, …).
    pub fn above(self, semi: u8, step: u8) -> Spell {
        let letter = (self.letter + step - 1) % 7;
        let target = (self.pc() as i32 + semi as i32).rem_euclid(12);
        let mut d = (target - NAT_PC[letter as usize]).rem_euclid(12);
        if d > 6 {
            d -= 12;
        }
        Spell { letter, acc: d as i8 }
    }

    /// Readability cost: lower is better. Double accidentals and E#/B#/Fb/Cb are penalised.
    pub fn cost(self) -> u32 {
        let base = match self.acc.unsigned_abs() {
            0 => 0,
            1 => 1,
            2 => 3,
            _ => 6,
        };
        let awkward = matches!((self.letter, self.acc), (2, 1) | (6, 1) | (3, -1) | (0, -1));
        base + awkward as u32
    }
}

/// Candidate spellings for a pitch class (preferred "default" first: flats for Db/Eb/Ab/Bb, sharp for F#).
pub fn options(pc: u8) -> &'static [Spell] {
    static OPTS: [&[Spell]; 12] = [
        &[Spell::new(0, 0)],
        &[Spell::new(1, -1), Spell::new(0, 1)],
        &[Spell::new(1, 0)],
        &[Spell::new(2, -1), Spell::new(1, 1)],
        &[Spell::new(2, 0)],
        &[Spell::new(3, 0)],
        &[Spell::new(3, 1), Spell::new(4, -1)],
        &[Spell::new(4, 0)],
        &[Spell::new(5, -1), Spell::new(4, 1)],
        &[Spell::new(5, 0)],
        &[Spell::new(6, -1), Spell::new(5, 1)],
        &[Spell::new(6, 0)],
    ];
    OPTS[(pc % 12) as usize]
}

/// The sharp (`sharp = true`) or flat spelling of a pitch class; naturals are returned as-is.
pub fn pick_pref(pc: u8, sharp: bool) -> Spell {
    let o = options(pc);
    o.iter()
        .copied()
        .find(|s| if sharp { s.acc > 0 } else { s.acc < 0 })
        .unwrap_or(o[0])
}
