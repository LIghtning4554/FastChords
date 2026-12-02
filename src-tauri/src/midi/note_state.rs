//! Held / sustained note bookkeeping (pedal-aware).
use super::parser::MidiEvent;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoteState {
    held: u128,
    sustained: u128,
    pedal: bool,
}

fn bit(n: u8) -> u128 {
    1u128 << (n & 0x7F)
}

fn list(m: u128) -> Vec<u8> {
    (0..128u8).filter(|&n| m & bit(n) != 0).collect()
}

impl NoteState {
    /// Apply an event; returns true when anything visible changed.
    pub fn apply(&mut self, ev: MidiEvent) -> bool {
        let before = *self;
        match ev {
            MidiEvent::NoteOn(n, _) => {
                self.held |= bit(n);
                self.sustained &= !bit(n); // re-struck: now genuinely held
            }
            MidiEvent::NoteOff(n) => {
                if self.held & bit(n) != 0 {
                    self.held &= !bit(n);
                    if self.pedal {
                        self.sustained |= bit(n);
                    }
                }
            }
            MidiEvent::Sustain(down) => {
                self.pedal = down;
                if !down {
                    self.sustained = 0;
                }
            }
            MidiEvent::AllNotesOff => self.clear_notes(),
        }
        *self != before
    }

    fn clear_notes(&mut self) {
        self.held = 0;
        self.sustained = 0;
    }

    /// Panic: drop all notes and release the virtual pedal.
    pub fn clear(&mut self) -> bool {
        let before = *self;
        self.clear_notes();
        self.pedal = false;
        *self != before
    }

    pub fn held(&self) -> Vec<u8> {
        list(self.held)
    }
    pub fn sustained(&self) -> Vec<u8> {
        list(self.sustained)
    }
    pub fn pedal(&self) -> bool {
        self.pedal
    }
    /// Notes that count toward the chord.
    pub fn sounding(&self, include_sustained: bool) -> Vec<u8> {
        list(if include_sustained { self.held | self.sustained } else { self.held })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use MidiEvent::*;

    #[test]
    fn hold_and_release() {
        let mut s = NoteState::default();
        assert!(s.apply(NoteOn(60, 90)));
        assert!(s.apply(NoteOn(64, 90)));
        assert_eq!(s.held(), [60, 64]);
        assert!(s.apply(NoteOff(60)));
        assert_eq!(s.held(), [64]);
        assert!(!s.apply(NoteOff(60))); // duplicate off: no change
    }

    #[test]
    fn pedal_sustains_released_notes() {
        let mut s = NoteState::default();
        s.apply(NoteOn(60, 90));
        s.apply(NoteOn(64, 90));
        s.apply(Sustain(true));
        s.apply(NoteOff(60));
        assert_eq!(s.held(), [64]);
        assert_eq!(s.sustained(), [60]);
        assert_eq!(s.sounding(true), [60, 64]);
        assert_eq!(s.sounding(false), [64]);
        s.apply(Sustain(false));
        assert!(s.sustained().is_empty());
        assert_eq!(s.sounding(true), [64]);
    }

    #[test]
    fn restrike_moves_back_to_held() {
        let mut s = NoteState::default();
        s.apply(Sustain(true));
        s.apply(NoteOn(60, 90));
        s.apply(NoteOff(60));
        assert_eq!(s.sustained(), [60]);
        s.apply(NoteOn(60, 90));
        assert_eq!((s.held(), s.sustained()), (vec![60], vec![]));
    }

    #[test]
    fn all_notes_off_and_panic() {
        let mut s = NoteState::default();
        s.apply(Sustain(true));
        s.apply(NoteOn(60, 90));
        s.apply(NoteOff(60));
        s.apply(NoteOn(62, 90));
        assert!(s.apply(AllNotesOff));
        assert!(s.held().is_empty() && s.sustained().is_empty());
        assert!(s.pedal()); // CC123 does not touch the pedal
        s.apply(NoteOn(62, 90));
        assert!(s.clear());
        assert!(!s.pedal() && s.held().is_empty());
    }
}
