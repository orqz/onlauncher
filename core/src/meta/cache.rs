//! Answers from the web, kept on disk.
use super::*;
use crate::files::write_atomic;
use std::time::SystemTime;

pub(crate) fn cache_dir() -> PathBuf {
    data_dir().join("cache")
}

/// Marks a file as used, so [`prune`] keeps it longer.
pub(crate) fn touch(path: &Path) {
    let file = fs::File::options().append(true).open(path);
    // Only the order of removal depends on this.
    let _ = file.and_then(|file| file.set_modified(SystemTime::now()));
}

/// Deletes the files unused for longest until at most `limit` bytes are left.
pub(crate) fn prune(dir: &Path, limit: u64) {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
        .filter_map(|entry| {
            let about = entry.metadata().ok().filter(fs::Metadata::is_file)?;
            Some((about.modified().ok()?, about.len(), entry.path()))
        })
        .collect();
    files.sort();
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    for (_, size, path) in files {
        if total <= limit {
            break;
        }
        if fs::remove_file(path).is_ok() {
            total -= size;
        }
    }
}

/// [`cached`] for a plain web address.
pub(super) fn cached_json(
    name: &str,
    max_age: Duration,
    url: &str,
    usable: impl Fn(&Value) -> bool,
) -> Result<Value, String> {
    cached(name, max_age, || polite::fetch(url, JSON_LIMIT), usable)
}

pub(super) fn cached(
    name: &str,
    max_age: Duration,
    load: impl FnOnce() -> Result<Vec<u8>, String>,
    usable: impl Fn(&Value) -> bool,
) -> Result<Value, String> {
    keep(name, max_age, load, |bytes| serde_json::from_slice(bytes).ok().filter(|value| usable(value)))
}

/// [`cached_json`] for a large text, which takes longer than other answers.
pub(crate) fn cached_text(
    name: &str,
    max_age: Duration,
    url: &str,
    limit: u64,
    usable: impl Fn(&str) -> bool,
) -> Result<String, String> {
    const PATIENCE: Duration = Duration::from_secs(90);
    let load = || receive(agent().get(url).config().timeout_global(Some(PATIENCE)).build().call(), limit);
    keep(name, max_age, load, |bytes| std::str::from_utf8(bytes).ok().filter(|text| usable(text)).map(str::to_owned))
}

/// Serves `name` from the cache while fresh, else refreshes it with `load`.
/// A stale copy is better than an error. Only answers that `read` can use are stored.
fn keep<T>(
    name: &str,
    max_age: Duration,
    load: impl FnOnce() -> Result<Vec<u8>, String>,
    read: impl Fn(&[u8]) -> Option<T>,
) -> Result<T, String> {
    let path = cache_dir().join(name);
    let saved = || read(&fs::read(&path).ok()?);
    if is_fresh(&path, max_age)
        && let Some(answer) = saved()
    {
        return Ok(answer);
    }
    let refreshed = load().and_then(|bytes| {
        let answer = read(&bytes).ok_or("The service has no information on this.")?;
        // A full disk should not hide a good answer.
        let _ = write_atomic(&path, &bytes);
        Ok(answer)
    });
    refreshed.or_else(|error| saved().ok_or(error))
}

/// When a cached answer came in, in Unix seconds.
pub(super) fn saved_at(name: &str) -> Option<u64> {
    let time = fs::metadata(cache_dir().join(name)).and_then(|about| about.modified()).ok()?;
    Some(time.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs())
}

pub(super) fn is_fresh(path: &Path, max_age: Duration) -> bool {
    let modified = fs::metadata(path).and_then(|m| m.modified());
    modified.is_ok_and(|time| time.elapsed().is_ok_and(|age| age < max_age))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pruning_removes_the_oldest_first() {
        let dir = crate::testing::TempDir::new("prune");
        let paths = ["new", "old", "used"].map(|name| dir.0.join(name));
        for (path, age) in paths.iter().zip([10, 30, 60]) {
            fs::write(path, [0; 100]).unwrap();
            let file = fs::File::options().append(true).open(path).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(age)).unwrap();
        }
        touch(&paths[2]);
        prune(&dir.0, 200);
        assert_eq!(paths.map(|path| path.exists()), [true, false, true]);
    }
}
