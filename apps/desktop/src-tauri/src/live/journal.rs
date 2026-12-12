//! The student's copy of their work, on disk.
//!
//! Every answer, edit and integrity event is written here before it is sent,
//! and stays until the host acknowledges it. If the Wi-Fi drops, the app
//! crashes or the laptop restarts, nothing typed is lost: relaunching resumes
//! the session and resends whatever the host is missing.

use std::path::Path;

use deskcheck_protocol::{JournalBody, JournalEntry};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

/// The session the student is in, so a relaunch can rejoin it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedSession {
    pub code: String,
    pub name: String,
    pub student_id: String,
    /// Last address the host was reached at.
    pub address: Option<String>,
    /// A relay the student typed, kept for rejoining after a restart.
    #[serde(default)]
    pub relay: Option<String>,
    pub token: Option<String>,
    pub exam_title: Option<String>,
    /// The exam had started when we last heard from the host.
    pub started: bool,
    pub acked: u64,
}

pub struct LocalJournal {
    db: Connection,
}

impl LocalJournal {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let db = Connection::open(path)?;
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             CREATE TABLE IF NOT EXISTS session (id INTEGER PRIMARY KEY CHECK (id = 1), data TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS journal (seq INTEGER PRIMARY KEY, entry TEXT NOT NULL);",
        )?;
        Ok(Self { db })
    }

    #[cfg(test)]
    pub fn in_memory() -> rusqlite::Result<Self> {
        Self::open(Path::new(":memory:"))
    }

    pub fn session(&self) -> rusqlite::Result<Option<SavedSession>> {
        let data: Option<String> =
            self.db.query_row("SELECT data FROM session WHERE id = 1", [], |r| r.get(0)).optional()?;
        Ok(data.and_then(|d| serde_json::from_str(&d).ok()))
    }

    pub fn save_session(&self, session: &SavedSession) -> rusqlite::Result<()> {
        let data = serde_json::to_string(session).expect("session serializes");
        self.db.execute("INSERT OR REPLACE INTO session (id, data) VALUES (1, ?1)", params![data])?;
        Ok(())
    }

    /// Forget the session and everything in the journal.
    pub fn clear(&self) -> rusqlite::Result<()> {
        self.db.execute_batch("DELETE FROM session; DELETE FROM journal;")
    }

    pub fn last_seq(&self) -> rusqlite::Result<u64> {
        let seq: Option<i64> = self.db.query_row("SELECT MAX(seq) FROM journal", [], |r| r.get(0))?;
        Ok(seq.unwrap_or(0) as u64)
    }

    /// Store new entries with consecutive seqs, atomically.
    pub fn append(&mut self, first_seq: u64, at: u64, bodies: Vec<JournalBody>) -> rusqlite::Result<Vec<JournalEntry>> {
        let tx = self.db.transaction()?;
        let mut entries = Vec::with_capacity(bodies.len());
        {
            let mut stmt = tx.prepare("INSERT INTO journal (seq, entry) VALUES (?1, ?2)")?;
            for (i, body) in bodies.into_iter().enumerate() {
                let entry = JournalEntry { seq: first_seq + i as u64, at, body };
                stmt.execute(params![entry.seq as i64, serde_json::to_string(&entry).expect("entry serializes")])?;
                entries.push(entry);
            }
        }
        tx.commit()?;
        Ok(entries)
    }

    /// Entries the host hasn't acknowledged, in order.
    pub fn pending(&self) -> rusqlite::Result<Vec<JournalEntry>> {
        let mut stmt = self.db.prepare("SELECT entry FROM journal ORDER BY seq")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            if let Ok(entry) = serde_json::from_str(&row?) {
                out.push(entry);
            }
        }
        Ok(out)
    }

    pub fn pending_count(&self) -> rusqlite::Result<u32> {
        self.db.query_row("SELECT COUNT(*) FROM journal", [], |r| r.get(0))
    }

    /// The host has everything through `seq`.
    pub fn ack(&self, seq: u64) -> rusqlite::Result<()> {
        self.db.execute("DELETE FROM journal WHERE seq <= ?1", params![seq as i64])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use deskcheck_exam_format::Answer;

    use super::*;

    fn answer(text: &str) -> JournalBody {
        JournalBody::Answer { question_id: "q".into(), answer: Answer::Text { text: text.into() } }
    }

    #[test]
    fn entries_stay_until_acknowledged() {
        let mut j = LocalJournal::in_memory().unwrap();
        j.append(1, 0, vec![answer("a"), answer("b")]).unwrap();
        j.append(3, 0, vec![answer("c")]).unwrap();
        assert_eq!(j.last_seq().unwrap(), 3);
        j.ack(2).unwrap();
        let pending: Vec<u64> = j.pending().unwrap().iter().map(|e| e.seq).collect();
        assert_eq!(pending, vec![3]);
        assert_eq!(j.pending_count().unwrap(), 1);
    }

    #[test]
    fn session_round_trips_and_clears() {
        let j = LocalJournal::in_memory().unwrap();
        assert!(j.session().unwrap().is_none());
        let s = SavedSession {
            code: "K7M4QX".into(),
            name: "Ada".into(),
            student_id: "a1".into(),
            address: Some("10.0.0.5:47820".into()),
            relay: None,
            token: Some("t".into()),
            exam_title: None,
            started: true,
            acked: 4,
        };
        j.save_session(&s).unwrap();
        assert_eq!(j.session().unwrap().unwrap().acked, 4);
        j.clear().unwrap();
        assert!(j.session().unwrap().is_none());
    }
}
