//! Table-driven chord engine tests. Notes are written as "C4 E4 G4" (C4 = MIDI 60).
use chord_engine::*;

fn midi(s: &str) -> Vec<u8> {
    s.split_whitespace()
        .map(|t| {
            let b = t.as_bytes();
            let base = match b[0] {
                b'C' => 0,
                b'D' => 2,
                b'E' => 4,
                b'F' => 5,
                b'G' => 7,
                b'A' => 9,
                b'B' => 11,
                _ => panic!("bad note {t}"),
            };
            let mut i = 1;
            let mut acc = 0i32;
            while i < b.len() && (b[i] == b'#' || b[i] == b'b') {
                acc += if b[i] == b'#' { 1 } else { -1 };
                i += 1;
            }
            let oct: i32 = t[i..].parse().unwrap();
            ((oct + 1) * 12 + base + acc) as u8
        })
        .collect()
}

#[derive(Clone, Copy)]
enum O {
    Auto,
    Sharps,
    Flats,
    Key(&'static str),
}

fn opts(o: O) -> SpellOptions {
    match o {
        O::Auto => SpellOptions::default(),
        O::Sharps => SpellOptions { accidentals: Accidentals::Sharps, key: None },
        O::Flats => SpellOptions { accidentals: Accidentals::Flats, key: None },
        O::Key(k) => SpellOptions { accidentals: Accidentals::Auto, key: Some(Key::parse(k).expect("key")) },
    }
}

struct Case {
    notes: &'static str,
    want: &'static str,
    /// If non-empty, this name must appear among the alternatives.
    alt: &'static str,
    o: O,
}

const fn c(notes: &'static str, want: &'static str) -> Case {
    Case { notes, want, alt: "", o: O::Auto }
}
const fn ca(notes: &'static str, want: &'static str, alt: &'static str) -> Case {
    Case { notes, want, alt, o: O::Auto }
}
const fn co(notes: &'static str, want: &'static str, o: O) -> Case {
    Case { notes, want, alt: "", o }
}

fn run(cases: &[Case]) {
    let mut fails = Vec::new();
    for case in cases {
        let a = analyze_notes(&midi(case.notes), &opts(case.o));
        let got = a.name().unwrap_or("<none>").to_string();
        if got != case.want {
            fails.push(format!("[{}] expected {:?} got {:?} (alts {:?})", case.notes, case.want, got,
                a.alternatives.iter().map(|x| x.name.clone()).collect::<Vec<_>>()));
        } else if !case.alt.is_empty() && !a.alternatives.iter().any(|x| x.name == case.alt) {
            fails.push(format!("[{}] {:?} ok but alt {:?} missing; alts {:?}", case.notes, got, case.alt,
                a.alternatives.iter().map(|x| x.name.clone()).collect::<Vec<_>>()));
        }
    }
    assert!(fails.is_empty(), "\n{}\n", fails.join("\n"));
}

#[test]
fn single_notes() {
    run(&[
        c("C4", "C"),
        c("F#3", "F#"),
        c("Bb2", "Bb"),
        c("C#4", "C#"),
        c("Eb5", "Eb"),
        c("C3 C4 C5", "C"),
        co("Bb3", "A#", O::Sharps),
        co("C#4", "Db", O::Flats),
        co("G#3", "G#", O::Key("E")),
        co("C#4", "Db", O::Key("Db")),
    ]);
}

#[test]
fn intervals() {
    run(&[
        c("C4 Db4", "m2"),
        c("C4 D4", "M2"),
        c("C4 Eb4", "m3"),
        c("C4 E4", "M3"),
        ca("C4 F4", "P4", "F5/C"),
        c("C4 F#4", "TT"),
        ca("C4 G4", "C5", "P5"),
        c("C4 Ab4", "m6"),
        c("C4 A4", "M6"),
        c("C4 Bb4", "m7"),
        c("C4 B4", "M7"),
        c("C3 E5", "M3"),
        c("G3 C4", "P4"),
        c("E4 C5", "m6"),
    ]);
}

#[test]
fn power_chords() {
    run(&[
        c("C3 G3", "C5"),
        c("C3 G3 C4", "C5"),
        c("F#2 C#3", "F#5"),
        c("Bb2 F3 Bb3", "Bb5"),
        c("E2 B2 E3", "E5"),
    ]);
}

#[test]
fn triads_and_sus() {
    run(&[
        c("C4 E4 G4", "C"),
        c("C4 Eb4 G4", "Cm"),
        c("C4 Eb4 Gb4", "Cdim"),
        c("C4 E4 G#4", "Caug"),
        c("C4 D4 G4", "Csus2"),
        c("C4 F4 G4", "Csus4"),
        c("F#3 A3 C4", "F#dim"),
        c("D4 F#4 A4", "D"),
        c("A3 C4 E4", "Am"),
        c("G3 B3 D4", "G"),
    ]);
}

#[test]
fn sixths_and_sevenths() {
    run(&[
        c("C4 E4 G4 A4", "C6"),
        c("C4 Eb4 G4 A4", "Cm6"),
        c("C4 E4 G4 Bb4", "C7"),
        c("C4 E4 G4 B4", "Cmaj7"),
        c("C4 Eb4 G4 Bb4", "Cm7"),
        c("C4 Eb4 G4 B4", "Cm(maj7)"),
        c("C4 Eb4 Gb4 A4", "Cdim7"),
        ca("C4 Eb4 Gb4 Bb4", "Cm7b5", "Ebm6/C"),
        c("C4 F4 G4 Bb4", "C7sus4"),
        c("G3 B3 D4 F4", "G7"),
        c("F3 A3 C4 E4", "Fmaj7"),
        c("A3 C4 E4 G4", "Am7"),
        c("D3 F3 A3 C4", "Dm7"),
    ]);
}

#[test]
fn added_tone_and_ninths() {
    run(&[
        c("C4 E4 G4 D5", "Cadd9"),
        c("C4 Eb4 G4 D5", "Cmadd9"),
        c("C4 E4 G4 Bb4 D5", "C9"),
        c("C4 E4 G4 B4 D5", "Cmaj9"),
        c("C4 Eb4 G4 Bb4 D5", "Cm9"),
        c("C3 F3 G3 Bb3 D4", "C9sus4"),
        c("C3 E3 A3 D4", "C6/9"),
        c("C3 E3 G3 A3 D4", "C6/9"),
        c("C3 Eb3 G3 A3 D4", "Cm6/9"),
        c("G3 B3 D4 F4 A4", "G9"),
    ]);
}

#[test]
fn elevenths_and_thirteenths() {
    run(&[
        c("C3 E3 G3 Bb3 D4 F4", "C11"),
        c("C3 Eb3 G3 Bb3 D4 F4", "Cm11"),
        c("C3 E3 G3 Bb3 D4 A4", "C13"),
        c("C3 E3 G3 B3 D4 A4", "Cmaj13"),
        c("C3 Eb3 G3 Bb3 D4 A4", "Cm13"),
        c("C3 E3 Bb3 A4", "C13"),
        c("C3 E3 Bb3 F4", "C11"),
    ]);
}

#[test]
fn altered_dominants() {
    run(&[
        c("C3 E3 G3 Bb3 Db4", "C7b9"),
        c("C3 E3 G3 Bb3 Eb4", "C7#9"),
        c("C3 E3 G3 Bb3 F#4", "C7#11"),
        c("C3 E3 G3 Bb3 Ab4", "C7b13"),
        c("C3 E3 Bb3 Db4 Eb4", "C7alt"),
        ca("C3 E3 Bb3 Db4 Gb4", "C7alt", "F#7/C"),
        c("C3 E3 Bb3 Eb4 G#4", "C7alt"),
        ca("C3 E3 Gb3 Bb3", "C7b5", "F#7b5/C"),
        c("C3 E3 G#3 Bb3", "C7#5"),
        c("C3 E3 G3 B3 F#4", "Cmaj7#11"),
        c("C3 E3 G#3 B3", "Cmaj7#5"),
        c("C3 E3 Bb3 Db4", "C7b9"),
        c("G2 B2 F3 Ab3", "G7b9"),
        c("D3 F#3 A3 C4 Eb4", "D7b9"),
    ]);
}

#[test]
fn inversions_and_slash() {
    run(&[
        c("E3 G3 C4", "C/E"),
        c("G3 C4 E4", "C/G"),
        c("C4 E4 A4", "Am/C"),
        c("E3 A3 C4", "Am/E"),
        c("G3 A3 C4 E4", "Am7/G"),
        c("E3 G3 B3 C4", "Cmaj7/E"),
        c("B2 C3 E3 G3", "Cmaj7/B"),
        c("B2 D3 F3 G3", "G7/B"),
        c("F2 G2 B2 D3", "G7/F"),
        c("C3 D3 F3 A3", "Dm7/C"),
        c("D2 G3 B3 D4", "G/D"),
        c("Bb2 C4 E4 G4", "C7/Bb"),
        c("F#2 C4 E4 G4", "C/F#"),
        c("C#3 E4 G4 C5", "C/C#"),
        c("E3 G#3 C4", "Eaug"),
        c("A3 C4 F4", "F/A"),
        c("F3 A3 D4", "Dm/F"),
        c("Bb3 D4 G4", "Gm/Bb"),
    ]);
}

#[test]
fn missing_fifths() {
    run(&[
        c("C3 E3 Bb3", "C7"),
        c("C3 E3 B3", "Cmaj7"),
        c("C3 Eb3 Bb3", "Cm7"),
        c("C3 Eb3 B3", "Cm(maj7)"),
        c("C3 E3 Bb3 D4", "C9"),
        c("C3 E3 B3 D4", "Cmaj9"),
        c("C3 Eb3 Bb3 D4", "Cm9"),
        c("C3 E3 D4", "Cadd9"),
        c("C3 Eb3 D4", "Cmadd9"),
        c("C3 F3 Bb3", "C7sus4"),
        c("C3 E3 A3 D4", "C6/9"),
    ]);
}

#[test]
fn spread_and_doubled_voicings() {
    run(&[
        c("C2 G2 E3 C4 G4 E5", "C"),
        c("E2 C3 G3 C4", "C/E"),
        c("C2 Bb3 E4 G4 D5", "C9"),
        c("A1 E2 G3 C4 E4", "Am7"),
        c("C2 C3 G3 E4 B4", "Cmaj7"),
        c("G1 D2 G2 B2 D3 G3", "G"),
        c("F2 C3 A3 E4", "Fmaj7"),
        c("D2 A2 F3 C4 F4", "Dm7"),
        c("C1 C2 Eb4 G4 Bb4", "Cm7"),
    ]);
}

#[test]
fn ambiguity_bass_decides() {
    run(&[
        ca("C3 E3 G3 A3", "C6", "Am7/C"),
        ca("A2 C3 E3 G3", "Am7", "C6/A"),
        ca("C3 Eb3 G3 A3", "Cm6", "Am7b5/C"),
        ca("A2 C3 Eb3 G3", "Am7b5", "Cm6/A"),
        ca("C3 F3 G3", "Csus4", "Fsus2/C"),
        ca("F3 C4 G4", "Fsus2", "Csus4/F"),
        c("G2 C3 D3", "Gsus4"),
        c("C3 D3 G3", "Csus2"),
        c("D3 G3 C4", "D7sus4"),
        c("C3 Eb3 Gb3 A3", "Cdim7"),
        c("Eb3 Gb3 A3 C4", "D#dim7"),
        c("A2 C3 Eb3 Gb3", "Adim7"),
        c("F#2 A2 C3 Eb3", "F#dim7"),
        c("E3 G3 Bb3 Db4", "Edim7"),
        c("C3 E3 G3", "C"),
    ]);
}

#[test]
fn enharmonic_spelling() {
    run(&[
        c("Db3 F3 Ab3", "Db"),
        c("C#3 E#3 G#3", "Db"),
        co("Db3 F3 Ab3", "C#", O::Sharps),
        c("C#3 E3 G#3", "C#m"),
        c("Db3 Fb3 Ab3", "C#m"),
        co("C#3 E3 G#3", "Dbm", O::Flats),
        c("F#3 A#3 C#4", "F#"),
        co("F#3 A#3 C#4", "Gb", O::Flats),
        c("Bb3 D4 F4", "Bb"),
        co("Bb3 D4 F4", "A#", O::Sharps),
        c("Eb3 G3 Bb3", "Eb"),
        c("G#3 B3 D#4", "G#m"),
        c("Ab3 C4 Eb4", "Ab"),
        c("A#3 C#4 F4", "Bbm"),
        c("G#2 C3 E3", "Abaug"),
        co("G#2 C3 E3", "G#aug", O::Sharps),
        c("Eb3 Gb3 Bb3", "Ebm"),
        c("Ab3 C4 Eb4 Gb4", "Ab7"),
        c("C#3 E3 G#3 B3", "C#m7"),
        c("G#3 B3 D4 F4", "G#dim7"),
        co("G#3 B3 D4 F4", "Abdim7", O::Key("Ab")),
        co("D#3 F#3 A#3", "D#m", O::Key("E")),
        co("D#3 F#3 A#3", "Ebm", O::Key("Bb")),
        co("F#3 A3 C4", "F#dim", O::Key("G")),
        co("Gb3 Bb3 Db4", "Gb", O::Key("Gb")),
        co("Gb3 Bb3 Db4", "F#", O::Key("F#")),
        co("Db3 F3 Ab3", "C#", O::Key("C#")),
        co("A#3 D4 F4", "Bb", O::Key("A")),
        co("Eb3 G3 Bb3", "Eb", O::Key("C")),
        co("F#3 A#3 C#4 E4", "F#7", O::Key("B")),
    ]);
}

#[test]
fn tone_spelling_and_intervals_from_root() {
    let a = analyze_notes(&midi("Ab3 C4 Eb4 Gb4"), &SpellOptions::default());
    let best = a.best.unwrap();
    let names: Vec<_> = best.tones.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["Ab", "C", "Eb", "Gb"]);
    let labels: Vec<_> = best.tones.iter().map(|t| t.label.as_str()).collect();
    assert_eq!(labels, ["1", "3", "5", "b7"]);

