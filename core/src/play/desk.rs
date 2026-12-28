//! Handles the windows on Hyprland while a game starts. New ones wait on a hidden workspace, so onlauncher stays in
//! front until the game has a window.
//!
//! Rules in Hyprland do that, so those windows are never drawn. The rules end with the start, also after a crash, and
//! the user's settings are not changed.
use super::follow::LOOK;
use super::hyprland::{Hyprland, Window, is_address, is_plain, selector};
use super::start::Start;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, ErrorKind};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

const HIDDEN: &str = "special:onlauncher";
/// Hyprland keeps rules until it reads its settings again, so every start uses the same two.
const OFF: &str = "if onlauncher_rule then onlauncher_rule:set_enabled(false) end \
                   if onlauncher_game then onlauncher_game:set_enabled(false) end";
/// A window that takes the focus this soon after it opened or asked for it did so by itself. Later it was the user.
const PUSHY: Duration = Duration::from_millis(1500);
/// Hyprland drops the rules after this long without a sign of life from onlauncher.
const BEAT: Duration = Duration::from_secs(1);
const DEAD: Duration = Duration::from_secs(5);
/// Once the game is there, the window of onlauncher closes within this time.
const HIDING: Duration = Duration::from_secs(2);

/// Steam's windows are shown, and whether one of them had the focus since.
struct Shown {
    since: Duration,
    seen: bool,
}

pub struct Desk {
    desktop: Hyprland,
    events: Events,
    start: Start,
    /// The number of the game, if Steam starts it and reports its progress.
    id: Option<u32>,
    /// The window of onlauncher, its workspace, and how it fills the screen.
    own: String,
    home: String,
    full: u64,
    /// Windows that Steam opened since Play.
    steam: HashSet<String>,
    shown: Option<Shown>,
    pushed: HashMap<String, Duration>,
    /// Since when the window of the game is there.
    given: Option<Duration>,
    /// Windows of the game, the latest last.
    game: Vec<String>,
    /// Hidden windows that don't seem to be the game's.
    others: Vec<String>,
    /// The window of onlauncher closed.
    gone: bool,
    beat: Duration,
}

impl Desk {
    pub fn new(desktop: Hyprland, id: Option<u32>, start: Start) -> Option<Self> {
        let events = Events::of(&desktop)?;
        let me = u64::from(std::process::id());
        let own = desktop.known_windows().into_iter().filter(|window| window.pid == me).min_by_key(|own| own.rank)?;
        if !is_plain(&own.workspace) {
            return None;
        }
        let desk = Self {
            desktop,
            events,
            start,
            id,
            own: own.address,
            home: own.workspace,
            full: own.fullscreen,
            steam: HashSet::new(),
            shown: None,
            pushed: HashMap::new(),
            given: None,
            game: Vec::new(),
            others: Vec::new(),
            gone: false,
            beat: Duration::ZERO,
        };
        desk.hook(true);
        Some(desk)
    }

    /// Makes Hyprland open new windows out of sight, or stops that. Without Lua only those of Steam are moved, after
    /// they opened. Has to be called again before [`DEAD`] is over.
    fn hook(&self, on: bool) {
        if !on {
            self.desktop.say(&format!("/eval {OFF}"));
            return;
        }
        // The game opens out of sight too, or both would be next to each other until onlauncher closes.
        let (steam, game) = (self.id.is_some(), self.full > 0 && !self.gone);
        let (name, home, dead) = (&self.home, selector(&self.home), DEAD.as_millis());
        self.desktop.say(&format!(
            "/eval onlauncher_rule = onlauncher_rule or hl.window_rule({{ name = 'onlauncher', \
             match = {{ class = '^steam$' }}, workspace = '{HIDDEN} silent', no_initial_focus = true, \
             focus_on_activate = false }}) \
             onlauncher_game = onlauncher_game or hl.window_rule({{ name = 'onlauncher-game', \
             match = {{ class = 'negative:^(steam|onlauncher)$' }}, workspace = '{HIDDEN} silent', \
             no_initial_focus = true, focus_on_activate = false }}) \
             onlauncher_rule:set_enabled({steam}) onlauncher_game:set_enabled({game}) \
             onlauncher_beat = (onlauncher_beat or 0) + 1 \
             local beat = onlauncher_beat \
             hl.timer(function() if onlauncher_beat ~= beat then return end \
             {OFF} \
             local front \
             for _, w in ipairs(hl.get_windows()) do if w.workspace and w.workspace.name == '{HIDDEN}' then \
             hl.dispatch(hl.dsp.window.move({{ workspace = '{home}', follow = false, window = w }})) \
             if not front or w.class ~= 'steam' then front = w end end end \
             local active = hl.get_active_workspace() \
             if front and active and active.name == '{name}' then hl.dispatch(hl.dsp.focus({{ window = front }})) end \
             end, {{ timeout = {dead}, type = 'oneshot' }})"
        ));
    }

