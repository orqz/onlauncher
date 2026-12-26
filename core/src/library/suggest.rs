//! What to play: short lists by what the user did so far, and a pick when nothing comes to mind.
use super::arrange::{Shown, never_played};
use crate::history::History;
use crate::model::*;
use std::cmp::Reverse;

const DAY: u64 = 24 * 60 * 60;
const RECENT: u64 = 30 * DAY;
/// Days after which a game counts as one from earlier.
const LONG_AGO: u64 = 180;

/// Why a game is in a list.
#[derive(Clone, Debug, PartialEq)]
pub enum Reason {
    NeverStarted,
    /// Days since it came.
    New(u64),
    /// Hours to the end of the story.
    Left(f32),
    /// Days since it was last played.
    Paused(u64),
    /// Hours the whole story takes.
    Short(f32),
    /// Minutes it is usually played for.
    Usual(u64),
    /// Bytes.
    Size(u64),
}

fn ago(days: u64) -> String {
    match days {
        0 => "today".to_owned(),
        1 => "yesterday".to_owned(),
        2..14 => format!("{days} days ago"),
        14..60 => format!("{} weeks ago", days / 7),
        60..340 => format!("{} months ago", days / 30),
        340..700 => "a year ago".to_owned(),
        _ => format!("{} years ago", (days + 30) / 365),
    }
}

impl Reason {
    /// For a tag or a line below a cover.
    pub fn text(&self) -> String {
        match self {
            Reason::NeverStarted => "Never played".into(),
            Reason::New(days) => format!("Added {}", ago(*days)),
            Reason::Left(hours) if *hours < 1.0 => "Less than an hour left".into(),
            Reason::Left(hours) => format!("About {hours:.0} h left"),
            Reason::Paused(days) => format!("Last played {}", ago(*days)),
            Reason::Short(hours) if *hours < 1.0 => format!("Done in {:.0} min", hours * 60.0),
            Reason::Short(hours) => format!("Done in {hours:.0} h"),
            Reason::Usual(minutes) => format!("You usually play {minutes} min"),
            Reason::Size(bytes) => size(*bytes),
        }
    }

    /// For the result of a pick.
    pub fn sentence(&self) -> String {
        match self {
            Reason::NeverStarted => "You never started it.".into(),
            Reason::Left(hours) if *hours < 1.0 => "You were nearly done: less than an hour left.".into(),
            Reason::Left(hours) => format!("You were nearly done: about {hours:.0} h left."),
            Reason::Paused(days) => format!("You played it {}.", ago(*days)),
            Reason::Short(hours) if *hours < 1.0 => "The story takes less than an hour.".into(),
            Reason::Short(hours) => format!("The story takes about {hours:.0} h."),
            other => format!("{}.", other.text()),
        }
    }
}

/// Bytes the way stores write them, such as "54 GB".
pub fn size(bytes: u64) -> String {
    let gigabytes = bytes as f64 / 1e9;
    match gigabytes {
        ..0.001 => "Under 1 MB".into(),
        ..1.0 => format!("{:.0} MB", gigabytes * 1000.0),
        ..10.0 => format!("{gigabytes:.1} GB"),
        ..1000.0 => format!("{gigabytes:.0} GB"),
        _ => format!("{:.1} TB", gigabytes / 1000.0),
    }
}

/// Places in `Shown::games`, best first.
pub type Picks = Vec<(usize, Reason)>;

