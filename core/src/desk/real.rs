//! The PC itself. What a system has no way for here is reported as missing, and the interface leaves it out.
use super::{run::run, *};

pub struct Real;

impl Desk for Real {
    fn powers(&self) -> Vec<Power> {
        // A program under development must not turn off the PC it is made on.
        if cfg!(debug_assertions) {
            return vec![];
        }
        system::powers()
    }

    fn power(&self, power: Power) -> Result<(), String> {
        if cfg!(debug_assertions) || is_scripted() {
            return Err("Not in a test version".into());
        }
        system::power(power)
    }

    fn speakers(&self) -> Option<Speakers> {
        let sinks = cfg!(target_os = "linux").then(|| run("pactl", &["-f", "json", "list", "sinks"]))?.ok()?;
        let current = run("pactl", &["get-default-sink"]).ok()?;
        volume::read(&sinks, &String::from_utf8_lossy(&current))
    }

    fn set_volume(&self, speakers: &Speakers, percent: u32) -> Result<(), String> {
        let output = speakers.output().ok_or("There is no output")?;
        let channels: Vec<String> = speakers.scaled(percent).iter().map(u64::to_string).collect();
        let mut arguments = vec!["set-sink-volume", &output.id];
        arguments.extend(channels.iter().map(|channel| &**channel));
        run("pactl", &arguments).map(drop)
    }

    fn mute(&self, speakers: &Speakers, muted: bool) -> Result<(), String> {
        let output = speakers.output().ok_or("There is no output")?;
        run("pactl", &["set-sink-mute", &output.id, if muted { "1" } else { "0" }]).map(drop)
    }

    fn send_to(&self, output: &Output) -> Result<(), String> {
        if !volume::is_safe(&output.id) {
            return Err("This output has a strange name".into());
        }
        run("pactl", &["set-default-sink", &output.id]).map(drop)
    }

    fn song(&self, before: Option<&str>) -> Option<Song> {
        let bus = ["org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "ListNames"];
        let names = cfg!(target_os = "linux").then(|| ask("--user", &bus))?.ok()?;
        let songs = music::players(&names).into_iter().filter_map(|player| {
            let properties = "org.freedesktop.DBus.Properties";
            let what = [&player, OBJECT, properties, "GetAll", "s", PLAYER];
            music::read(&player, &ask("--user", &what).ok()?)
        });
        music::pick(songs.collect(), before)
    }

    fn press(&self, song: &Song, press: Press) -> Result<(), String> {
        if !music::is_player(&song.player) {
            return Err("The player is gone".into());
        }
        let press = match press {
            Press::Previous => "Previous",
            Press::Pause => "PlayPause",
            Press::Next => "Next",
        };
        ask("--user", &[&song.player, OBJECT, PLAYER, press]).map(drop)
    }

    fn battery(&self) -> Option<Charge> {
        system::battery()
    }

    fn online(&self) -> Option<bool> {
        super::network::read("/sys/class/net".as_ref())
    }

    fn crowd(&self) -> Option<Crowd> {
        crate::play::crowd()
    }

    fn close(&self, program: &str) -> Result<(), String> {
        crate::play::close(program)
    }
}

const OBJECT: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

fn ask(bus: &str, what: &[&str]) -> Result<Vec<u8>, String> {
    // A player that hangs must not hold up the rest.
    let mut arguments = vec![bus, "--json=short", "--timeout=1", "call"];
    arguments.extend(what);
    run("busctl", &arguments)
}

#[cfg(target_os = "linux")]
mod system {
    use super::*;

    const LOGIND: [&str; 3] = ["org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager"];

    fn name(power: Power) -> &'static str {
        match power {
            Power::Sleep => "Suspend",
            Power::Restart => "Reboot",
            Power::Off => "PowerOff",
        }
    }

    pub fn powers() -> Vec<Power> {
        // Anything but a plain yes would ask for a password, which a controller can't type there.
        let allowed = |power: &Power| {
            let question = format!("Can{}", name(*power));
            let answer = ask("--system", &[&LOGIND[..], &[&question]].concat()).unwrap_or_default();
            let answer: serde_json::Value = serde_json::from_slice(&answer).unwrap_or_default();
            answer["data"][0] == "yes"
        };
        [Power::Sleep, Power::Restart, Power::Off].into_iter().filter(allowed).collect()
    }

    pub fn power(power: Power) -> Result<(), String> {
        let order = [&LOGIND[..], &[name(power), "b", "false"]].concat();
        ask("--system", &order).map(drop).map_err(|_| "The PC did not allow it".into())
    }

    pub fn battery() -> Option<Charge> {
        battery::read("/sys/class/power_supply".as_ref())
    }
}

#[cfg(windows)]
mod system {
    use super::*;
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS, SetSuspendState};

    pub fn powers() -> Vec<Power> {
        vec![Power::Sleep, Power::Restart, Power::Off]
    }

    pub fn power(power: Power) -> Result<(), String> {
        let how = match power {
            // SAFETY: takes three plain values.
            Power::Sleep if unsafe { SetSuspendState(false, false, false) } => return Ok(()),
            Power::Sleep => return Err("The PC did not allow it".into()),
            Power::Restart => "/r",
            Power::Off => "/s",
        };
        // By its full path, so that nothing else of that name is started.
        let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        run(&format!(r"{windows}\System32\shutdown.exe"), &[how, "/t", "0"])
            .map(drop)
            .map_err(|_| "The PC did not allow it".into())
    }

    pub fn battery() -> Option<Charge> {
        // SAFETY: a struct of plain numbers, filled in by the call.
        let status = unsafe {
            let mut status: SYSTEM_POWER_STATUS = std::mem::zeroed();
            (GetSystemPowerStatus(&mut status) != 0).then_some(status)?
        };
        // 128 stands for no battery, and 255 for not known.
        let known = status.BatteryFlag & 128 == 0 && status.BatteryLifePercent <= 100;
        known.then_some(Charge { percent: status.BatteryLifePercent, charging: status.ACLineStatus == 1 })
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod system {
    use super::*;

    pub fn powers() -> Vec<Power> {
        vec![Power::Sleep]
    }

    pub fn power(power: Power) -> Result<(), String> {
        match power {
            Power::Sleep => run("/usr/bin/pmset", &["sleepnow"]).map(drop),
            _ => Err("The PC did not allow it".into()),
        }
    }

    pub fn battery() -> Option<Charge> {
        None
    }
}