    /// Handles what happened. False once Hyprland is gone.
    pub fn look(&mut self, now: Duration) -> bool {
        let Some(events) = self.events.read() else { return false };
        if now - self.beat >= BEAT && self.shown.is_none() && !self.is_waived() {
            self.beat = now;
            self.hook(true);
            self.look_again(now);
        }
        for event in events {
            match event {
                Event::Opened(address, _) | Event::Urgent(address) if address == self.own => {}
                Event::Opened(address, class) => self.opened(now, address, &class),
                // A program that runs already may only bring up its existing window.
                Event::Urgent(address)
                    if self.given.is_none() && self.shown.is_none() && self.is_game(&address, false) =>
                {
                    self.give(now, address)
                }
                Event::Urgent(address) => _ = self.pushed.insert(address, now),
                Event::Closed(address) if address == self.own => self.make_way(),
                Event::Closed(address) => {
                    self.steam.remove(&address);
                    self.game.retain(|window| *window != address);
                    self.others.retain(|window| *window != address);
                }
            }
        }
        // The game must be visible, even if onlauncher stays open for some reason.
        if self.given(now).is_some_and(|ago| ago >= HIDING) {
            self.make_way();
        }
        self.pushed.retain(|_, at| now.saturating_sub(*at) < PUSHY);
        if self.given.is_some() || self.shown.is_none() && (self.full == 0 || self.pushed.is_empty()) {
            return true;
        }
        let windows = self.desktop.known_windows();
        if let Some(shown) = &mut self.shown {
            let own_first = windows.iter().any(|window| window.address == self.own && window.rank == 0);
            shown.seen |= !own_first;
            // The user came back from Steam.
            if own_first && shown.seen {
                self.cover(now);
            }
        } else if is_lost(&windows, &self.own, self.full, &self.pushed) {
            self.desktop.focus(&self.own);
            self.desktop.set_fullscreen(&self.own, self.full);
        }
        true
    }

    fn opened(&mut self, now: Duration, address: String, class: &str) {
        if self.id.is_some() && class == "steam" {
            self.steam.insert(address.clone());
            self.pushed.insert(address, now);
            if self.shown.is_none() {
                self.hide();
            }
        } else if self.is_waived() && class == "onlauncher" {
            // The user came back before the game was there.
            (self.own, self.gone) = (address, false);
            self.hook(true);
        } else if class == "steam" || self.is_proton(class) || self.is_game(&address, true) {
            self.give(now, address);
        } else {
            self.others.push(address.clone());
            if !self.let_go() || !self.desktop.focus(&address) {
                self.pushed.insert(address, now);
            }
        }
    }

    /// Called when the window of the game is there.
    fn give(&mut self, now: Duration, address: String) {
        self.given.get_or_insert(now);
        self.game.push(address);
        if self.gone {
            self.show_game();
        }
        self.start.window_seen();
    }

    /// A program can start another one and stay for a moment. Only once it is gone, its windows may belong to anyone.
    fn look_again(&mut self, now: Duration) {
        if self.given.is_some() || self.others.is_empty() || self.let_go() {
            return;
        }
        if let Some(at) = self.others.iter().position(|address| self.is_game(address, true)) {
            let address = self.others.remove(at);
            self.give(now, address);
        }
    }

    /// Proton's name for the windows of a game from Steam.
    fn is_proton(&self, class: &str) -> bool {
        self.id.is_some_and(|id| class.strip_prefix("steam_app_") == Some(&id.to_string()))
    }

