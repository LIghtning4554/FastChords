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

/// Any channel-voice message, as forwarded to the audio/VST path (`ch` is 0..=15).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MidiMsg {
    NoteOn { ch: u8, note: u8, vel: u8 },
    NoteOff { ch: u8, note: u8, vel: u8 },
    PolyPressure { ch: u8, note: u8, pressure: u8 },
    Cc { ch: u8, cc: u8, value: u8 },
    ProgramChange { ch: u8, program: u8 },
    ChannelPressure { ch: u8, pressure: u8 },
    /// -8192..=8191, 0 = centre
    PitchBend { ch: u8, value: i16 },
}

/// Parse every channel-voice message (not just the ones the chord engine uses). Same channel filter as [`parse`].
pub fn parse_all(bytes: &[u8], channel: u8) -> Option<MidiMsg> {
    let status = *bytes.first()?;
    if !(0x80..0xF0).contains(&status) {
        return None;
    }
    let ch = status & 0x0F;
    if channel != 0 && ch + 1 != channel {
        return None;
    }
    let d1 = *bytes.get(1)?;
    let d2 = bytes.get(2).copied();
    Some(match status & 0xF0 {
        0x80 => MidiMsg::NoteOff { ch, note: d1, vel: d2? },
        0x90 => {
            let vel = d2?;
            if vel == 0 {
                MidiMsg::NoteOff { ch, note: d1, vel: 0 }
            } else {
                MidiMsg::NoteOn { ch, note: d1, vel }
            }
        }
        0xA0 => MidiMsg::PolyPressure { ch, note: d1, pressure: d2? },
        0xB0 => MidiMsg::Cc { ch, cc: d1, value: d2? },
        0xC0 => MidiMsg::ProgramChange { ch, program: d1 },
        0xD0 => MidiMsg::ChannelPressure { ch, pressure: d1 },
        0xE0 => MidiMsg::PitchBend { ch, value: (((d2? as i16) << 7) | d1 as i16) - 8192 },
        _ => return None,
    })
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

    #[test]
    fn parse_all_table() {
        use MidiMsg::*;
        let cases: &[(&[u8], u8, Option<MidiMsg>)] = &[
            (&[0x90, 60, 100], 0, Some(NoteOn { ch: 0, note: 60, vel: 100 })),
            (&[0x90, 60, 0], 0, Some(NoteOff { ch: 0, note: 60, vel: 0 })),
            (&[0x83, 60, 40], 0, Some(NoteOff { ch: 3, note: 60, vel: 40 })),
            (&[0xA0, 60, 33], 0, Some(PolyPressure { ch: 0, note: 60, pressure: 33 })),
            (&[0xB0, 1, 77], 0, Some(Cc { ch: 0, cc: 1, value: 77 })),
            (&[0xB0, 64, 127], 0, Some(Cc { ch: 0, cc: 64, value: 127 })),
            (&[0xC2, 5], 0, Some(ProgramChange { ch: 2, program: 5 })),
            (&[0xD0, 90], 0, Some(ChannelPressure { ch: 0, pressure: 90 })),
            (&[0xE0, 0x00, 0x40], 0, Some(PitchBend { ch: 0, value: 0 })),
            (&[0xE0, 0x00, 0x00], 0, Some(PitchBend { ch: 0, value: -8192 })),
            (&[0xE0, 0x7F, 0x7F], 0, Some(PitchBend { ch: 0, value: 8191 })),
            (&[0xF8], 0, None),
            (&[0x90, 60], 0, None),
            (&[0x91, 60, 90], 1, None),
            (&[0x91, 60, 90], 2, Some(NoteOn { ch: 1, note: 60, vel: 90 })),
        ];
        for (bytes, ch, want) in cases {
            assert_eq!(parse_all(bytes, *ch), *want, "{bytes:02x?} ch={ch}");
        }
    }
}
