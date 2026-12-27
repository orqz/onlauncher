//! The programs that are running right now.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Process {
    pub pid: u32,
    pub parent: u32,
    /// Process group on Linux, 0 elsewhere.
    pub group: u32,
    /// Only good for comparing. Tells programs apart that got the same number.
    pub started: u64,
    /// The program, then its arguments. A program may write anything here.
    pub command: Vec<String>,
    /// The file that really runs, if that can be known.
    pub file: String,
}

pub use system::List;

#[cfg(target_os = "linux")]
mod system {
    use super::Process;

    #[derive(Default)]
    pub struct List {}

    impl List {
        pub fn read(&mut self) -> Vec<Process> {
            let numbers = std::fs::read_dir("/proc")
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|entry| entry.file_name().to_str()?.parse().ok());
            numbers
                .filter_map(|pid| {
                    let stat = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
                    let process = parse(pid, &String::from_utf8_lossy(&stat))?;
                    Some(Process { command: command(pid), file: file(pid), ..process })
                })
                .collect()
        }

        pub fn is_running(&mut self, pid: u32, started: u64) -> bool {
            self.started(pid) == Some(started)
        }

        pub fn started(&mut self, pid: u32) -> Option<u64> {
            let stat = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
            Some(parse(pid, &String::from_utf8_lossy(&stat))?.started)
        }
    }

    fn command(pid: u32) -> Vec<String> {
        let raw = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
        raw.split(|b| *b == 0).filter(|p| !p.is_empty()).map(|p| String::from_utf8_lossy(p).into_owned()).collect()
    }

    fn file(pid: u32) -> String {
        std::fs::read_link(format!("/proc/{pid}/exe"))
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// None for programs that have ended but were not collected yet.
    pub fn parse(pid: u32, stat: &str) -> Option<Process> {
        // The name in brackets can hold anything, brackets and spaces included.
        let (_, fields) = stat.rsplit_once(')')?;
        let fields: Vec<_> = fields.split_whitespace().collect();
        let number = |at: usize| fields.get(at)?.parse::<u64>().ok();
        if matches!(*fields.first()?, "Z" | "X") {
            return None;
        }
        Some(Process {
            pid,
            parent: number(1)? as u32,
            group: number(2)? as u32,
            started: number(19)?,
            command: Vec::new(),
            file: String::new(),
        })
    }
}

#[cfg(not(target_os = "linux"))]
mod system {
    use super::Process;
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

    #[derive(Default)]
    pub struct List(System);

    impl List {
        pub fn read(&mut self) -> Vec<Process> {
            let kind = ProcessRefreshKind::nothing()
                .with_exe(UpdateKind::OnlyIfNotSet)
                .with_cmd(UpdateKind::OnlyIfNotSet)
                .without_tasks();
            self.0.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
            self.0
                .processes()
                .values()
                .map(|p| {
                    let program = p.exe().map(|exe| exe.to_string_lossy().into_owned());
                    let args = p.cmd().iter().map(|arg| arg.to_string_lossy().into_owned());
                    let skip = program.is_some() as usize;
                    Process {
                        pid: p.pid().as_u32(),
                        parent: p.parent().map_or(0, |parent| parent.as_u32()),
                        group: 0,
                        started: p.start_time(),
                        file: program.clone().unwrap_or_default(),
                        command: program.into_iter().chain(args.skip(skip)).collect(),
                    }
                })
                .collect()
        }

        pub fn is_running(&mut self, pid: u32, started: u64) -> bool {
            self.started(pid) == Some(started)
        }

        pub fn started(&mut self, pid: u32) -> Option<u64> {
            let pid = Pid::from_u32(pid);
            let kind = ProcessRefreshKind::nothing().without_tasks();
            self.0.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, kind);
            Some(self.0.process(pid)?.start_time())
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::{List, system::parse};

    #[test]
    fn reads_odd_names() {
        let stat = "42 (a) b (c) S 7 40 40 0 -1 4194560 1 0 0 0 0 0 0 0 20 0 1 0 98765 1 1";
        let process = parse(42, stat).unwrap();
        assert_eq!((process.pid, process.parent, process.group, process.started), (42, 7, 40, 98765));
        assert!(parse(42, &stat.replace(" S ", " Z ")).is_none());
        assert!(parse(42, "42 (cut").is_none());
    }

    #[test]
    fn finds_itself_twice() {
        let mut list = List::default();
        for _ in 0..2 {
            let me = list.read().into_iter().find(|p| p.pid == std::process::id()).unwrap();
            assert!(!me.command.is_empty() && me.started > 0);
            assert!(list.is_running(me.pid, me.started) && !list.is_running(me.pid, me.started + 1));
        }
    }
}
