use super::{
    output::Mixer,
    synth::{RATE, Sound, loudness, make},
    *,
};

fn peak(sound: &Sound) -> f32 {
    sound.iter().flatten().fold(0.0, |most, value| value.abs().max(most))
}

#[test]
fn sounds_are_short_and_clean() {
    for cue in Cue::ALL {
        let sound = make(cue);
        let longest = match cue {
            Cue::Move => 0.06,
            Cue::Launch | Cue::Start => 2.3,
            _ => 0.4,
        };
        assert!(sound.len() as f32 / RATE as f32 <= longest, "{cue:?} is too long");
        assert!(sound.iter().flatten().all(|value| value.is_finite()), "{cue:?}");
        let peak = peak(&sound);
        assert!((0.01..0.5).contains(&peak), "{cue:?} peaks at {peak}");
        // Starting or ending anywhere but at zero is heard as a click.
        for frame in [sound[0], sound[sound.len() - 1]] {
            assert!(frame.iter().all(|value| value.abs() < peak * 0.002), "{cue:?} {frame:?}");
        }
        let jump = sound.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
        assert!(jump < peak * 0.25, "{cue:?} jumps by {jump}");
        let middle = sound.iter().map(|frame| frame[0] + frame[1]).sum::<f32>() / sound.len() as f32;
        assert!(middle.abs() < peak * 0.01, "{cue:?} is off centre by {middle}");
    }
}

#[test]
fn sounds_are_balanced() {
    let of = |cue| loudness(&make(cue));
    for cue in Cue::ALL {
        assert!(cue == Cue::Move || of(cue) > of(Cue::Move), "{cue:?} is quieter than moving");
        assert!(cue == Cue::Launch || of(cue) < of(Cue::Launch), "{cue:?} is louder than launching");
    }
}

#[test]
fn many_sounds_at_once_never_clip() {
    let mut mixer = Mixer::new();
    for _ in 0..40 {
        mixer.play(Play { cue: Cue::Choose, gain: 1.0, pitch: 1.0 });
    }
    let most = (0..RATE).flat_map(|_| mixer.next(RATE as f32)).fold(0.0_f32, |most, value| value.abs().max(most));
    assert!(most > 0.6 && most < 1.0, "{most}");
}

#[test]
fn fades_out_and_comes_back() {
    let mut mixer = Mixer::new();
    let play = Play { cue: Cue::Launch, gain: 1.0, pitch: 1.0 };
    mixer.play(play);
    (0..RATE / 4).for_each(|_| _ = mixer.next(RATE as f32));
    mixer.hush();
    (0..RATE / 3).for_each(|_| _ = mixer.next(RATE as f32));
    assert_eq!(mixer.next(RATE as f32), [0.0; 2]);
    mixer.play(play);
    assert!((0..RATE / 4).any(|_| mixer.next(RATE as f32)[0].abs() > 0.05));
}

#[test]
fn long_sounds_make_room() {
    let mut mixer = Mixer::new();
    mixer.play(Play { cue: Cue::Start, gain: 1.0, pitch: 1.0 });
    (0..RATE / 2).for_each(|_| _ = mixer.next(RATE as f32));
    mixer.play(Play { cue: Cue::Move, gain: 1.0, pitch: 1.0 });
    let frames: Sound = (0..RATE / 2).map(|_| mixer.next(RATE as f32)).collect();
    assert!(peak(&frames) > 0.05 && frames[RATE as usize * 3 / 10..].iter().all(|frame| *frame == [0.0; 2]));
}

fn at(seconds: f32) -> Duration {
    Duration::from_secs_f32(seconds)
}

#[test]
fn holding_a_direction_stays_calm() {
    let mut taste = Taste::default();
    let heard: Vec<_> = (0..=36).filter_map(|i| taste.pick(Cue::Move, at(1.0 + i as f32 * 0.055))).collect();
    assert!((15..=20).contains(&heard.len()), "{} in two seconds", heard.len());
    assert!(heard[heard.len() - 1].gain < heard[0].gain * 0.55);
    assert!(heard.windows(2).any(|w| w[0].pitch != w[1].pitch));
    assert!(heard.iter().all(|play| (0.97..1.03).contains(&play.pitch) && play.gain < 1.2));
    // A rest brings the full level back.
    assert!(taste.pick(Cue::Move, at(4.0)).is_some_and(|play| play.gain > 0.8));
}

