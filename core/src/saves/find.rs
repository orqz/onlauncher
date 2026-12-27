//! Finds the saves of a game on this computer.
use super::known::{self, Place};
use crate::emulators::host::{Host, Os, extension, name_of};
use crate::library::windows_folder;
use crate::model::*;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// No game keeps this many separate files that have to be named one by one.
const MOST_PLACES: usize = 500;

/// Every place where a game may keep its saves, whether something is there yet or not.
#[derive(Debug)]
pub struct Finder {
    spots: Vec<Spot>,
    broad: Vec<PathBuf>,
}

#[derive(Debug, PartialEq)]
struct Spot {
    /// A folder that exists, without links in its path.
    base: PathBuf,
    /// Names below it, which can hold `*` and `?`. Empty for a folder the user picked.
    names: Vec<String>,
}

/// Where the names of the placeholders lead for one system: this computer, or the Windows that a game runs in.
struct World {
    os: &'static str,
    folders: Vec<(&'static str, PathBuf)>,
}

impl Finder {
    pub fn new(game: &Game, config: &Config, hurry: bool) -> Result<Self, String> {
        let host = Host::current();
        let options = config.start(&game.id);
        if let Some(folder) = &options.save_folder {
            let base = check_chosen(folder)?;
            return Ok(Self { spots: vec![Spot { base, names: vec![] }], broad: broad(&host) });
        }
        if game.source == Source::Emulated {
            return Err("Emulators keep saves in many ways, so choose the folder with the saves first.".into());
        }
        Ok(Self::on(&host, game, &options, &known::places(game, hurry)?))
    }

    pub(super) fn on(host: &Host, game: &Game, options: &StartOptions, places: &[Place]) -> Self {
        let worlds = worlds(host, game, options);
        let store = store(game.source);
        let mut spots = Vec::new();
        for place in places {
            for world in &worlds {
                let fits = place.when.is_empty()
                    || place.when.iter().any(|when| {
                        when.os.as_deref().is_none_or(|os| os == world.os)
                            && when.store.as_deref().is_none_or(|name| Some(name) == store)
                    });
                if let Some(spot) = world.spot(&place.path).filter(|spot| fits && !spots.contains(spot)) {
                    spots.push(spot);
                }
            }
        }
        Self { spots, broad: broad(host) }
    }

    /// The files and folders that are there, none inside another.
    pub fn places(&self) -> Vec<PathBuf> {
        let mut found: Vec<PathBuf> = Vec::new();
        for spot in &self.spots {
            found.extend(matches(&spot.base, &spot.names).into_iter().filter(|place| self.allows(place)));
        }
        found.sort();
        // A folder comes before everything inside it.
        let mut places: Vec<PathBuf> = Vec::new();
        for place in found {
            if !places.iter().any(|known| place.starts_with(known)) {
                places.push(place);
            }
        }
        places
    }

    /// Whether this is a place for saves of the game that nothing else uses. It does not have to exist.
    pub fn allows(&self, place: &Path) -> bool {
        if self.broad.iter().any(|broad| broad.starts_with(place)) {
            return false;
        }
        self.spots.iter().any(|spot| {
            let Ok(below) = place.strip_prefix(&spot.base) else { return false };
            let parts: Vec<_> = below.components().collect();
            let same = parts.len() == spot.names.len()
                && parts
                    .iter()
                    .zip(&spot.names)
                    .all(|(part, name)| matches!(part, Component::Normal(part) if fits(name, &part.to_string_lossy())));
            // A link on the way would lead out of the folder.
            let mut path = spot.base.clone();
            same && parts.iter().all(|part| {
                path.push(part);
                fs::symlink_metadata(&path).map_or(true, |about| !about.file_type().is_symlink())
            })
        })
    }
}

/// Folders that many programs share, so they are never the save folder of one game.
fn broad(host: &Host) -> Vec<PathBuf> {
    let home = host.home.canonicalize().unwrap_or_else(|_| host.home.clone());
    let shared = [
        "Desktop",
        "Documents/My Games",
        "Downloads",
        "Games",
        "Music",
        "Pictures",
        "Videos",
        "Saved Games",
        ".config",
        ".local/share",
        ".local/state",
        ".cache",
        ".steam",
        ".var/app",
        "AppData/Roaming",
        "AppData/Local",
        "AppData/LocalLow",
        "Library/Application Support",
        "Library/Preferences",
        ".local/share/Steam/steamapps/common",
    ];
    shared.iter().map(|name| home.join(name)).chain([data_dir().join("saves")]).collect()
}

/// Checks a folder that the user picked by hand.
pub fn check_chosen(folder: &Path) -> Result<PathBuf, String> {
    check_chosen_on(&Host::current(), folder)
}

fn check_chosen_on(host: &Host, folder: &Path) -> Result<PathBuf, String> {
    let real = folder.canonicalize().map_err(|_| format!("{} is no longer there.", name_of(folder)))?;
    if !real.is_dir() {
        return Err("Choose the folder that holds the saves, not a file in it.".into());
    }
    let shared = broad(host).iter().any(|broad| broad.starts_with(&real));
    let in_windows = real.components().any(|part| part.as_os_str() == "drive_c")
        && ["drive_c", "users", "Documents", "My Games", "AppData", "Roaming", "Local", "LocalLow"]
            .iter()
            .any(|name| real.ends_with(name));
    if shared || in_windows || real.components().count() < 4 {
        return Err(format!("{} holds more than the saves of one game, so choose a folder inside it.", name_of(&real)));
    }
    Ok(real)
}

fn store(source: Source) -> Option<&'static str> {
    match source {
        Source::Steam => Some("steam"),
        Source::Epic => Some("epic"),
        Source::Gog => Some("gog"),
        Source::Ubisoft => Some("uplay"),
        _ => None,
    }
}

