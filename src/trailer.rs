//! Plays the trailer of a game. `views/page/trailer.rs` shows it.
mod clock;
mod decode;

use crate::{
    art::Art,
    aside::{Phase, Trip},
    rest::Rest,
    sound::{self, Speaker, track::Track},
    state::{App, Stage},
};
use bevy::prelude::*;
use clock::Clock;
use decode::{Decoder, News, PICTURES};
use onlauncher_core::meta::trailer::{Stream, ffmpeg};
use std::{collections::VecDeque, sync::Arc};

/// Frames to have before it starts, so that a moment without news from ffmpeg goes unnoticed.
const READY: usize = PICTURES - 3;
/// The renderer is a frame behind, so a picture is left alone for this many frames after it was replaced.
const LEFT_ALONE: u8 = 3;
/// A trailer that stops this many seconds early broke off.
const EARLY: f64 = 3.0;

/// The trailer that plays right now.
#[derive(Resource, Default)]
pub struct Player {
    reel: Option<Reel>,
    /// The picture to show, once there is one. It stays for as long as somebody holds it.
    pub picture: Option<Handle<Image>>,
    /// How much of it was seen, from 0 to 1.
    pub part: f32,
}

struct Reel {
    decoder: Decoder,
    stream: Option<Stream>,
    track: Option<Arc<Track>>,
    clock: Clock,
    pictures: Vec<Handle<Image>>,
    /// The pictures with the frames to come. `first` is the number of the first of them.
    frames: VecDeque<usize>,
    first: u64,
    shown: Option<usize>,
    /// Replaced pictures, and for how many frames to leave them alone.
    replaced: VecDeque<(usize, u8)>,
    /// Every frame is here or was shown.
    complete: bool,
}

impl Reel {
    /// Gives back the pictures that the renderer is done with. Call it in every frame, or no more will come.
    fn tidy(&mut self) {
        for (_, left) in &mut self.replaced {
            *left -= 1;
        }
        while let Some((picture, _)) = self.replaced.pop_front_if(|(_, left)| *left == 0) {
            self.decoder.free(picture);
        }
    }

    /// Goes on to the frame with this number, or as close to it as there are frames.
    fn turn_to(&mut self, due: u64) -> Option<&Handle<Image>> {
        let before = self.shown;
        while self.first <= due
            && let Some(next) = self.frames.pop_front()
        {
            self.first += 1;
            self.replaced.extend(self.shown.replace(next).map(|old| (old, LEFT_ALONE)));
        }
        (self.shown != before).then(|| self.pictures.get(self.shown?)).flatten()
    }
}

impl Drop for Reel {
    fn drop(&mut self) {
        if let Some(track) = &self.track {
            track.end();
        }
    }
}

pub fn plugin(app: &mut bevy::app::App) {
    // Also while the app has stepped aside, since nothing may play then.
    app.init_resource::<Player>().add_systems(Update, play.after(crate::receive).before(crate::views::Draw));
}

