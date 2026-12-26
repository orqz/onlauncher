//! Keeps the picture and the sound together.

/// Seconds without news from the sound until the picture goes on by itself.
const SILENT: f64 = 0.2;
/// Further apart than this the sound skips ahead by itself, see `sound::track`.
const APART: f64 = 0.25;
/// How fast a small difference goes away.
const PULL: f64 = 3.0;

/// Goes with the screen, which makes the picture smooth, and is drawn gently to where the sound is.
#[derive(Default, Debug)]
pub struct Clock {
    /// Seconds since the start of the trailer.
    pub at: f64,
    heard: f64,
    /// Seconds since `heard` last changed.
    since: f64,
}

impl Clock {
    pub fn tick(&mut self, dt: f64, heard: f64) {
        self.at += dt;
        if heard != self.heard {
            (self.heard, self.since) = (heard, 0.0);
        } else {
            self.since += dt;
        }
        // The sound moves on in steps, one for each buffer.
        let apart = self.heard + self.since - self.at;
        if self.heard > 0.0 && self.since < SILENT && apart.abs() < APART {
            // Never backwards.
            self.at += (apart * (1.0 - (-PULL * dt).exp())).max(-dt);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f64 = 1.0 / 180.0;

    #[test]
    fn follows_the_sound_without_steps() {
        let mut clock = Clock::default();
        let mut before = 0.0;
        for frame in 0..1800 {
            // The device begins late, is a little slow, and reports whole buffers.
            let time = (f64::from(frame) * DT - 0.05).max(0.0) * 0.999;
            clock.tick(DT, (time / 0.0107).floor() * 0.0107);
            assert!((0.0..DT * 1.5).contains(&(clock.at - before)), "{frame}");
            before = clock.at;
            assert!(frame < 540 || (clock.at - time).abs() < 0.015, "{frame}: {} {time}", clock.at);
        }
    }

    #[test]
    fn goes_on_without_sound() {
        let mut clock = Clock::default();
        (0..180).for_each(|_| clock.tick(DT, 0.0));
        assert!((clock.at - 1.0).abs() < 0.001);
        // The sound stopped, for example because headphones were unplugged.
        (0..180).for_each(|_| clock.tick(DT, 1.0));
        assert!((clock.at - 2.0).abs() < 0.1, "{}", clock.at);
    }
}