impl Shown<'_> {
    /// Installed and not hidden.
    fn ready(&self) -> impl Iterator<Item = (usize, &Game)> {
        let hidden = &self.config.library.hidden;
        self.games[..self.installed].iter().enumerate().filter(|(_, game)| !hidden.contains(&game.id))
    }

    fn shelf(&self, game: &Game) -> Shelf {
        self.config.shelves.get(&game.id).copied().unwrap_or_default()
    }

    fn hours(&self, game: &Game) -> Option<f32> {
        self.facts.get(&game.id)?.hours.filter(|hours| *hours > 0.0)
    }

    pub fn recently_added(&self, now: u64) -> Picks {
        let added = |game: &Game| self.config.library.added.get(&game.id).copied();
        let since = |game| Some(now.saturating_sub(added(game)?)).filter(|since| *since < RECENT);
        let mut found: Vec<_> = self.ready().filter_map(|(at, game)| Some((at, since(game)?))).collect();
        found.sort_by_key(|(_, since)| *since);
        found.into_iter().map(|(at, since)| (at, Reason::New(since / DAY))).collect()
    }

    /// Those that wait on the backlog first, then the ones that have been there for longest.
    pub fn never_played(&self) -> Picks {
        let mut found: Vec<_> = self.ready().filter(|(_, game)| never_played(game)).collect();
        found.sort_by_key(|(_, game)| {
            (self.shelf(game) != Shelf::Backlog, self.config.library.added.get(&game.id).copied().unwrap_or(0))
        });
        found.into_iter().map(|(at, _)| (at, Reason::NeverStarted)).collect()
    }

    /// Never played, and in the way on the drive.
    pub fn biggest_unplayed(&self) -> Picks {
        let size = |game: &Game| self.facts.get(&game.id)?.size;
        let unplayed = self.ready().filter(|(_, game)| never_played(game));
        let mut found: Vec<_> = unplayed.filter_map(|(at, game)| Some((at, size(game)?))).collect();
        found.sort_by_key(|(_, size)| Reverse(*size));
        found.into_iter().map(|(at, size)| (at, Reason::Size(size))).collect()
    }

    /// The closest to the end first.
    pub fn almost_finished(&self) -> Picks {
        let mut found: Vec<_> = self.ready().filter_map(|(at, game)| Some((at, self.left(game)?))).collect();
        found.sort_by(|(_, a), (_, b)| a.total_cmp(b));
        found.into_iter().map(|(at, left)| (at, Reason::Left(left))).collect()
    }

    /// Played a good deal, then left alone for a while. Most played first.
    pub fn jump_back_in(&self, now: u64) -> Picks {
        const ENOUGH: u32 = 60;
        let since = |game: &Game| Some(now.saturating_sub(game.last_played?) / DAY);
        let begun = |game: &Game| game.playtime.unwrap_or(0) >= ENOUGH && self.shelf(game) != Shelf::Finished;
        let mut found: Vec<_> = self
            .ready()
            .filter(|(_, game)| begun(game))
            .filter_map(|(at, game)| Some((at, since(game)?, game.playtime)))
            .filter(|(_, since, _)| (14..=540).contains(since))
            .collect();
        found.sort_by_key(|(.., played)| Reverse(*played));
        found.into_iter().map(|(at, since, _)| (at, Reason::Paused(since))).collect()
    }

    // ---- What should I play? ----

    /// The games that fit the answers, and how likely [`pick`] is to take each.
    pub fn answers(&self, ask: &Ask, history: &History, now: u64) -> Vec<(usize, u32)> {
        let ready = self.ready();
        let company = ready.filter(|(_, game)| self.suits(game, ask.company) && self.has_mood(game, ask.mood, now));
        company.filter_map(|(at, game)| Some((at, self.chance(game, ask.time, history)?))).collect()
    }

    fn suits(&self, game: &Game, company: Company) -> bool {
        let facts = self.facts.get(&game.id);
        match company {
            // Out only if it is known to need others.
            Company::Alone => !facts.is_some_and(|facts| facts.together && !facts.solo),
            Company::Friends => facts.is_some_and(|facts| facts.together),
            Company::Couch => facts.is_some_and(|facts| facts.couch),
        }
    }

    fn has_mood(&self, game: &Game, mood: Mood, now: u64) -> bool {
        let finished = self.shelf(game) == Shelf::Finished;
        let new = never_played(game);
        match mood {
            Mood::New => new && !finished,
            Mood::GoOn => !new && !finished,
            Mood::Old => {
                let long_ago = game.last_played.is_some_and(|time| now.saturating_sub(time) / DAY >= LONG_AGO);
                let much = game.playtime.unwrap_or(0) >= 5 * 60;
                finished || !new && long_ago && (much || self.config.favourites.contains(&game.id))
            }
            Mood::Anything => !finished,
        }
    }

    /// None if there is not enough time for it.
    fn chance(&self, game: &Game, time: SpareTime, history: &History) -> Option<u32> {
        let minutes = time.minutes();
        let (hours, whole) = (minutes as f32 / 60.0, self.hours(game));
        let usual = usual_minutes(history, &game.id);
        if usual.is_some_and(|usual| usual * 10 > minutes * 13) {
            return None;
        }
        // Hardly past the opening of something this long.
        if time == SpareTime::HalfHour && usual.is_none() && whole.is_some_and(|whole| whole > 25.0) {
            return None;
        }
        let left = whole.map(|whole| whole - game.playtime.unwrap_or(0) as f32 / 60.0);
        let fitting = left.is_some_and(|left| left > 0.0 && left <= hours * 1.1 && left >= hours / 4.0);
        let shelf = match self.shelf(game) {
            Shelf::Backlog => 3,
            Shelf::Playing => 2,
            Shelf::None | Shelf::Finished => 1,
        };
        let liked = self.config.favourites.contains(&game.id)
            || self.config.rating(&game.id).is_some_and(|rating| rating.halves() >= 8);
        Some(shelf * if fitting { 3 } else { 1 } * if liked { 2 } else { 1 })
    }

    /// Up to two honest reasons for this game, the best one first.
    pub fn reasons(&self, game: &Game, history: &History, now: u64) -> Vec<Reason> {
        let paused = |time: u64| now.saturating_sub(time) / DAY;
        let mut reasons = vec![];
        reasons.extend(never_played(game).then_some(Reason::NeverStarted));
        reasons.extend(self.left(game).map(Reason::Left));
        reasons.extend(game.last_played.map(paused).filter(|days| *days >= 14).map(Reason::Paused));
        reasons.extend(usual_minutes(history, &game.id).map(Reason::Usual));
        reasons.extend(self.hours(game).filter(|_| self.left(game).is_none()).map(Reason::Short));
        reasons.truncate(2);
        reasons
    }
}

