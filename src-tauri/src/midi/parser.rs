//! Raw MIDI bytes → the few events ChordLive cares about. Pure, no I/O.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MidiEvent {
    NoteOn(u8, u8),
    NoteOff(u8),
    /// CC64: `true` = pedal down (value >= 64).
    Sustain(bool),
    /// CC120 (all sound off) / CC123 (all notes off).
    AllNotesOff,
}

/// `channel`: 0 = listen to all channels, 1..=16 = only that channel.
pub fn parse(bytes: &[u8], channel: u8) -> Option<MidiEvent> {
    let status = *bytes.first()?;
    if !(0x80..0xF0).contains(&status) {
        return None;
    }
    if channel != 0 && (status & 0x0F) + 1 != channel {
        return None;
    }
    let d1 = *bytes.get(1)?;
    match status & 0xF0 {
        0x90 => {
            let vel = *bytes.get(2)?;
            Some(if vel == 0 { MidiEvent::NoteOff(d1) } else { MidiEvent::NoteOn(d1, vel) })
        }
        0x80 => Some(MidiEvent::NoteOff(d1)),
        0xB0 => {
            let v = *bytes.get(2)?;
            match d1 {
                64 => Some(MidiEvent::Sustain(v >= 64)),
                120 | 123 => Some(MidiEvent::AllNotesOff),
                _ => None,
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use MidiEvent::*;

    #[test]
    fn table() {
        let cases: &[(&[u8], u8, Option<MidiEvent>)] = &[
            (&[0x90, 60, 100], 0, Some(NoteOn(60, 100))),
            (&[0x90, 60, 0], 0, Some(NoteOff(60))), // velocity 0 = note-off
            (&[0x80, 60, 64], 0, Some(NoteOff(60))),
            (&[0xB0, 64, 127], 0, Some(Sustain(true))),
            (&[0xB0, 64, 64], 0, Some(Sustain(true))),
            (&[0xB0, 64, 63], 0, Some(Sustain(false))),
            (&[0xB0, 64, 0], 0, Some(Sustain(false))),
            (&[0xB0, 123, 0], 0, Some(AllNotesOff)),
            (&[0xB0, 120, 0], 0, Some(AllNotesOff)),
            (&[0xB0, 7, 100], 0, None),    // volume
            (&[0xE0, 0, 64], 0, None),     // pitch bend
            (&[0xF8], 0, None),            // clock
            (&[0xF0, 1, 2, 0xF7], 0, None), // sysex
            (&[0x90, 60], 0, None),        // truncated
            (&[], 0, None),
            (&[0x95, 60, 90], 6, Some(NoteOn(60, 90))), // channel 6 (index 5)
            (&[0x95, 60, 90], 1, None),
            (&[0x90, 60, 90], 1, Some(NoteOn(60, 90))),
            (&[0x9F, 60, 90], 16, Some(NoteOn(60, 90))),
            (&[0xB3, 64, 127], 4, Some(Sustain(true))),
            (&[0xB3, 64, 127], 5, None),
        ];
        for (bytes, ch, want) in cases {
            assert_eq!(parse(bytes, *ch), *want, "{bytes:02x?} ch={ch}");
        }
    }
}
