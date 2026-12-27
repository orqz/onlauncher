//! The fourth part of a game's page: news, how well it runs here, and its add-ons. No drawing here.
use super::{Action, App, Strip, Tab, page::step};
use crate::{
    sound::Cue,
    worker::{Msg, Worker},
};
use bevy::platform::collections::HashMap;
use onlauncher_core::{
    Deck, Game, Source,
    history::Date,
    meta::{self, About, Extra, Line, Link, News, Runs, Similar},
};
use std::path::PathBuf;

/// Links in one line.
pub const LINKS: usize = 2;
/// How far one press moves a page to read, and how far the shoulder buttons do.
const PRESS: f32 = 130.0;
const LEAF: f32 = 760.0;

/// Everything that can have the focus here, in the order of `App::pieces`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Piece {
    /// Nothing is known yet.
    Waiting,
    /// The news could not be fetched.
    Again,
    News(usize),
    /// How well it runs. Opens a page with everything about that.
    Facts,
    Link(usize),
    Extra(usize),
    /// A game in the library like this one.
    Own(usize),
}

/// One answer after the other.
pub enum Found {
    News(Result<Vec<News>, String>),
    About(Result<About, String>),
    Players(Option<u32>),
    /// Each with whether it is too thin for a card.
    Pictures(Vec<Option<(PathBuf, bool)>>),
    Extras(Vec<Extra>),
    Similar(Vec<Similar>),
}

#[derive(Default)]
struct Facts {
    news: Option<Result<Vec<News>, String>>,
    /// One for each post. Empty until all of them were looked for.
    pictures: Vec<Option<(PathBuf, bool)>>,
    about: Option<Result<About, String>>,
    players: Option<u32>,
    extras: Vec<Extra>,
    similar: Vec<Similar>,
}

/// A page to read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reading {
    Post(usize),
    About,
}

#[derive(Default)]
pub struct More {
    known: HashMap<String, Facts>,
    pub reading: Option<Reading>,
    /// How far the page to read has to move. The drawing takes it from here.
    pub push: f32,
    /// The post to go back to from below.
    post: usize,
}

/// What the words about a page to read are made of.
pub struct Text<'a> {
    pub above: String,
    pub title: String,
    pub picture: Option<PathBuf>,
    pub lines: std::borrow::Cow<'a, [Line]>,
    /// Somebody else wrote it, so it is not translated.
    pub post: bool,
}

impl More {
    pub fn reset(&mut self) {
        (self.reading, self.push, self.post) = (None, 0.0, 0);
        // Being offline earlier should not leave it empty for good.
        self.known.retain(|_, facts| !matches!(facts.news, Some(Err(_))) && !matches!(facts.about, Some(Err(_))));
    }

    /// Nobody knows which answer is missing, so nothing is waited for any more.
    pub fn give_up(&mut self) {
        for facts in self.known.values_mut() {
            facts.news.get_or_insert_with(|| Err(String::new()));
            facts.about.get_or_insert_with(|| Err(String::new()));
        }
    }
}

impl App {
    fn facts(&self) -> Option<&Facts> {
        self.page.more.known.get(&self.game()?.id)
    }

    pub fn news(&self) -> &[News] {
        match self.facts().map(|facts| &facts.news) {
            Some(Some(Ok(news))) => news,
            _ => &[],
        }
    }

    pub fn about(&self) -> Option<&About> {
        self.facts()?.about.as_ref()?.as_ref().ok()
    }

    pub fn players(&self) -> Option<u32> {
        self.facts()?.players
    }

    pub fn extras(&self) -> &[Extra] {
        self.facts().map_or(&[], |facts| &facts.extras)
    }

    pub fn alike_count(&self) -> usize {
        self.facts().map_or(0, |facts| facts.similar.len())
    }

    /// A game in the library like this one, and whether it is of the same series.
    pub fn alike(&self, at: usize) -> Option<(&Game, bool)> {
        let similar = self.facts()?.similar.get(at)?;
        let game = self.games.iter().find(|game| game.id == similar.id)?;
        Some((game, similar.series.is_some()))
    }