fn worlds(host: &Host, game: &Game, options: &StartOptions) -> Vec<World> {
    let mut worlds = vec![here(host)];
    if host.os == Os::Linux
        && let Some(folder) = windows_of(host, game, options)
    {
        let drive = folder.join("drive_c");
        let users = fs::read_dir(drive.join("users")).into_iter().flatten().flatten();
        worlds.extend(users.filter(|user| user.file_name() != "Public").map(|user| windows(&drive, &user.path())));
    }
    if let Some(dir) = &game.install_dir {
        worlds.iter_mut().for_each(|world| world.folders.push(("<base>", dir.clone())));
    }
    worlds
}

/// The folder with the Windows a game runs in, where that is known for sure.
fn windows_of(host: &Host, game: &Game, options: &StartOptions) -> Option<PathBuf> {
    match &game.launch {
        LaunchTarget::Exe { path, .. } if extension(path) == "exe" => {
            Some(options.prefix.clone().unwrap_or_else(|| {
                let own_wine = options.runner.as_ref().is_some_and(|runner| runner.is_file());
                let umu = !own_wine && host.which("umu-run").is_some();
                host.home.join(if umu { "Games/umu/umu-default" } else { ".wine" })
            }))
        }
        LaunchTarget::Uri(_) => windows_folder(game.install_dir.as_deref()?, game.steam_appid?),
        _ => None,
    }
}

fn here(host: &Host) -> World {
    let var = |name: &str, usual: &str| {
        let set = std::env::var_os(name).map(PathBuf::from).filter(|dir| dir.is_absolute());
        // The computers made up by tests have no variables.
        set.filter(|_| !cfg!(test)).unwrap_or_else(|| host.home.join(usual))
    };
    let home = ("<home>", host.home.clone());
    match host.os {
        Os::Windows => World {
            os: "windows",
            folders: vec![
                home,
                ("<winAppData>", var("APPDATA", "AppData/Roaming")),
                ("<winLocalAppData>", var("LOCALAPPDATA", "AppData/Local")),
                ("<winLocalAppDataLow>", host.home.join("AppData/LocalLow")),
                ("<winDocuments>", host.home.join("Documents")),
                ("<winPublic>", var("PUBLIC", "../Public")),
                ("<winProgramData>", var("ProgramData", "../../ProgramData")),
            ],
        },
        Os::Mac => World { os: "mac", folders: vec![home] },
        Os::Linux => World {
            os: "linux",
            folders: vec![
                home,
                ("<xdgData>", var("XDG_DATA_HOME", ".local/share")),
                ("<xdgConfig>", host.config.clone()),
            ],
        },
    }
}

fn windows(drive: &Path, user: &Path) -> World {
    World {
        os: "windows",
        folders: vec![
            ("<home>", user.to_owned()),
            ("<winAppData>", user.join("AppData/Roaming")),
            ("<winLocalAppData>", user.join("AppData/Local")),
            ("<winLocalAppDataLow>", user.join("AppData/LocalLow")),
            ("<winDocuments>", user.join("Documents")),
            ("<winPublic>", drive.join("users/Public")),
            ("<winProgramData>", drive.join("ProgramData")),
        ],
    }
}