    /// Whether a window belongs to what was started. When that is unknown, the next one that opens in front of
    /// onlauncher does, as a launcher that needs input must be visible.
    fn is_game(&self, address: &str, is_new: bool) -> bool {
        let windows = self.desktop.known_windows();
        let Some(window) = windows.iter().find(|window| window.address == address) else { return false };
        let belongs = self.start.belongs(window.pid, is_new);
        if belongs.is_none() && self.id.is_none() && !self.gone && self.is_in_use() {
            let same = windows.iter().filter(|other| other.pid == window.pid && other.address != address);
            self.start.adopt(window.pid, same.map(|other| other.address.clone()).collect());
            return true;
        }
        belongs == Some(true)
    }

    /// Whether the user is still on the workspace of onlauncher.
    fn is_in_use(&self) -> bool {
        self.desktop.active_workspace().is_none_or(|active| active == self.home)
    }

    /// The game had time to fill the screen, and no window of Steam is left that would cover it.
    pub fn is_settled(&self, now: Duration) -> bool {
        const TIME: Duration = Duration::from_secs(5);
        self.given(now).is_some_and(|ago| ago >= TIME) && !self.has_popup()
    }

    pub fn is_shown(&self) -> bool {
        self.shown.is_some()
    }

    /// For how long the window of the game is there.
    pub fn given(&self, now: Duration) -> Option<Duration> {
        self.given.map(|given| now.saturating_sub(given))
    }

    pub fn has_popup(&self) -> bool {
        self.desktop.known_windows().iter().any(|window| window.floating && self.steam.contains(&window.address))
    }

    /// Once the user is on another workspace, windows that aren't the game's go there, as they would have without
    /// onlauncher. Next to onlauncher they stay hidden, as one that fills the screen would end its fullscreen.
    fn let_go(&mut self) -> bool {
        let active = self.desktop.active_workspace().filter(|active| *active != self.home);
        let Some(active) = active else { return false };
        for window in self.desktop.known_windows() {
            if window.workspace == HIDDEN && self.others.contains(&window.address) {
                put(&self.desktop, &window.address, &selector(&active));
            }
        }
        self.others.clear();
        true
    }

    /// onlauncher is closed, so the game can be shown.
    fn make_way(&mut self) {
        if std::mem::replace(&mut self.gone, true) {
            return;
        }
        if self.is_waived() {
            self.hook(false);
            return self.uncover();
        }
        self.hook(true);
        self.show_game();
    }

    /// The user went to the desktop before the game was there, so nothing is hidden any more.
    fn is_waived(&self) -> bool {
        self.gone && self.given.is_none()
    }

    /// Shows everything but Steam.
    pub fn release(&self) {
        // One that chose another screen by itself is already visible.
        for window in self.desktop.known_windows() {
            if window.workspace == HIDDEN && !self.steam.contains(&window.address) {
                put(&self.desktop, &window.address, &selector(&self.home));
            }
        }
    }

    fn show_game(&self) {
        self.release();
        if let Some(window) = self.game.last() {
            self.desktop.focus(window);
        }
    }

    /// Hides what Steam opened since Play.
    fn hide(&self) {
        for window in self.desktop.known_windows() {
            if window.workspace == self.home && self.steam.contains(&window.address) {
                put(&self.desktop, &window.address, HIDDEN);
            }
        }
    }

    /// False if Steam has no window worth showing.
    pub fn show(&mut self, now: Duration) -> bool {
        self.hook(false);
        self.shown = Some(Shown { since: now, seen: false });
        self.uncover();
        let mut steam: Vec<_> = self.desktop.known_windows().into_iter().filter(|w| w.class == "steam").collect();
        steam.sort_by_key(|window| (window.floating, window.rank));
        let Some(first) = steam.first() else { return false };
        self.desktop.focus(&first.address);
        !first.floating
    }

    /// The opposite of `show`.
    pub fn cover(&mut self, now: Duration) {
        if self.shown.as_ref().is_some_and(|shown| now > shown.since) {
            self.shown = None;
            self.hook(true);
            self.hide();
            // Also what Steam had open before.
            let steam = self.desktop.known_windows().into_iter().filter(|window| window.class == "steam");
            self.pushed.extend(steam.map(|window| (window.address, now)));
        }
    }

    fn uncover(&self) {
        for window in self.desktop.known_windows() {
            if window.workspace == HIDDEN {
                put(&self.desktop, &window.address, &selector(&self.home));
            }
        }
    }

    pub fn leave(mut self) {
        if self.given.is_some() {
            self.make_way();
        }
        self.hook(false);
        self.uncover();
    }
}

