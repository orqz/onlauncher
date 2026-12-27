//! The databases of other launchers, which are only ever read.
use rusqlite::{Connection, OpenFlags, Row, types::FromSql};
use std::path::Path;

pub(super) fn open(path: &Path) -> rusqlite::Result<Connection> {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
}

/// None if the column is missing, empty or of another kind.
pub(super) fn column<T: FromSql>(row: &Row, name: &str) -> Option<T> {
    row.get::<_, Option<T>>(name).ok().flatten()
}