impl World {
    /// None for paths with placeholders that say nothing certain here, such as Steam's own folders.
    fn spot(&self, path: &str) -> Option<Spot> {
        let (start, rest) = path.split_once('/')?;
        let (_, base) = self.folders.iter().find(|(name, _)| *name == start)?;
        let rest = rest.replace("<storeUserId>", "*");
        let names: Vec<String> =
            rest.split('/').filter(|name| !name.is_empty() && *name != ".").map(Into::into).collect();
        let odd = |name: &String| name == ".." || name.contains(['<', '>', '\\', '\0']) || name.contains("**");
        let vague = names.iter().all(|name| name.chars().all(|c| "*?.".contains(c)));
        if vague || names.iter().any(odd) {
            return None;
        }
        Some(Spot { base: base.canonicalize().ok()?, names })
    }
}

/// Everything below `base` that fits the names, one folder at a time.
fn matches(base: &Path, names: &[String]) -> Vec<PathBuf> {
    let mut found = vec![base.to_owned()];
    for name in names {
        let mut next = Vec::new();
        for folder in &found {
            // An exact name saves looking through the whole folder.
            let exact = folder.join(name);
            if !name.contains(['*', '?']) && fs::symlink_metadata(&exact).is_ok() {
                next.push(exact);
                continue;
            }
            let entries = fs::read_dir(folder).into_iter().flatten().flatten();
            next.extend(entries.map(|entry| entry.path()).filter(|path| fits(name, &name_of(path))));
        }
        next.sort();
        next.truncate(MOST_PLACES);
        found = next;
    }
    found
}

/// Whether a file name fits a pattern. Capitals do not matter, as games for Windows are careless with them.
fn fits(pattern: &str, name: &str) -> bool {
    let lower = |text: &str| text.to_lowercase().chars().collect::<Vec<_>>();
    let (pattern, name) = (lower(pattern), lower(name));
    let (mut p, mut n) = (0, 0);
    // The last star, and how far it reached.
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some((p, n));
                p += 1;
            }
            Some(c) if *c == '?' || *c == name[n] => {
                p += 1;
                n += 1;
            }
            _ => {
                let Some((at, reached)) = star else { return false };
                star = Some((at, reached + 1));
                p = at + 1;
                n = reached + 1;
            }
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emulators::host::test_host;
    use crate::testing::TempDir;

    #[test]
    fn stars_fit_like_in_a_shell() {
        for (pattern, name) in
            [("*.sav", "A.SAV"), ("save?.dat", "save1.dat"), ("*a*b", "xaxxb"), ("*", ""), ("a", "A")]
        {
            assert!(fits(pattern, name), "{pattern} {name}");
        }
        for (pattern, name) in [("*.sav", "a.sa"), ("save?.dat", "save.dat"), ("", "a"), ("a*b", "ac")] {
            assert!(!fits(pattern, name), "{pattern} {name}");
        }
    }

    #[test]
    fn unclear_paths_are_no_places() {
        let dir = TempDir::new("saves-unclear");
        let world = World { os: "linux", folders: vec![("<home>", dir.0.clone()), ("<base>", dir.0.clone())] };
        for path in
            ["<base>", "<base>/", "<base>/*", "<home>/../x", "<root>/a", "<home>/**/a", "<home>/<game>", "/etc/a", "a"]
        {
            assert_eq!(world.spot(path), None, "{path}");
        }
        let names = |path: &str| world.spot(path).unwrap().names;
        assert_eq!(names("<home>/a/<storeUserId>/*.sav"), ["a", "*", "*.sav"]);
    }

    #[test]
    fn shared_folders_cannot_be_chosen() {
        let dir = TempDir::new("saves-chosen");
        let host = test_host(&dir.0);
        for folder in ["home/Documents/Cake", "home/.local/share", "w/drive_c/users/me/Documents/Cake"] {
            fs::create_dir_all(dir.0.join(folder)).unwrap();
        }
        let check = |folder: &str| check_chosen_on(&host, &dir.0.join(folder));
        assert!(check("home/Documents/Cake").is_ok() && check("w/drive_c/users/me/Documents/Cake").is_ok());
        for folder in ["home", "", "home/Documents", "home/.local", "w/drive_c/users/me/Documents", "w/drive_c", "gone"]
        {
            assert!(check(folder).is_err(), "{folder}");
        }
        assert!(check_chosen_on(&host, Path::new("/")).is_err());
    }
}
