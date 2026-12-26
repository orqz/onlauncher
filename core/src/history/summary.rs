//! What to say when a game closes.
use super::{Date, History, Period, PlaySession};

#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    /// Of the session that just ended.
    pub seconds: u64,
    /// Through onlauncher, this session included.
    pub total: u64,
    /// Of this game since Monday.
    pub week: u64,
    pub sessions: usize,
    /// Longer than every session before it, of which there are at least two.
    pub longest: bool,
    /// Whole days since the session before.
    pub away: Option<u64>,
}

impl History {
    /// About the last session of a game. None if it was never played through onlauncher.
    pub fn summary(&self, id: &str, today: Date) -> Option<Summary> {
        let sessions = self.sessions(id);
        let (last, before) = sessions.split_first()?;
        let seconds = last.seconds();
        let longest = before.iter().map(|session| session.seconds()).max();
        let week = self.most_played(today.start_of(Period::Week), today);
        Some(Summary {
            seconds,
            total: self.seconds(id),
            week: week.iter().find(|total| total.id == id).map_or(0, |total| total.seconds),
            sessions: sessions.len(),
            longest: before.len() >= 2 && longest.is_some_and(|longest| seconds > longest),
            away: before.first().map(|session| last.start().saturating_sub(PlaySession::end(session)) / (24 * 60 * 60)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::Part;

    #[test]
    fn sums_up_the_last_session() {
        const DAY: u64 = 24 * 60 * 60;
        // The first of January 2026, a Thursday, at noon.
        let noon = 1_767_268_800;
        let session = |id: &str, day: u64, seconds| PlaySession {
            id: id.into(),
            title: String::new(),
            parts: vec![Part { start: noon + day * DAY, seconds }],
        };
        let all = [session("a", 0, 600), session("a", 1, 60), session("b", 2, 9000), session("a", 5, 900)];
        let history = History::of(all);
        let today = Date { year: 2026, month: 1, day: 6 };
        let summary = history.summary("a", today).unwrap();
        assert_eq!(
            summary,
            Summary { seconds: 900, total: 1560, week: 900, sessions: 3, longest: true, away: Some(3) }
        );
        let other = history.summary("b", today).unwrap();
        assert_eq!((other.longest, other.away), (false, None));
        assert_eq!(history.summary("c", today), None);
    }
}
