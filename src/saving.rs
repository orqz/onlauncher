//! Writes the settings on a thread of its own, as that takes longer than a frame with a large library.
use crate::state::App;
use bevy::prelude::{AppExit, MessageReader, ResMut};
use onlauncher_core::Config;
use std::{
    sync::{Mutex, mpsc},
    thread::{self, JoinHandle},
};

type Write = fn(&Config) -> std::io::Result<()>;

pub struct Saver {
    write: Write,
    thread: Option<(mpsc::Sender<Config>, JoinHandle<()>)>,
    /// What went wrong.
    told: mpsc::Sender<String>,
    news: Mutex<mpsc::Receiver<String>>,
}

impl Default for Saver {
    fn default() -> Self {
        Self::new(Config::save)
    }
}

impl Saver {
    fn new(write: Write) -> Self {
        let (told, news) = mpsc::channel();
        Self { write, thread: None, told, news: Mutex::new(news) }
    }

    /// Never waits for the disk. The settings are written in the order they were given, and only the last of those
    /// that came in meanwhile.
    pub fn save(&mut self, config: &Config) {
        let config = match &self.thread {
            Some((sender, _)) => match sender.send(config.clone()) {
                Ok(()) => return,
                // The thread panicked.
                Err(mpsc::SendError(config)) => config,
            },
            None => config.clone(),
        };
        self.finish();
        let (sender, configs) = mpsc::channel::<Config>();
        let (write, told) = (self.write, self.told.clone());
        let started = thread::Builder::new().name("settings".into()).spawn(move || {
            while let Ok(config) = configs.recv() {
                let config = configs.try_iter().last().unwrap_or(config);
                if let Err(error) = write(&config) {
                    let _ = told.send(error.to_string());
                }
            }
        });
        match started {
            Ok(thread) => {
                let _ = sender.send(config);
                self.thread = Some((sender, thread));
            }
            Err(_) => {
                if let Err(error) = write(&config) {
                    let _ = self.told.send(error.to_string());
                }
            }
        }
    }

    /// Waits until everything is written.
    pub fn finish(&mut self) {
        if let Some((sender, thread)) = self.thread.take() {
            // The thread ends once it has written what is left.
            drop(sender);
            let _ = thread.join();
        }
    }

    /// Why the settings could not be written.
    pub fn problem(&mut self) -> Option<String> {
        self.news.get_mut().ok()?.try_iter().last()
    }
}

/// Everything is written while no other onlauncher can start yet, as that one would read the settings from before.
pub fn finish(mut ends: MessageReader<AppExit>, mut app: ResMut<App>) {
    if ends.read().next().is_some() {
        let app = &mut *app;
        // Closing the window doesn't wait for the last change of a slider.
        if app.settings.take_unsaved() {
            app.saver.save(&app.config);
        }
        app.saver.finish();
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        self.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn named(name: usize) -> Config {
        Config { country: Some(name.to_string()), ..Config::default() }
    }

    #[test]
    fn the_last_settings_are_written_last_and_before_the_end() {
        static WRITTEN: Mutex<Vec<usize>> = Mutex::new(vec![]);
        let mut saver = Saver::new(|config| {
            thread::sleep(Duration::from_millis(20));
            WRITTEN.lock().unwrap().push(config.country.as_ref().unwrap().parse().unwrap());
            Ok(())
        });
        let begun = Instant::now();
        (0..50).for_each(|name| saver.save(&named(name)));
        assert!(begun.elapsed() < Duration::from_millis(500), "nobody waits for the disk");
        saver.finish();
        let written = std::mem::take(&mut *WRITTEN.lock().unwrap());
        assert!(written.is_sorted() && written.last() == Some(&49), "{written:?}");
        // It goes on after that, and closing the app waits as well.
        saver.save(&named(50));
        drop(saver);
        assert_eq!(*WRITTEN.lock().unwrap(), [50]);
    }

    fn last_written(app: &App, name: usize) -> bool {
        // Only a thread that is done lets go of the last settings it was given.
        app.saver.thread.is_none() && LAST.lock().unwrap().contains(&name)
    }

    static LAST: Mutex<Vec<usize>> = Mutex::new(vec![]);

    fn slow() -> App {
        let saver = Saver::new(|config| {
            thread::sleep(Duration::from_millis(50));
            LAST.lock().unwrap().push(config.country.as_ref().unwrap().parse().unwrap());
            Ok(())
        });
        App { config: Config::default(), saver, ..App::default() }
    }

    #[test]
    fn quitting_waits_for_the_last_settings() {
        use bevy::prelude::*;
        let mut state = slow();
        (100..103).for_each(|name| state.saver.save(&named(name)));
        let mut app = bevy::app::App::new();
        app.add_message::<AppExit>().insert_resource(state).add_systems(Last, finish);
        app.update();
        assert!(app.world().resource::<crate::state::App>().saver.thread.is_some(), "only at the end");
        // A change that waits for the next one, as with sliders.
        let mut state = app.world_mut().resource_mut::<crate::state::App>();
        state.config = named(103);
        state.settings.save_soon(0.4);
        app.world_mut().write_message(AppExit::Success);
        app.update();
        assert!(last_written(app.world().resource::<crate::state::App>(), 103));
    }

    #[test]
    fn pictures_are_only_tidied_after_the_last_settings() {
        let mut app = slow();
        app.saver.save(&named(200));
        // There is no such picture, so nothing is changed.
        app.use_picture("cake", onlauncher_core::library::own_art::Slot::Cover, Some("/none/cover.png".as_ref()));
        assert!(last_written(&app, 200));
    }

    #[test]
    fn problems_are_told_and_a_panic_ends_nothing() {
        let mut saver = Saver::new(|config| match config.country.as_deref() {
            Some("1") => panic!("on purpose"),
            _ => Err(std::io::Error::other("The disk is full.")),
        });
        saver.save(&named(1));
        while !saver.thread.as_ref().unwrap().1.is_finished() {
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(saver.problem(), None);
        saver.save(&named(2));
        saver.finish();
        assert_eq!(saver.problem().as_deref(), Some("The disk is full."));
        assert_eq!(saver.problem(), None);
    }

    /// Run alone with `--ignored --nocapture`, as it writes the settings that other tests read.
    #[test]
    #[ignore]
    fn how_long_saving_takes() {
        use onlauncher_core::{Rating, Shelf};
        let mut config = Config::default();
        for number in 0..2000 {
            let id = format!("steam:{}", 100_000 + number * 37);
            config.put_on(&id, if number % 3 == 0 { Shelf::Finished } else { Shelf::Playing }, 1_700_000_000);
            config.rate(&id, Rating::from_halves(1 + (number % 10) as u8));
            if number % 5 == 0 {
                config.favourites.insert(id);
            }
        }
        let time = |job: &mut dyn FnMut()| {
            let mut times: Vec<_> = (0..40)
                .map(|_| {
                    let begun = Instant::now();
                    job();
                    begun.elapsed()
                })
                .collect();
            times.sort();
            (times[20], times[38])
        };
        let mut turn = 0;
        let whole = time(&mut || {
            turn += 1;
            config.country = Some(turn.to_string());
            config.save().unwrap();
        });
        let mut saver = Saver::default();
        let handed = time(&mut || {
            saver.save(&config);
        });
        println!(
            "saving: median {:?}, slow {:?}; handing over: median {:?}, slow {:?}",
            whole.0, whole.1, handed.0, handed.1
        );
        assert!(handed.0 < whole.0);
    }
}
