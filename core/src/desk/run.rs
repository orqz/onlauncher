//! Runs a small system program and reads its answer, without ever waiting for long.
use std::{
    io::Read,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const PATIENCE: Duration = Duration::from_secs(4);
const MOST: u64 = 2 << 20;

pub fn run(program: &str, arguments: &[&str]) -> Result<Vec<u8>, String> {
    let mut child = Command::new(program)
        .args(arguments)
        // Some programs translate even what other programs read.
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| format!("{program} is not on this PC"))?;
    let out = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut answer = vec![];
        let _ = out.map(|out| out.take(MOST).read_to_end(&mut answer));
        answer
    });
    let start = Instant::now();
    let done = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if start.elapsed() < PATIENCE => std::thread::sleep(Duration::from_millis(4)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let answer = reader.join().unwrap_or_default();
    if done { Ok(answer) } else { Err(format!("{program} did not do it")) }
}
