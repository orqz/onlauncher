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
    let mut limit = RepeatLimit::default();
    let heard: Vec<_> = (0..=36).filter_map(|i| limit.pick(Cue::Move, at(1.0 + i as f32 * 0.055))).collect();
    assert!((15..=20).contains(&heard.len()), "{} in two seconds", heard.len());
    assert!(heard[heard.len() - 1].gain < heard[0].gain * 0.55);
    assert!(heard.windows(2).any(|w| w[0].pitch != w[1].pitch));
    assert!(heard.iter().all(|play| (0.97..1.03).contains(&play.pitch) && play.gain < 1.2));
    // A rest brings the full level back.
    assert!(limit.pick(Cue::Move, at(4.0)).is_some_and(|play| play.gain > 0.8));
}

#[test]
fn holding_at_the_edge_plays_one_sound() {
    let mut limit = RepeatLimit::default();
    let repeats = [0.0, 0.36, 0.47, 0.58, 0.69, 0.8, 0.855, 0.91, 1.2];
    assert_eq!(repeats.iter().filter(|&&t| limit.pick(Cue::Edge, at(5.0 + t)).is_some()).count(), 1);
    assert!(limit.pick(Cue::Edge, at(7.0)).is_some());
}

#[test]
fn quiet_after_a_launch() {
    let mut limit = RepeatLimit::default();
    assert!(limit.pick(Cue::Launch, at(1.0)).is_some());
    assert!(limit.pick(Cue::Move, at(2.0)).is_none());
    assert!(limit.pick(Cue::Launch, at(3.0)).is_none());
    // The game did not start, so the user is still here.
    assert!(limit.pick(Cue::Error, at(4.0)).is_some());
    assert!(limit.pick(Cue::Move, at(5.0)).is_some());
}