    let a = analyze_notes(&midi("G3 Bb3 Db4 E4"), &SpellOptions::default());
    let names: Vec<_> = a.best.unwrap().tones.iter().map(|t| t.name.clone()).collect();
    assert_eq!(names, ["G", "Bb", "Db", "Fb"]);

    let a = analyze_notes(&midi("D3 F#3 A3 C4 Eb4"), &SpellOptions::default());
    let names: Vec<_> = a.best.unwrap().tones.iter().map(|t| t.name.clone()).collect();
    assert_eq!(names, ["D", "Eb", "F#", "A", "C"]);

    let a = analyze_notes(&midi("C#3 E3 G#3 B3"), &SpellOptions::default());
    let names: Vec<_> = a.best.unwrap().tones.iter().map(|t| t.name.clone()).collect();
    assert_eq!(names, ["C#", "E", "G#", "B"]);

    // Note names row follows the chord spelling.
    let a = analyze_notes(&midi("Db3 F3 Ab3"), &SpellOptions::default());
    let names: Vec<_> = a.notes.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(names, ["Db", "F", "Ab"]);
}

#[test]
fn slash_chord_parts() {
    let a = analyze_notes(&midi("G3 A3 C4 E4"), &SpellOptions::default());
    let b = a.best.unwrap();
    assert_eq!((b.root.as_str(), b.quality.as_str(), b.ext.as_str(), b.bass.as_deref()), ("A", "m", "7", Some("G")));
    assert_eq!((b.root_pc, b.bass_pc), (9, 7));
}