    /// What stands behind a post: its own picture, or one of the game. None while that is not clear yet.
    pub fn news_picture(&self, at: usize) -> Option<PathBuf> {
        let own = self.facts()?.pictures.get(at)?.as_ref();
        let of_game = || {
            let game = self.game()?;
            let shots = self.detail(game).map_or(&[][..], |details| &details.screenshots);
            shots.get(at % shots.len().max(1)).cloned().or_else(|| self.hero(game))
        };
        // A thin strip would leave the card empty. The page to read still shows it.
        let fits = own.filter(|(_, thin)| !thin).map(|(path, _)| path.clone());
        fits.or_else(of_game).or_else(|| own.map(|(path, _)| path.clone()))
    }

    pub fn links(&self) -> Vec<Link> {
        let known = self.about().is_some() || !self.news().is_empty();
        self.game().filter(|_| known).map(meta::links).unwrap_or_default()
    }

    /// What is on this part. Empty when there is nothing to tell, and then the part does not exist.
    pub fn pieces(&self) -> Vec<Piece> {
        // A console game with the name of a PC game is not that game.
        let Some(game) = self.game().filter(|game| game.source != Source::Emulated) else { return vec![] };
        let facts = self.facts();
        let news = facts.and_then(|facts| facts.news.as_ref());
        let mut pieces: Vec<_> = match news {
            None => vec![Piece::Waiting],
            Some(Err(_)) if game.steam_appid.is_some() => vec![Piece::Again],
            Some(Err(_)) => vec![],
            Some(Ok(news)) => (0..news.len()).map(Piece::News).collect(),
        };
        if !self.verdict().1.is_empty() {
            pieces.push(Piece::Facts);
        }
        pieces.extend((0..self.links().len()).map(Piece::Link));
        pieces.extend((0..self.extras().len()).map(Piece::Extra));
        pieces.extend((0..self.alike_count()).map(Piece::Own));
        pieces
    }

    pub fn piece(&self) -> Option<Piece> {
        let here = self.page_open && self.strip == Strip::More;
        here.then(|| self.pieces().get(self.focus).copied()).flatten()
    }