/// Whether one of the `pushed` windows took the screen from onlauncher. The user may go wherever they like.
fn is_lost(windows: &[Window], own: &str, full: u64, pushed: &HashMap<String, Duration>) -> bool {
    let Some(own) = windows.iter().find(|window| window.address == own) else { return false };
    let first = windows.iter().find(|window| window.rank == 0);
    own.rank == 0 && own.fullscreen != full || first.is_some_and(|first| pushed.contains_key(&first.address))
}

/// Moves a window without following it.
fn put(desktop: &Hyprland, address: &str, workspace: &str) -> bool {
    desktop.dispatch(
        &format!("hl.dsp.window.move({{ workspace = '{workspace}', follow = false, window = 'address:0x{address}' }})"),
        &format!("movetoworkspacesilent {workspace},address:0x{address}"),
    )
}

#[derive(Debug, PartialEq)]
enum Event {
    /// With the class of the window.
    Opened(String, String),
    /// A window asks for the focus.
    Urgent(String),
    Closed(String),
}

fn event(line: &str) -> Option<Event> {
    let (kind, data) = line.split_once(">>")?;
    let mut parts = data.splitn(4, ',');
    let address = parts.next().filter(|address| is_address(address))?.to_owned();
    match kind {
        "openwindow" => Some(Event::Opened(address, parts.nth(1)?.to_owned())),
        "urgent" => Some(Event::Urgent(address)),
        "closewindow" => Some(Event::Closed(address)),
        _ => None,
    }
}

struct Events(BufReader<UnixStream>, Vec<u8>);

impl Events {
    fn of(desktop: &Hyprland) -> Option<Self> {
        let stream = desktop.listen()?;
        stream.set_read_timeout(Some(LOOK)).ok()?;
        Some(Self(BufReader::new(stream), Vec::new()))
    }

    /// Waits a short while. None once Hyprland is gone.
    fn read(&mut self) -> Option<Vec<Event>> {
        let until = Instant::now() + LOOK;
        while Instant::now() < until {
            match self.0.read_until(b'\n', &mut self.1) {
                Ok(0) => return None,
                Ok(_) => {
                    let found = event(String::from_utf8_lossy(&self.1).trim_end());
                    self.1.clear();
                    if let Some(found) = found {
                        return Some(vec![found]);
                    }
                }
                Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => break,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
        Some(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_events() {
        let opened = |class: &str| Some(Event::Opened("5576b948cbb0".into(), class.into()));
        assert_eq!(event("openwindow>>5576b948cbb0,1,steam,Launching..."), opened("steam"));
        assert_eq!(event("openwindow>>5576b948cbb0,1,cake,a, b"), opened("cake"));
        assert_eq!(event("urgent>>5576b948cbb0"), Some(Event::Urgent("5576b948cbb0".into())));
        assert_eq!(event("closewindow>>5576b948cbb0"), Some(Event::Closed("5576b948cbb0".into())));
        assert_eq!(event("openwindow>>x' }) evil(,1,steam,Launching..."), None);
        assert_eq!(event("openwindow>>1"), None);
        assert_eq!(event("activewindow>>5576b948cbb0,a"), None);
    }

    #[test]
    fn notices_when_the_screen_is_lost() {
        let window = |address: &str, rank, fullscreen| Window {
            address: address.into(),
            rank,
            fullscreen,
            ..Default::default()
        };
        let pushed = HashMap::from([("b".to_owned(), Duration::ZERO)]);
        let is_lost = |windows: &[Window]| is_lost(windows, "a", 2, &pushed);
        assert!(!is_lost(&[window("a", 0, 2), window("b", 1, 0)]));
        assert!(is_lost(&[window("a", 1, 2), window("b", 0, 0)]));
        assert!(is_lost(&[window("a", 0, 0)]));
        assert!(!is_lost(&[window("a", 2, 2), window("b", 1, 0), window("c", 0, 0)]), "the user went there");
        assert!(!is_lost(&[window("b", 0, 0)]), "its window is closed");
    }

    #[test]
    fn names_workspaces_the_way_hyprland_wants() {
        assert_eq!((selector("3"), selector("games")), ("3".into(), "name:games".into()));
        assert!(is_plain("web 2") && !is_plain("a' })") && !is_plain(""));
    }
}