#[test]
fn kinds_alternatives_and_empty() {
    let o = SpellOptions::default();
    assert_eq!(analyze_notes(&[], &o).kind, Kind::Empty);
    assert_eq!(analyze_notes(&[], &o).best, None);
    assert_eq!(analyze_notes(&midi("C4"), &o).kind, Kind::Single);
    assert_eq!(analyze_notes(&midi("C4 E4"), &o).kind, Kind::Interval);
    assert_eq!(analyze_notes(&midi("C4 E4 G4"), &o).kind, Kind::Chord);
    let u = analyze_notes(&midi("C3 Db3 D3"), &o);
    assert_eq!(u.kind, Kind::Unknown);
    assert!(u.best.is_none());
    assert_eq!(u.notes.len(), 3);
    // never more than 3 alternatives, never a duplicate of the best, never duplicates among themselves
    for notes in ["C3 E3 G3 Bb3 D4", "C3 Eb3 Gb3 A3", "C3 E3 G3 B3 D4 F#4 A4", "C3 E3 G3 A3"] {
        let a = analyze_notes(&midi(notes), &o);
        assert!(a.alternatives.len() <= 3, "{notes}");
        let mut names: Vec<_> = a.alternatives.iter().map(|c| c.name.clone()).collect();
        names.push(a.best.as_ref().unwrap().name.clone());
        let n = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), n, "{notes}");
    }
    // out-of-range and duplicate note numbers are ignored
    assert_eq!(analyze_notes(&[60, 60, 64, 67, 200], &o).name(), Some("C"));
}

#[test]
fn chroma_entry_point() {
    let mut w = [0.0f32; 12];
    w[0] = 1.0;
    w[4] = 0.8;
    w[7] = 0.9;
    w[1] = 0.1; // noise below threshold
    let a = analyze_pcs(&w, None, &SpellOptions::default());
    assert_eq!(a.name(), Some("C"));
    let a = analyze_pcs(&w, Some(4), &SpellOptions::default());
    assert_eq!(a.name(), Some("C/E"));
    assert_eq!(analyze_pcs(&[0.0; 12], None, &SpellOptions::default()).kind, Kind::Empty);
}

#[test]
fn key_parsing() {
    assert_eq!(Key::parse("C").unwrap().sig, 0);
    assert_eq!(Key::parse("Am").unwrap().sig, 0);
    assert_eq!(Key::parse("Db").unwrap().sig, -5);
    assert_eq!(Key::parse("F#").unwrap().sig, 6);
    assert_eq!(Key::parse("C#m").unwrap().sig, 4);
    assert_eq!(Key::parse("Bbm").unwrap().sig, -5);
    assert!(Key::parse("G#").is_none());
    assert!(Key::parse("H").is_none());
}