    /// The heading above how well it runs, and the facts: a word or number, and what it is about.
    pub fn verdict(&self) -> (&'static str, Vec<(String, &'static str)>) {
        let Some(about) = self.about() else { return ("", vec![]) };
        let mut facts = vec![];
        let mut heading = "Good to know";
        if cfg!(target_os = "linux") {
            heading = match about.linux {
                Some(Runs::Native | Runs::Well) => "Runs well here",
                Some(Runs::WithHelp) => "Runs with some help",
                Some(Runs::Badly) => "Does not run well",
                None => heading,
            };
            if about.linux == Some(Runs::Native) {
                facts.push(("Native".into(), "made for Linux"));
            }
            let deck = match about.deck {
                Deck::Verified => Some("Verified"),
                Deck::Playable => Some("Playable"),
                Deck::Unsupported => Some("Unsupported"),
                Deck::Unknown => None,
            };
            facts.extend(deck.map(|word| (word.into(), "for Steam Deck")));
        } else if let Some(controller) = self.game().and_then(|game| self.detail(game)?.controller.as_deref()) {
            facts.push((if controller == "full" { "Full" } else { "Partial" }.into(), "controller support"));
        }
        facts.extend(self.players().map(|players| (grouped(players), "playing now")));
        (heading, facts)
    }

    /// A page to read lies over everything.
    pub fn is_reading(&self) -> bool {
        self.page_open && self.page.more.reading.is_some()
    }

    pub fn reading(&self) -> Option<Text<'_>> {
        match self.page.more.reading.filter(|_| self.page_open)? {
            Reading::Post(at) => {
                let post = self.news().get(at)?;
                let own = self.facts().and_then(|facts| facts.pictures.get(at)?.clone());
                let picture = own.map(|(path, _)| path).or_else(|| self.news_picture(at));
                Some(Text {
                    above: date(post.when),
                    title: post.title.clone(),
                    picture,
                    lines: (&post.lines).into(),
                    post: true,
                })
            }
            Reading::About => {
                let (heading, _) = self.verdict();
                let above = self.game()?.title.clone();
                let playing =
                    self.players().map(|players| format!("{} people are playing it right now.", grouped(players)));
                let controller = self.game().and_then(|game| self.detail(game)?.controller.as_deref()).map(|support| {
                    if support == "full" {
                        "It can be played with a controller."
                    } else {
                        "It partly works with a controller."
                    }
                    .to_owned()
                });
                let mut lines: Vec<_> = playing.into_iter().chain(controller).map(Line::Text).collect();
                lines.extend(about_lines(self.about()?));
                Some(Text { above, title: heading.into(), picture: None, lines: lines.into(), post: false })
            }
        }
    }

    pub(super) fn act_reading(&mut self, action: Action) {
        let more = &mut self.page.more;
        let push = match action {
            Action::Up => -PRESS,
            Action::Down => PRESS,
            Action::PageStep(step) => LEAF * step as f32,
            Action::Back | Action::Accept => {
                more.reading = None;
                self.cue = Some(Cue::Back);
                return;
            }
            _ => return,
        };
        more.push += push;
    }

    /// True when that was all there is to do. What concerns the whole page is left to it.
    pub(super) fn act_more(&mut self, action: Action) -> bool {
        if let Action::Piece(piece) = action {
            if let Some(at) = self.pieces().iter().position(|other| *other == piece) {
                self.focus = at;
                self.choose_more();
            }
            return true;
        }
        if !matches!(action, Action::Left | Action::Right | Action::Up | Action::Down) {
            return false;
        }
        let pieces = self.pieces();
        let Some(&piece) = pieces.get(self.focus) else { return false };
        if let Piece::News(at) = piece {
            self.page.more.post = at;
        }
        let next = self.near(&pieces, piece, action).and_then(|next| pieces.iter().position(|piece| *piece == next));
        if let Some(next) = next {
            self.focus = next;
        }
        next.is_some()
    }

    /// What lies next to a piece on the screen.
    fn near(&self, pieces: &[Piece], piece: Piece, action: Action) -> Option<Piece> {
        let has = |piece: Piece| pieces.contains(&piece).then_some(piece);
        let (news, links) = (self.news().len(), self.links().len());
        let below = [Piece::Facts, Piece::Link(0), Piece::Extra(0), Piece::Own(0)];
        let row = || has(Piece::Extra(0)).or_else(|| has(Piece::Own(0)));
        let before = || has(Piece::Link(LINKS - 1)).or_else(|| has(Piece::Facts));
        let above =
            || has(Piece::News(self.page.more.post)).or_else(|| has(Piece::Again)).or_else(|| has(Piece::Waiting));
        match (piece, action) {
            (Piece::News(at), _) => {
                let inside = step(at, news, action).map(Piece::News);
                inside.or_else(|| {
                    (action == Action::Down).then(|| {
                        // The large post stands above how well it runs, and the small ones above the add-ons.
                        let order = if at == 0 {
                            below
                        } else {
                            [Piece::Extra(0), Piece::Own(0), Piece::Link(0), Piece::Facts]
                        };
                        order.into_iter().find_map(has)
                    })?
                })
            }
            (Piece::Waiting | Piece::Again, Action::Down) => below.into_iter().find_map(has),
            (Piece::Facts, Action::Right) => has(Piece::Link(0)).or_else(row),
            (Piece::Link(at), Action::Right) if at % LINKS + 1 < LINKS && at + 1 < links => Some(Piece::Link(at + 1)),
            (Piece::Link(_), Action::Right) => row(),
            (Piece::Link(at), Action::Left) if at % LINKS > 0 => Some(Piece::Link(at - 1)),
            (Piece::Link(_), Action::Left) => has(Piece::Facts),
            (Piece::Link(at), Action::Down) => has(Piece::Link(at + LINKS)),
            (Piece::Link(at), Action::Up) if at >= LINKS => Some(Piece::Link(at - LINKS)),
            (Piece::Extra(at), Action::Right) => has(Piece::Extra(at + 1)).or_else(|| has(Piece::Own(0))),
            (Piece::Extra(0), Action::Left) => before(),
            (Piece::Extra(at), Action::Left) => Some(Piece::Extra(at - 1)),
            (Piece::Own(at), Action::Right) => has(Piece::Own(at + 1)),
            (Piece::Own(0), Action::Left) => self.extras().len().checked_sub(1).map(Piece::Extra).or_else(before),
            (Piece::Own(at), Action::Left) => Some(Piece::Own(at - 1)),
            (Piece::Facts | Piece::Link(_) | Piece::Extra(_) | Piece::Own(_), Action::Up) => above(),
            _ => None,
        }
    }

    pub(super) fn choose_more(&mut self) {
        let Some(piece) = self.piece() else { return };
        let reading = match piece {
            Piece::Waiting => return,
            Piece::Again => {
                self.page.more.reset();
                self.cue = Some(Cue::Choose);
                return;
            }
            Piece::News(at) => {
                self.page.more.post = at;
                Reading::Post(at)
            }
            Piece::Facts => Reading::About,
            Piece::Link(at) => {
                if let Some(link) = self.links().get(at) {
                    self.open_url(&link.url);
                }
                return;
            }
            Piece::Own(at) => {
                let id = self.alike(at).map(|(game, _)| game.id.clone());
                if let Some(index) = id.and_then(|id| self.games.iter().position(|game| game.id == id)) {
                    self.page_open = false;
                    self.tab = Tab::Library;
                    self.bring(index);
                    self.open_page();
                }
                return;
            }
            Piece::Extra(at) => {
                if let Some(url) = self.extras().get(at).map(|extra| extra.url.clone()) {
                    self.open_url(&url);
                }
                return;
            }
        };
        (self.page.more.reading, self.page.more.push) = (Some(reading), 0.0);
        self.cue = Some(Cue::Open);
    }

    /// Asks one thing after the other, once somebody goes down the page.
    pub(super) fn fetch_more(&mut self, game: &Game, worker: &Worker) {
        if self.strip == Strip::Buttons
            || game.source == Source::Emulated
            || self.page.more.known.contains_key(&game.id)
        {
            return;
        }
        self.page.more.known.insert(game.id.clone(), Facts::default());
        let (game, config, games) = (game.clone(), self.config.clone(), self.games.clone());
        let (mut turn, mut posts, mut about) = (0, vec![], None);
        worker.keep_running(move || {
            turn += 1;
            let found = match turn {
                1 => {
                    let news = meta::news(&game);
                    posts = news.clone().unwrap_or_default();
                    Found::News(news)
                }
                2 => {
                    let answer = meta::about(&game, &config);
                    about = answer.as_ref().ok().cloned();
                    Found::About(answer)
                }
                3 => Found::Players(meta::players_online(&game)),
                4 => Found::Pictures(meta::news_pictures(&posts).into_iter().map(|path| path.map(measured)).collect()),
                5 => Found::Extras(
                    about.as_ref().and_then(|about| meta::extras(&game, about, &config).ok()).unwrap_or_default(),
                ),
                6 => Found::Similar(meta::similar(&game, &games)),
                _ => return None,
            };
            Some(Msg::More(game.id.clone(), found))
        });
    }

    pub(super) fn learn_more(&mut self, id: String, found: Found) {
        let here = self.game().is_some_and(|game| game.id == id) && self.strip == Strip::More;
        let before = if here { self.pieces().get(self.focus).copied() } else { None };
        let facts = self.page.more.known.entry(id).or_default();
        match found {
            Found::News(news) => facts.news = Some(news),
            Found::About(about) => facts.about = Some(about),
            Found::Players(players) => facts.players = players,
            Found::Pictures(pictures) => facts.pictures = pictures,
            Found::Extras(extras) => facts.extras = extras,
            Found::Similar(similar) => facts.similar = similar,
        }
        if here {
            // The focus stays on what it is on, although others came in before it.
            let pieces = self.pieces();
            self.focus = before.and_then(|before| pieces.iter().position(|piece| *piece == before)).unwrap_or(0);
            if pieces.is_empty() {
                self.strip = Strip::Yours;
            }
        }
    }
}