fn play(
    time: Res<Time>,
    trip: Res<Trip>,
    window: Option<Single<&Window>>,
    speaker: Option<Res<Speaker>>,
    mut app: ResMut<App>,
    mut art: ResMut<Art>,
    mut images: ResMut<Assets<Image>>,
    mut player: ResMut<Player>,
    mut rest: ResMut<Rest>,
) {
    let player = &mut *player;
    let app = app.bypass_change_detection();
    if !matches!(trip.phase, Phase::Home | Phase::Returning) || window.is_none() {
        app.trailer = None;
    }
    app.keep_trailer();
    let Some(trailer) = &app.trailer else {
        // This also ends ffmpeg.
        if player.reel.is_some() || player.picture.is_some() {
            *player = default();
        }
        return;
    };
    if trailer.stage == Stage::Failed {
        player.reel = None;
        return;
    }
    let gain = sound::gain(&app.config.sound);
    if player.reel.is_none() {
        *player = default();
        let (Some(ffmpeg), Some(card)) = (ffmpeg(), art.card()) else { return app.trailer_failed("ffmpeg is gone") };
        let height = window.as_ref().map_or(1080, |window| window.physical_height());
        let (track, sender) = speaker
            .filter(|_| gain.is_some())
            .map(|speaker| {
                let (track, sender) = Track::new();
                let track = Arc::new(track);
                speaker.follow(track.clone());
                (track, sender)
            })
            .unzip();
        player.reel = Some(Reel {
            decoder: Decoder::start(ffmpeg, trailer.address.clone(), height, card, sender),
            stream: None,
            track,
            clock: default(),
            pictures: default(),
            frames: default(),
            first: 0,
            shown: None,
            replaced: default(),
            complete: false,
        });
    }
    let Some(reel) = &mut player.reel else { return };

    while let Some(news) = reel.decoder.next() {
        match news {
            News::Found(stream, pictures) => {
                reel.stream = Some(stream);
                reel.pictures = pictures.into_iter().map(|picture| art.adopt(picture, &mut images)).collect();
                (0..reel.pictures.len()).for_each(|picture| reel.decoder.free(picture));
            }
            News::Frame(picture) => reel.frames.push_back(picture),
            News::End => reel.complete = true,
            News::Failed(why) => return app.trailer_failed(&why),
        }
    }
    let Some((rate, seconds)) = reel.stream.as_ref().map(|stream| (stream.rate, stream.seconds)) else {
        return rest.stir();
    };

    reel.tidy();
    // Sound is only heard while the window has the focus, and the picture waits for it.
    let focused = window.is_some_and(|window| window.focused);
    let wanted = focused && !trailer.paused;
    let mut stage = trailer.stage;
    if stage == Stage::Loading && (reel.frames.len() >= READY || reel.complete) {
        stage = Stage::Playing;
    }
    if wanted && stage == Stage::Playing {
        reel.clock.tick(time.delta_secs_f64(), reel.track.as_ref().map_or(0.0, |track| track.heard()));
    }
    let due = (reel.clock.at * rate) as u64;
    if stage == Stage::Playing
        && let Some(picture) = reel.turn_to(due)
    {
        player.picture = Some(picture.clone());
    }
    let late = reel.frames.is_empty() && reel.first <= due;
    if late && !reel.complete {
        stage = Stage::Loading;
    }
    if let Some(track) = &reel.track {
        track.set_gain(gain.unwrap_or(0.0));
        track.lead(wanted && stage == Stage::Playing, reel.clock.at);
    }
    player.part = (reel.clock.at / seconds).clamp(0.0, 1.0) as f32;
    let broke = reel.clock.at < seconds - EARLY;
    if wanted {
        rest.stir();
    }
    match late && reel.complete {
        true if broke => app.trailer_failed("it broke off"),
        true => app.close_trailer(),
        false => app.set_trailer_stage(stage),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reel(frames: usize) -> Reel {
        Reel {
            decoder: Decoder::stub(),
            stream: None,
            track: None,
            clock: default(),
            pictures: (0..PICTURES).map(|_| Handle::default()).collect(),
            frames: (0..frames).collect(),
            first: 0,
            shown: None,
            replaced: default(),
            complete: false,
        }
    }

    #[test]
    fn frames_come_in_their_turn_and_late_ones_are_skipped() {
        let mut reel = reel(6);
        let shown: Vec<_> = [0, 0, 1, 1, 4].into_iter().map(|due| (reel.turn_to(due).is_some(), reel.shown)).collect();
        assert_eq!(shown, [(true, Some(0)), (false, Some(0)), (true, Some(1)), (false, Some(1)), (true, Some(4))]);
        assert_eq!((reel.first, reel.frames.len()), (5, 1));
        // Without a new frame the last one stays.
        reel.turn_to(20);
        assert!(reel.turn_to(21).is_none() && reel.shown == Some(5));
    }

    #[test]
    fn a_picture_is_left_alone_until_the_renderer_is_done_with_it() {
        let mut reel = reel(3);
        reel.turn_to(0);
        reel.turn_to(1);
        for _ in 1..LEFT_ALONE {
            reel.tidy();
            assert_eq!(reel.replaced.len(), 1);
        }
        reel.tidy();
        assert!(reel.replaced.is_empty());
    }
}
