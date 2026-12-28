//! The page "Look after your library" in the settings: missing or broken entries, backups, and lists for other
//! programs. The choices are lists of `crate::choices`.
use crate::{
    choices::{Entry, Job, MOST, apart, entry},
    clock,
    parts::Icon,
    sound::Cue,
    state::App,
    words,
    worker::{Msg, Worker},
};
use onlauncher_core::{
    history::Date,
    library::{
        backup::{self, Backup},
        care::Broken,
        forget,
        own_art::{self, Slot},
        places, table,
    },
    meta::pictures::{self, Alike},
};
use std::{
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

/// The name of a file without its ending.
fn name(path: &Path) -> String {
    path.file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

impl App {
    /// Lists all actions.
    pub fn offer_upkeep(&mut self) {
        let entries = vec![
            entry("Games without a cover", Icon::View, Job::Coverless),
            entry("Entries that lead nowhere", Icon::Alert, Job::FindBroken),
            entry("Games waiting for an update", Icon::Download, Job::Updates),
            apart(entry("Back up your library", Icon::Folder, Job::BackUp)),
            entry("Go back to a backup", Icon::Again, Job::Backups),
            apart(entry("Save a list of your games", Icon::Download, Job::WriteList)),
            entry("Take ratings from a file", Icon::Star, Job::Tables),
        ];
        self.open_choices("Your library".into(), entries, vec![]);
    }

    /// Lists the games without a cover.
    pub fn offer_coverless(&mut self) {
        let bare = self.games.iter().filter(|game| self.found_cover(game).is_none());
        let entries: Vec<Entry> = bare
            .take(MOST)
            .map(|game| entry(words::name(&game.title), Icon::View, Job::Pictures(game.id.clone(), Slot::Cover)))
            .collect();
        match entries.len() {
            0 => self.say("Every game has a cover"),
            count => self.open_choices(
                if count == 1 { "1 game without a cover".into() } else { format!("{count} games without a cover") },
                entries,
                vec![],
            ),
        }
    }

    /// The pictures that can be used for a game.
    pub fn offer_pictures(&mut self, id: &str, slot: Slot) {
        let Some(game) = self.games.iter().find(|game| game.id == id) else { return };
        let found = places::pictures(self.stock.entries.to_start(game, &self.config));
        if found.is_empty() {
            return self.say("Put a picture into your downloads folder first");
        }
        let title = format!("{} for {}", slot.label(), words::name(&game.title));
        let entries = found
            .into_iter()
            .map(|path| entry(words::name(&name(&path)), Icon::View, Job::Picture(slot, path)))
            .collect();
        self.open_choices(title, entries, vec![id.to_owned()]);
    }

    /// Searches Steam for games with a similar title.
    pub fn look_for_pictures(&mut self, id: String, worker: &Worker) {
        let Some(game) = self.games.iter().find(|game| game.id == id).cloned() else { return };
        self.say("Looking on Steam");
        worker.run(move || Msg::Alike(id, pictures::alike(&game)));
    }

    pub fn offer_alike(&mut self, id: &str, found: Result<Vec<Alike>, String>) {
        // A user who has moved on is not interrupted.
        if self.choices.is_some() || self.covered() || self.game().is_none_or(|game| game.id != id) {
            return;
        }
        let found = match found {
            Ok(found) if found.is_empty() => return self.say("Nothing on Steam has a name like this"),
            Ok(found) => found,
            Err(error) => return self.fail(error),
        };
        let mut entries: Vec<Entry> = found
            .into_iter()
            .map(|one| Entry { picture: one.cover, ..entry(words::name(&one.title), Icon::View, Job::Same(one.appid)) })
            .collect();
        entries.push(apart(entry("None of these", Icon::Close, Job::Same(0))));
        self.open_choices("Which game is it?".into(), entries, vec![id.to_owned()]);
        self.touch();
    }

    /// Uses the pictures of this game on Steam from now on, or generated ones for 0.
    pub fn is_same(&mut self, id: &str, appid: u32, worker: &Worker) {
        let Some(mut game) = self.games.iter().find(|game| game.id == id).cloned() else { return };
        self.config.library.on_steam.insert(id.to_owned(), appid);
        self.save();
        let (id, config) = (id.to_owned(), self.config.clone());
        worker.run(move || Msg::Same(id, pictures::find(&mut game, &config)));
    }

    pub fn receive_same(&mut self, id: &str, done: Result<(), String>) {
        if let Err(error) = done {
            return self.fail(error);
        }
        let appid = self.config.library.on_steam.get(id).copied().filter(|appid| *appid > 0);
        for game in self.stock.installed.iter_mut().chain(&mut self.games).filter(|game| game.id == id) {
            game.steam_appid = appid;
        }
        self.sharp.remove(id);
        self.details.remove(id);
        self.scan_again();
    }

    pub fn use_picture(&mut self, id: &str, slot: Slot, picture: Option<&Path>) {
        // It reads the saved settings to know which pictures are still needed.
        self.saver.finish();
        match own_art::set(id, slot, picture, &mut self.config) {
            Ok(()) => {
                self.save();
                self.refill();
            }
            Err(error) => self.fail(error),
        }
    }

    pub fn offer_broken(&mut self, broken: Vec<Broken>) {
        if broken.is_empty() {
            return self.say("Everything is where it should be");
        }
        let entries = broken.into_iter().take(MOST).map(|broken| {
            let icon = if broken.forget.is_some() { Icon::Close } else { Icon::Alert };
            entry(words::name(&broken.name), icon, Job::Broken(broken))
        });
        let entries = entries.collect();
        self.open_choices("These can't be found".into(), entries, vec![]);
    }

    pub fn offer_broken_one(&mut self, broken: Broken) {
        let mut entries = vec![];
        if let Some(path) = broken.forget {
            entries.push(entry("Take it off the list", Icon::Close, Job::Forget(path)));
        } else if let Some(id) = &broken.game {
            entries.push(entry("Hide", Icon::Close, Job::Hide(true)));
            return self.open_choices(broken.problem, entries, vec![id.clone()]);
        }
        self.open_choices(broken.problem, entries, vec![]);
    }

    /// Removes only the entry, never a file.
    pub fn forget_entry(&mut self, path: &Path) {
        if forget(path, &mut self.config) {
            self.save();
            self.scan_again();
            self.say("Taken off the list");
        }
    }

    pub fn back_up(&mut self) {
        match backup::back_up(&self.config, None) {
            Ok(_) => {
                self.cue = Some(Cue::Shelf);
                self.say("Your library is backed up");
            }
            Err(error) => self.fail(error),
        }
    }

    pub fn offer_backups(&mut self) {
        let clock = self.config.comfort.clock;
        let when = |path: &Path| {
            let time = path.metadata().ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
            let Date { year, month, day } = Date::of(time);
            Some(format!("{year}-{month:02}-{day:02}, {}", clock::at(clock, time)))
        };
        let entries: Vec<Entry> = backup::backups()
            .into_iter()
            .map(|path| entry(when(&path).unwrap_or_else(|| name(&path)), Icon::Again, Job::Restore(path, false)))
            .collect();
        if entries.is_empty() {
            return self.say("There is no backup yet");
        }
        self.open_choices("Go back to".into(), entries, vec![]);
    }

    /// Asks first, as everything since then is replaced.
    pub fn restore(&mut self, path: PathBuf, sure: bool) {
        let backup = match Backup::read(&path) {
            Ok(backup) => backup,
            Err(error) => return self.fail(error),
        };
        if !sure {
            let entries = vec![
                entry("Go back to this backup", Icon::Again, Job::Restore(path, true)),
                apart(entry("Cancel", Icon::Close, Job::Nothing)),
            ];
            return self.open_choices("What you have now is backed up first".into(), entries, vec![]);
        }
        // The current state is backed up first, so that even this can be undone.
        match backup::back_up(&self.config, Some(&path)) {
            Ok(_) => {
                backup.restore(&mut self.config);
                self.save();
                self.refill();
                self.say("Your library is as it was then");
            }
            Err(error) => self.fail(error),
        }
    }

    pub fn write_list(&mut self) {
        match table::export(&places::documents(), &self.games, &self.config) {
            Ok(path) => {
                self.cue = Some(Cue::Shelf);
                let file = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                self.say(format!("{file} is in your documents"));
            }
            Err(error) => self.fail(error),
        }
    }

    pub fn offer_tables(&mut self) {
        let entries: Vec<Entry> = places::tables()
            .into_iter()
            .map(|path| entry(words::name(&name(&path)), Icon::Star, Job::Ratings(path, None)))
            .collect();
        if entries.is_empty() {
            return self.say("Put a CSV file into your downloads folder first");
        }
        self.open_choices("Ratings from".into(), entries, vec![]);
    }

    /// The user's own ratings are only replaced after a question.
    pub fn take_ratings(&mut self, path: PathBuf, replace: Option<bool>) {
        let ratings = match table::read_ratings(&path, &self.games, &self.config) {
            Ok(ratings) => ratings,
            Err(error) => return self.fail(error),
        };
        let (new, different) = (ratings.new.len(), ratings.different.len());
        if new + different == 0 {
            return self.say("There is no new rating in it");
        }
        if let (None, 1..) = (replace, different) {
            let words = if different == 1 {
                "You rated 1 game differently".into()
            } else {
                format!("You rated {different} games differently")
            };
            let entries = vec![
                entry("Keep mine", Icon::Star, Job::Ratings(path.clone(), Some(false))),
                entry("Take those from the file", Icon::Again, Job::Ratings(path, Some(true))),
            ];
            return self.open_choices(words, entries, vec![]);
        }
        let count = ratings.apply(replace == Some(true), &mut self.config);
        self.save();
        self.sort_grid();
        self.say(if count == 1 { "1 game is rated".into() } else { format!("{count} games are rated") });
    }

    /// The first letters of the games, while they are sorted by name.
    pub fn offer_letters(&mut self) {
        let letters = self.all().letters(&self.grid.shown);
        let entries =
            letters.into_iter().map(|(letter, place)| entry(letter, Icon::Next, Job::Letter(place))).collect();
        self.open_choices("Go to".into(), entries, vec![]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        grid::Filter,
        state::{Action, tests::game},
    };
    use onlauncher_core::{Config, Rating, Shelf, Sort};

    fn app() -> App {
        let mut app = App { config: Config::default(), ..App::default() };
        app.receive(Msg::Library(["Alpha", "Beta", "Bravo", "Coma"].iter().map(|name| game(name, 0, 0)).collect()));
        app.act(Action::AllGames, &Worker::default());
        app
    }

    fn press(app: &mut App, at: usize) {
        app.act(Action::Choose(at), &Worker::default());
    }

    #[test]
    fn going_back_asks_first_and_can_be_taken_back() {
        let mut app = app();
        let id = app.games[0].id.clone();
        app.config.put_on(&id, Shelf::Playing, 5);
        let path = backup::back_up(&app.config, None).unwrap();
        app.config.put_on(&id, Shelf::Finished, 9);
        app.restore(path, false);
        press(&mut app, 1);
        assert_eq!(app.config.shelves.get(&id), Some(&Shelf::Finished));
        let path = backup::backups().pop().unwrap();
        let before = backup::backups().len();
        app.restore(path, false);
        press(&mut app, 0);
        assert_eq!(app.config.shelves.get(&id), Some(&Shelf::Playing));
        assert_eq!(backup::backups().len(), before + 1);
        // The newest one is the state from a moment ago.
        let undo = backup::backups().remove(0);
        app.restore(undo.clone(), true);
        assert_eq!(app.config.shelves.get(&id), Some(&Shelf::Finished));

        // A damaged one changes nothing, not even the list of backups.
        let text = std::fs::read_to_string(&undo).unwrap().replacen("Finished", "Playing", 1);
        std::fs::write(&undo, text).unwrap();
        let (backups, library) = (backup::backups(), app.config.library.clone());
        for sure in [false, true] {
            app.choices = None;
            app.restore(undo.clone(), sure);
            assert!(app.choices.is_none() && app.cue == Some(Cue::Error));
        }
        assert_eq!((app.config.shelves.get(&id), &app.config.library), (Some(&Shelf::Finished), &library));
        assert_eq!(backup::backups(), backups);
    }

    #[test]
    fn own_ratings_stay_unless_the_user_says_so() {
        let mut app = app();
        let (first, second) = (app.games[0].clone(), app.games[1].clone());
        let rate = |halves| Rating::from_halves(halves);
        app.config.rate(&first.id, rate(4));
        let path = std::env::temp_dir().join(format!("onlauncher-ratings-{}.csv", std::process::id()));
        std::fs::write(&path, format!("title,rating\n{},10\n{},8\n", first.title, second.title)).unwrap();
        app.take_ratings(path.clone(), None);
        press(&mut app, 0);
        let rating = |app: &App, id: &str| app.config.opinions.get(id).and_then(|opinion| opinion.rating);
        assert_eq!((rating(&app, &first.id), rating(&app, &second.id)), (rate(4), rate(8)));
        app.take_ratings(path.clone(), None);
        press(&mut app, 1);
        assert_eq!(rating(&app, &first.id), rate(10));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn letters_lead_to_the_first_game_with_them() {
        let mut app = app();
        app.set_filter(Filter::All);
        app.config.library.sort = Sort::Name;
        app.sort_grid();
        app.offer_letters();
        let letters: Vec<_> =
            app.choices.iter().flat_map(|choices| &choices.entries).map(|entry| entry.words.clone()).collect();
        assert_eq!(letters, ["A", "B", "C"]);
        press(&mut app, 2);
        assert_eq!(app.game().map(|game| game.title.as_str()), Some("Coma"));
    }
}