/// With whether the picture is so wide that it would fill less than half of a card.
fn measured(path: PathBuf) -> (PathBuf, bool) {
    let reader = image::ImageReader::open(&path).ok().and_then(|reader| reader.with_guessed_format().ok());
    let size = reader.and_then(|reader| reader.into_dimensions().ok());
    (path, size.is_some_and(|(width, height)| u64::from(width) > u64::from(height) * 4))
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// A day in full, with its year when that is another one.
pub fn date(when: u64) -> String {
    day(Date::of(when))
}

pub fn day(date: Date) -> String {
    let today = Date::today();
    let month = MONTHS[usize::from(date.month.clamp(1, 12)) - 1];
    if date.year == today.year {
        format!("{} {month}", date.day)
    } else {
        format!("{} {month} {}", date.day, date.year)
    }
}

/// 12345 as "12,345".
fn grouped(number: u32) -> String {
    let digits = number.to_string();
    let parts: Vec<_> = digits.as_bytes().rchunks(3).rev().map(String::from_utf8_lossy).collect();
    parts.join(",")
}

fn about_lines(about: &About) -> Vec<Line> {
    let mut lines = vec![];
    if cfg!(target_os = "linux") {
        let linux = about.linux.map(|runs| match runs {
            Runs::Native => "There is a version made for Linux.",
            Runs::Well => "It runs well on Linux through Proton.",
            Runs::WithHelp => {
                "It runs on Linux through Proton, but some things may need a hand, such as small text or a keyboard."
            }
            Runs::Badly => "It does not run well on Linux.",
        });
        let deck = match about.deck {
            Deck::Verified => Some("Valve tested it: Verified for Steam Deck."),
            Deck::Playable => Some("Valve tested it: Playable on Steam Deck."),
            Deck::Unsupported => Some("Valve tested it: Unsupported on Steam Deck."),
            Deck::Unknown => None,
        };
        lines.extend(linux.into_iter().chain(deck).map(|words| Line::Text(words.into())));
    }
    let mut part = |heading: &str, items: Vec<String>| {
        if !items.is_empty() {
            lines.push(Line::Heading(heading.into()));
            lines.extend(items.into_iter().map(Line::Item));
        }
    };
    let needs = about.needs.iter().map(|need| {
        let verdict = match need.enough {
            Some(true) => ", which this computer has",
            Some(false) => ", which is more than this computer has",
            None => "",
        };
        format!("{}: {}{verdict}", need.what, need.wanted)
    });
    part("What it needs", needs.collect());
    part("Ways to play", about.players.clone());
    let language = |spoken: bool| {
        let names =
            about.languages.iter().filter(|language| language.audio == spoken).map(|language| language.name.as_str());
        names.collect::<Vec<_>>().join(", ")
    };
    let languages = [(true, "Spoken and written"), (false, "Written")].map(|(spoken, about)| (language(spoken), about));
    let languages = languages.into_iter().filter(|(names, _)| !names.is_empty());
    part("Languages", languages.map(|(names, about)| format!("{about}: {names}")).collect());
    part("Age rating", about.age.iter().cloned().collect());
    lines
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::state::yours_tests;
    use onlauncher_core::achievements::Achievements;

    pub fn post(title: &str) -> News {
        News {
            title: title.into(),
            when: 1_800_000_000,
            patch: false,
            lines: vec![Line::Heading("New".into()), Line::Text("Cake.".into()), Line::Item("More cake".into())],
            picture: None,
            url: String::new(),
        }
    }

    fn extra(at: u32) -> Extra {
        Extra {
            appid: at,
            title: format!("Icing {at}"),
            price: Some("€5.99".into()),
            savings_percent: 70,
            ..Default::default()
        }
    }

    /// The fourth part of the page, with so many posts and add-ons.
    pub fn page(news: Result<usize, String>, extras: u32) -> App {
        let mut app = yours_tests::page(Achievements::None, 0);
        let news = news.map(|count| (0..count).map(|at| post(&format!("Post {at}"))).collect());
        let about = About { deck: Deck::Verified, linux: Some(Runs::Well), ..Default::default() };
        for found in [
            Found::News(news),
            Found::About(Ok(about)),
            Found::Players(Some(12_345)),
            Found::Pictures(vec![None; 9]),
            Found::Extras((0..extras).map(extra).collect()),
        ] {
            app.receive(Msg::More("steam:7".into(), found));
        }
        while app.strip != Strip::More {
            go(&mut app, &[Action::Down]);
        }
        app
    }

    pub fn go(app: &mut App, actions: &[Action]) {
        let worker = Worker::default();
        actions.iter().for_each(|action| app.act(*action, &worker));
    }

    #[test]
    fn directions_follow_the_picture() {
        use Action::{Down, Left, Right, Up};
        let mut app = page(Ok(5), 3);
        for (action, piece) in [
            (Right, Piece::News(1)),
            (Down, Piece::News(2)),
            (Down, Piece::Extra(0)),
            (Right, Piece::Extra(1)),
            (Up, Piece::News(2)),
            (Left, Piece::News(0)),
            (Down, Piece::Facts),
            (Right, Piece::Link(0)),
            (Down, Piece::Link(2)),
            (Right, Piece::Link(3)),
            (Up, Piece::Link(1)),
            (Right, Piece::Extra(0)),
            (Left, Piece::Link(1)),
            (Left, Piece::Link(0)),
            (Left, Piece::Facts),
            (Up, Piece::News(0)),
        ] {
            go(&mut app, &[action]);
            assert_eq!(app.piece(), Some(piece), "{action:?}");
        }
        go(&mut app, &[Up]);
        assert_eq!(app.strip, Strip::Yours);
    }

    #[test]
    fn games_like_this_one_follow_the_add_ons() {
        for extras in [0, 2] {
            let mut app = page(Ok(1), extras);
            let other = Game { id: "steam:8".into(), title: "Pie".into(), ..app.games[0].clone() };
            app.games.push(other);
            let similar = vec![Similar { id: "steam:8".into(), series: None }];
            app.receive(Msg::More("steam:7".into(), Found::Similar(similar)));
            go(&mut app, &[Action::Down]);
            (0..3 + extras).for_each(|_| go(&mut app, &[Action::Right]));
            assert_eq!(app.piece(), Some(Piece::Own(0)));
            go(&mut app, &[Action::Left]);
            assert_eq!(app.piece(), Some(if extras > 0 { Piece::Extra(1) } else { Piece::Link(1) }));
            go(&mut app, &[Action::Right, Action::Accept]);
            assert!(app.page_open && app.strip == Strip::Buttons);
            assert_eq!(app.game().map(|game| game.id.as_str()), Some("steam:8"));
        }
    }

    #[test]
    fn a_thin_banner_is_only_for_reading() {
        let mut app = page(Ok(2), 0);
        app.games[0].hero = Some("/none/hero.jpg".into());
        let pictures = vec![Some(("/none/thin.jpg".into(), true)), Some(("/none/post.jpg".into(), false))];
        app.receive(Msg::More("steam:7".into(), Found::Pictures(pictures)));
        assert_ne!(app.news_picture(0), Some("/none/thin.jpg".into()));
        assert_eq!(app.news_picture(1), Some("/none/post.jpg".into()));
        go(&mut app, &[Action::Accept]);
        assert_eq!(app.reading().and_then(|text| text.picture), Some("/none/thin.jpg".into()));
    }

    #[test]
    fn a_post_takes_every_button_until_it_closes() {
        let mut app = page(Ok(2), 0);
        go(&mut app, &[Action::Accept]);
        assert!(app.is_reading() && !app.on_game());
        assert_eq!(app.reading().map(|text| text.title).as_deref(), Some("Post 0"));
        go(&mut app, &[Action::Down, Action::PageStep(1), Action::TabStep(1), Action::Play, Action::Left]);
        assert!(app.is_reading() && !app.launching);
        assert_eq!(app.page.more.push, PRESS + LEAF);
        go(&mut app, &[Action::Back]);
        assert!(!app.is_reading() && app.piece() == Some(Piece::News(0)));
        go(&mut app, &[Action::Down, Action::Accept]);
        assert_eq!(app.reading().map(|text| text.title).as_deref(), Some("Runs well here"));
        let playing = Line::Text("12,345 people are playing it right now.".into());
        assert!(app.reading().is_some_and(|text| text.lines.contains(&playing)));
    }

    #[test]
    fn what_is_missing_leaves_no_hole() {
        let app = page(Ok(0), 1);
        assert_eq!(app.piece(), Some(Piece::Facts));
        let mut app = page(Err("Offline.".into()), 0);
        assert_eq!(app.piece(), Some(Piece::Again));
        // Trying again waits for the answer, and the focus goes to the news when they come.
        go(&mut app, &[Action::Accept]);
        assert_eq!(app.piece(), Some(Piece::Waiting));
        app.receive(Msg::More("steam:7".into(), Found::News(Ok(vec![post("Hello")]))));
        assert_eq!(app.piece(), Some(Piece::News(0)));
        // Without anything to tell there is no such part.
        let mut app = yours_tests::page(Achievements::None, 0);
        app.receive(Msg::More("steam:7".into(), Found::News(Ok(vec![]))));
        app.receive(Msg::More("steam:7".into(), Found::About(Err("No.".into()))));
        go(&mut app, &[Action::Down, Action::Down, Action::Down]);
        assert_eq!(app.strip, Strip::Yours);
    }

    #[test]
    fn numbers_and_days_are_easy_to_read() {
        assert_eq!([0, 999, 1000, 1_234_567].map(grouped), ["0", "999", "1,000", "1,234,567"]);
        assert_eq!(date(1_583_064_000), "1 March 2020");
    }
}