#[test]
fn pushing_on_at_the_edge_is_heard_once() {
    let mut taste = Taste::default();
    let repeats = [0.0, 0.36, 0.47, 0.58, 0.69, 0.8, 0.855, 0.91, 1.2];
    assert_eq!(repeats.iter().filter(|&&t| taste.pick(Cue::Edge, at(5.0 + t)).is_some()).count(), 1);
    assert!(taste.pick(Cue::Edge, at(7.0)).is_some());
}

#[test]
fn quiet_after_a_launch() {
    let mut taste = Taste::default();
    assert!(taste.pick(Cue::Launch, at(1.0)).is_some());
    assert!(taste.pick(Cue::Move, at(2.0)).is_none());
    assert!(taste.pick(Cue::Launch, at(3.0)).is_none());
    // The game did not start, so the user is still here.
    assert!(taste.pick(Cue::Error, at(4.0)).is_some());
    assert!(taste.pick(Cue::Move, at(5.0)).is_some());
}

/// Writes every sound and a short session to a folder:
/// `ONLAUNCHER_SOUNDS=/some/folder cargo test write_sounds -- --ignored`
#[test]
#[ignore = "writes files"]
fn write_sounds() {
    let folder =
        std::path::PathBuf::from(std::env::var_os("ONLAUNCHER_SOUNDS").expect("ONLAUNCHER_SOUNDS is a folder"));
    std::fs::create_dir_all(&folder).unwrap();
    let save = |name: String, sound: &Sound| std::fs::write(folder.join(name + ".wav"), wav(sound)).unwrap();
    for cue in Cue::ALL {
        save(format!("{cue:?}").to_lowercase(), &make(cue));
    }

    let mut session = vec![(0.3, Cue::Start)];
    session.extend([2.6, 2.95, 3.3, 3.5, 3.68].map(|t| (t, Cue::Move)));
    // Holding right all the way to the end.
    session.extend([4.4, 4.76].map(|t| (t, Cue::Move)));
    session.extend((1..=8).map(|i| (4.76 + i as f32 * 0.11, Cue::Move)));
    session.extend((1..=14).map(|i| (5.64 + i as f32 * 0.055, Cue::Move)));
    session.extend((1..=8).map(|i| (6.41 + i as f32 * 0.055, Cue::Edge)));
    session.extend([(7.8, Cue::Toggle), (8.3, Cue::Toggle), (9.0, Cue::Move), (9.3, Cue::Move), (10.0, Cue::Open)]);
    session.extend([(11.2, Cue::Move), (11.6, Cue::Shelf), (12.6, Cue::Back), (13.6, Cue::Tab), (14.4, Cue::Move)]);
    session.extend([(14.7, Cue::Move), (15.2, Cue::Choose), (16.2, Cue::Error), (17.2, Cue::Back), (18.0, Cue::Move)]);
    session.extend([(18.3, Cue::Move), (18.9, Cue::Open), (20.0, Cue::Launch)]);
    let (mut mixer, mut taste, mut next) = (Mixer::new(), Taste::default(), session.into_iter().peekable());
    let demo: Sound = (0..23 * RATE)
        .map(|frame| {
            let now = frame as f32 / RATE as f32;
            while let Some((_, cue)) = next.next_if(|(t, _)| *t <= now) {
                taste.pick(cue, at(now)).into_iter().for_each(|play| mixer.play(play));
            }
            mixer.next(RATE as f32)
        })
        .collect();
    save("demo".into(), &demo);
}

/// 16-bit stereo.
fn wav(sound: &Sound) -> Vec<u8> {
    let size = sound.len() as u32 * 4;
    let mut file = b"RIFF".to_vec();
    file.extend((36 + size).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    file.extend(RATE.to_le_bytes());
    file.extend((RATE * 4).to_le_bytes());
    file.extend(b"\x04\0\x10\0data");
    file.extend(size.to_le_bytes());
    file.extend(sound.iter().flatten().flat_map(|value| ((value * 32767.0).round() as i16).to_le_bytes()));
    file
}