/// How long the user plays this game at a time. None after fewer than three times.
fn usual_minutes(history: &History, id: &str) -> Option<u64> {
    let mut sessions: Vec<u64> = history.sessions(id).iter().take(20).map(|session| session.seconds() / 60).collect();
    sessions.retain(|minutes| *minutes >= 5);
    sessions.sort_unstable();
    (sessions.len() >= 3).then(|| sessions[sessions.len() / 2])
}

/// Numbers that look random, always the same ones for the same start.
struct Dice(u64);

impl Dice {
    /// SplitMix64.
    fn below(&mut self, limit: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut n = self.0;
        n = (n ^ (n >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        n = (n ^ (n >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (n ^ (n >> 31)) % limit.max(1)
    }
}

/// Picks one by its chance, and not one of `before` as long as there is anything else. `seed` can be any number
/// that differs every time, such as the clock.
pub fn pick(chances: &[(usize, u32)], before: &[usize], seed: u64) -> Option<usize> {
    let fresh: Vec<_> = chances.iter().copied().filter(|(at, _)| !before.contains(at)).collect();
    let chances = if fresh.is_empty() { chances } else { &fresh };
    let total: u64 = chances.iter().map(|(_, chance)| u64::from(*chance)).sum();
    let mut left = Dice(seed).below(total);
    for (at, chance) in chances {
        match left.checked_sub(u64::from(*chance)) {
            Some(rest) => left = rest,
            None => return Some(*at),
        }
    }
    None
}

/// What the wheel shows before it stops at `winner`, which comes last. No game comes twice in a row.
pub fn wheel(chances: &[(usize, u32)], winner: usize, stops: usize, seed: u64) -> Vec<usize> {
    let mut dice = Dice(!seed);
    let (mut wheel, mut after) = (vec![winner], winner);
    while wheel.len() < stops {
        // Backwards from the end. With enough games, the winner is not given away before that.
        let others: Vec<usize> = chances.iter().map(|(at, _)| *at).filter(|at| *at != after).collect();
        let hidden: Vec<usize> = others.iter().copied().filter(|at| *at != winner).collect();
        let from = if chances.len() > 2 && !hidden.is_empty() { &hidden } else { &others };
        let Some(&next) = from.get(dice.below(from.len() as u64) as usize) else {
            break;
        };
        wheel.push(next);
        after = next;
    }
    wheel.reverse();
    wheel
}

#[cfg(test)]
mod tests {
    use super::super::facts::{AllFacts, Facts};
    use super::*;
    use crate::history::{Part, PlaySession, tests::game};

    const NOW: u64 = 1_800_000_000;

    fn library() -> (Vec<Game>, Config, AllFacts) {
        // Hours played, days since then, hours the story takes, size.
        let about = [
            ("new", 0, None, Some(10.0), 50),
            ("nearly", 8, Some(1), Some(10.0), 9),
            ("paused", 5, Some(40), Some(30.0), 9),
            ("tiny", 0, None, Some(0.8), 70),
            ("beyond", 90, Some(200), Some(10.0), 1),
            ("elsewhere", 0, None, None, 99),
        ];
        let games = about.map(|(id, hours, ago, ..)| Game {
            playtime: Some(hours * 60),
            last_played: ago.map(|days| NOW - days * DAY),
            ..game(id)
        });
        let facts =
            about.map(|(id, _, _, hours, size)| (id.into(), Facts { hours, size: Some(size), ..Facts::default() }));
        let mut config = Config::default();
        config.library.added = [("new".into(), NOW - 3 * DAY), ("tiny".into(), NOW - 90 * DAY)].into();
        (games.into(), config, facts.into())
    }

    fn names(games: &[Game], picks: &Picks) -> Vec<String> {
        picks.iter().map(|(at, _)| games[*at].id.clone()).collect()
    }

    #[test]
    fn makes_short_lists() {
        let (games, mut config, facts) = library();
        config.shelves.insert("tiny".into(), Shelf::Backlog);
        let shown = Shown { games: &games, installed: 5, config: &config, facts: &facts };
        let recent = shown.recently_added(NOW);
        assert_eq!((names(&games, &recent), recent[0].1.text()), (vec!["new".into()], "Added 3 days ago".into()));
        assert_eq!(names(&games, &shown.never_played()), ["tiny", "new"]);
        assert_eq!(names(&games, &shown.biggest_unplayed()), ["tiny", "new"]);
        let nearly = shown.almost_finished();
        assert_eq!((names(&games, &nearly), nearly[0].1.text()), (vec!["nearly".into()], "About 2 h left".into()));
        assert_eq!(shown.matching(&Rule { almost_finished: true, ..Rule::default() }), [1]);
        assert_eq!(names(&games, &shown.jump_back_in(NOW)), ["beyond", "paused"]);
        config.library.hide(["beyond"], true);
        let shown = Shown { games: &games, installed: 5, config: &config, facts: &facts };
        assert_eq!(names(&games, &shown.jump_back_in(NOW)), ["paused"]);
    }

    fn sessions() -> History {
        let session = |id: &str, start: u64, minutes: u64| PlaySession {
            id: id.into(),
            title: String::new(),
            parts: vec![Part { start, seconds: minutes * 60 }],
        };
        let short = [40, 50, 300].into_iter().zip(1..).map(|(minutes, day)| session("beyond", day * DAY, minutes));
        let long = [100, 200, 90].into_iter().zip(1..).map(|(minutes, day)| session("paused", day * DAY, minutes));
        History::of(short.chain(long))
    }

    #[test]
    fn answers_what_to_play() {
        let (games, mut config, mut facts) = library();
        config.shelves.insert("elsewhere".into(), Shelf::Finished);
        facts.get_mut("new").unwrap().together = true;
        facts.get_mut("tiny").unwrap().couch = true;
        let shown = Shown { games: &games, installed: 6, config: &config, facts: &facts };
        let history = sessions();
        let answers = |time, company, mood| -> Vec<&str> {
            let found = shown.answers(&Ask { time, company, mood }, &history, NOW);
            found.iter().map(|(at, _)| games[*at].id.as_str()).collect()
        };
        use {Company::*, Mood::*, SpareTime::*};
        assert_eq!(answers(Evening, Alone, Anything), ["nearly", "paused", "tiny", "beyond"]);
        assert_eq!(answers(Hour, Alone, Anything), ["nearly", "tiny", "beyond"]);
        assert_eq!(answers(HalfHour, Alone, GoOn), ["nearly"]);
        assert_eq!(answers(Weekend, Friends, Anything), ["new"]);
        assert_eq!(answers(Weekend, Couch, New), ["tiny"]);
        assert_eq!(answers(Weekend, Alone, Old), ["beyond", "elsewhere"]);
        assert!(answers(Hour, Couch, GoOn).is_empty());
        let reasons =
            |at: usize| shown.reasons(&games[at], &history, NOW).iter().map(Reason::sentence).collect::<Vec<_>>();
        assert_eq!(reasons(1), ["You were nearly done: about 2 h left."]);
        assert_eq!(reasons(3), ["You never started it.", "The story takes less than an hour."]);
        assert_eq!(reasons(4), ["You played it 6 months ago.", "You usually play 50 min."]);
    }

    #[test]
    fn picks_by_chance() {
        let chances = [(0, 12), (1, 2), (4, 1)];
        let mut counts = [0; 6];
        (0..3000).for_each(|seed| counts[pick(&chances, &[], seed).unwrap()] += 1);
        assert!((2250..2550).contains(&counts[0]) && counts[4] > 120, "{counts:?}");
        assert!((0..50).all(|seed| pick(&chances, &[0, 4], seed) == Some(1)));
        assert!(pick(&chances, &[0, 1, 4], 3).is_some());
        assert_eq!((pick(&[], &[], 5), pick(&[(3, 0)], &[], 5)), (None, None));
    }

    #[test]
    fn the_wheel_stops_at_the_winner() {
        let chances: Vec<_> = (0..9).map(|at| (at, 1)).collect();
        for seed in 0..200 {
            let wheel = wheel(&chances, 4, 30, seed);
            assert_eq!((wheel.len(), wheel[29]), (30, 4));
            assert!(wheel.windows(2).all(|two| two[0] != two[1]) && !wheel[..29].contains(&4));
        }
        assert_eq!(wheel(&chances[..1], 0, 30, 1), [0]);
        assert_eq!(wheel(&chances[..2], 1, 4, 1), [0, 1, 0, 1]);
    }

    #[test]
    fn writes_sizes_like_a_store() {
        let texts = [900, 25_000_000, 1_540_000_000, 54_300_000_000, 1_200_000_000_000].map(size);
        assert_eq!(texts, ["Under 1 MB", "25 MB", "1.5 GB", "54 GB", "1.2 TB"]);
    }
}
