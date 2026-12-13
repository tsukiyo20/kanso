//! Local, daily counters rather than a log of individual page turns.
use super::{BookId, Result, Store, database};
use rusqlite::params;

#[derive(Default, Debug, PartialEq, Eq)]
pub struct ReadingStats {
    pub books: i64,
    pub days: i64,
    pub sessions: i64,
    pub minutes: i64,
    pub finished: i64,
}

impl Store {
    /// Elapsed time between interactions, ignoring long idle periods.
    pub fn record_activity(
        &self,
        id: &BookId,
        at: i64,
        elapsed_ms: i64,
        started: bool,
        finished: bool,
    ) -> Result<()> {
        let active = if (0..=300_000).contains(&elapsed_ms) {
            elapsed_ms
        } else {
            0
        };
        self.connection()?
            .execute(
                "INSERT INTO reading_days(book_id,day,active_ms,sessions,finished)
             VALUES(?1,date(?2/1000,'unixepoch','localtime'),?3,?4,?5)
             ON CONFLICT(book_id,day) DO UPDATE SET active_ms=active_ms+excluded.active_ms,
             sessions=sessions+excluded.sessions,finished=max(finished,excluded.finished)",
                params![id.as_str(), at, active, started, finished],
            )
            .map_err(database)?;
        Ok(())
    }

    /// Distinct active days per local calendar month. Two books on one day count once.
    pub fn monthly_days(&self, now: i64) -> Result<[u8; 12]> {
        let conn = self.connection()?;
        let mut statement=conn.prepare("SELECT cast(substr(day,6,2) as integer),count(distinct day)
            FROM reading_days WHERE substr(day,1,4)=strftime('%Y',?1/1000,'unixepoch','localtime') GROUP BY 1").map_err(database)?;
        let rows = statement
            .query_map([now], |row| {
                Ok((row.get::<_, u8>(0)?, row.get::<_, u8>(1)?))
            })
            .map_err(database)?;
        let mut days = [0; 12];
        for row in rows {
            let (month, n) = row.map_err(database)?;
            if (1..=12).contains(&month) {
                days[usize::from(month - 1)] = n;
            }
        }
        Ok(days)
    }

    /// All years for one book, or the current local year for the shelf.
    pub fn reading_stats(&self, book: Option<&BookId>, now: i64) -> Result<ReadingStats> {
        self.connection()?.query_row(
            "SELECT count(distinct book_id),count(distinct day),coalesce(sum(sessions),0),
                    coalesce(sum(active_ms),0)/60000,count(distinct case when finished then book_id end)
             FROM reading_days WHERE (?1 IS NOT NULL AND book_id=?1)
             OR (?1 IS NULL AND substr(day,1,4)=strftime('%Y',?2/1000,'unixepoch','localtime'))",
             params![book.map(BookId::as_str),now],|r|Ok(ReadingStats{books:r.get(0)?,days:r.get(1)?,sessions:r.get(2)?,minutes:r.get(3)?,finished:r.get(4)?})).map_err(database)
    }
}
