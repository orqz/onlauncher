//! Which games wait for an update, by the files of Steam. Nothing is ever updated from here.
use super::App;
use crate::{
    choices::{Job, entry},
    parts::Icon,
    words,
    worker::{Msg, Worker},
};
use bevy::platform::collections::HashMap;
use onlauncher_core::{
    Game, Source,
    library::{self, Update, suggest::size},
};
use std::time::{Duration, Instant};

const PAUSE: Duration = Duration::from_secs(120);
/// A longer list is no help.
const MOST: usize = 60;

#[derive(Default)]
pub struct Updates {
    /// By the id of the entry in the list.
    pub waiting: HashMap<String, Update>,
    asked: Option<Instant>,
}

impl App {
    pub fn update_of(&self, game: &Game) -> Option<Update> {
        self.updates.waiting.get(&game.id).copied()
    }

    /// Looks again after a while, and when the library was read again.
    pub(super) fn look_for_updates(&mut self, worker: &Worker) {
        let soon = self.updates.asked.is_some_and(|asked| asked.elapsed() < PAUSE);
        if soon || self.loading || self.playing.is_some() || cfg!(test) || onlauncher_core::desk::is_scripted() {
            return;
        }
        self.updates.asked = Some(Instant::now());
        let started = |game: &Game| self.stock.entries.to_start(game, &self.config).clone();
        let games = self.games[..self.installed].iter().map(|game| (game.id.clone(), started(game)));
        let games: Vec<_> = games
            .filter(|(_, game)| game.source == Source::Steam)
            .filter_map(|(id, game)| Some((id, game.steam_appid?)))
            .collect();
        worker.run(move || {
            let appids: Vec<_> = games.iter().map(|(_, appid)| *appid).collect();
            let found: HashMap<_, _> = library::updates(&appids).into_iter().collect();
            Msg::Updates(games.into_iter().filter_map(|(id, appid)| Some((id, *found.get(&appid)?))).collect())
        });
    }

    pub(super) fn updates_are_old(&mut self) {
        self.updates.asked = None;
    }

    /// The games with an update, to go to their page.
    pub fn offer_updates(&mut self) {
        let waiting = self.games.iter().filter_map(|game| Some((game, self.update_of(game)?)));
        let entries: Vec<_> = waiting
            .take(MOST)
            .map(|(game, update)| {
                let name = words::name(&game.title);
                let words = update.bytes.map_or(name.clone(), |bytes| format!("{name}, {}", size(bytes)));
                entry(words, Icon::Download, Job::Page(game.id.clone()))
            })
            .collect();
        match entries.len() {
            0 => self.say("No Steam game waits for an update"),
            _ => self.open_choices("Waiting for an update".into(), entries, vec![]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Action, tests::game};
    use onlauncher_core::Config;

    #[test]
    fn a_waiting_update_leads_to_the_game() {
        let mut app = App { config: Config::default(), ..Default::default() };
        app.receive(Msg::Library(vec![game("a", 0, 9), game("b", 0, 5)]));
        app.offer_updates();
        assert!(app.choices.is_none() && app.toast.is_some());
        let update = Update { bytes: Some(1_200_000_000), begun: false };
        app.receive(Msg::Updates([("b".to_owned(), update)].into_iter().collect()));
        app.offer_updates();
        let entries: Vec<_> =
            app.choices.iter().flat_map(|choices| &choices.entries).map(|entry| words::say(&entry.words)).collect();
        assert_eq!(entries, ["b, 1.2 GB"]);
        app.act(Action::Accept, &Worker::default());
        assert!(app.page_open && !app.launching);
        assert_eq!(app.game().map(|game| game.id.as_str()), Some("b"));
    }
}
