//! Durable session storage (SQLite).
//!
//! The journal is the source of truth: every entry a student sends is stored
//! before it is acknowledged, so an ack means "this is on disk". Student
//! records and session timing are small JSON documents rewritten on change.
//! On restart the session is rebuilt from these tables.

use std::path::Path;

use deskcheck_exam_format::Exam;
use deskcheck_protocol::JournalEntry;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Serialize, de::DeserializeOwned};

use crate::types::{ChatMessage, TimelineEntry};

pub struct Store {
    db: Connection,
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("stored data is corrupt: {0}")]
    Corrupt(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, StoreError>;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS students (
    key  TEXT PRIMARY KEY,
    data TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS journal (
    student  TEXT    NOT NULL,
    seq      INTEGER NOT NULL,
    received INTEGER NOT NULL,
    entry    TEXT    NOT NULL,
    PRIMARY KEY (student, seq)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS timeline (
    id      INTEGER PRIMARY KEY,
    student TEXT    NOT NULL,
    at      INTEGER NOT NULL,
    entry   TEXT    NOT NULL
);
CREATE INDEX IF NOT EXISTS timeline_student ON timeline (student, at);
CREATE TABLE IF NOT EXISTS messages (
    id      INTEGER PRIMARY KEY,
    student TEXT,
    message TEXT NOT NULL
);
";

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path)?;
        // WAL keeps writers from blocking readers; NORMAL is durable across
        // application crashes, which is the failure we care about.
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        db.pragma_update(None, "foreign_keys", "ON")?;
        db.execute_batch(SCHEMA)?;
        Ok(Self { db })
    }

    #[cfg(test)]
    pub fn in_memory() -> Result<Self> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(SCHEMA)?;
        Ok(Self { db })
    }

    pub fn put_meta<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        self.db.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, serde_json::to_string(value)?],
        )?;
        Ok(())
    }

    pub fn get_meta<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let raw: Option<String> =
            self.db.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional()?;
        Ok(raw.map(|s| serde_json::from_str(&s)).transpose()?)
    }

    pub fn put_exam(&self, exam: &Exam) -> Result<()> {
        self.put_meta("exam", exam)
    }

    pub fn put_student<T: Serialize>(&self, key: &str, data: &T) -> Result<()> {
        self.db.execute(
            "INSERT INTO students (key, data) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET data = excluded.data",
            params![key, serde_json::to_string(data)?],
        )?;
        Ok(())
    }

    pub fn students<T: DeserializeOwned>(&self) -> Result<Vec<T>> {
        let mut stmt = self.db.prepare("SELECT data FROM students")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(serde_json::from_str(&row?)?);
        }
        Ok(out)
    }

    /// Store journal entries in one transaction. Entries already present are
    /// ignored, so a resend after a lost ack is harmless.
    pub fn append_journal(&mut self, student: &str, received: u64, entries: &[JournalEntry]) -> Result<()> {
        let tx = self.db.transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT OR IGNORE INTO journal (student, seq, received, entry) VALUES (?1, ?2, ?3, ?4)",
            )?;
            for e in entries {
                stmt.execute(params![student, e.seq as i64, received as i64, serde_json::to_string(e)?])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn journal(&self, student: &str) -> Result<Vec<JournalEntry>> {
        let mut stmt = self.db.prepare("SELECT entry FROM journal WHERE student = ?1 ORDER BY seq")?;
        let rows = stmt.query_map([student], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(serde_json::from_str(&row?)?);
        }
        Ok(out)
    }

    pub fn add_timeline(&self, student: &str, entry: &TimelineEntry) -> Result<()> {
        self.db.execute(
            "INSERT INTO timeline (student, at, entry) VALUES (?1, ?2, ?3)",
            params![student, entry.at as i64, serde_json::to_string(entry)?],
        )?;
        Ok(())
    }

    pub fn timeline(&self, student: &str) -> Result<Vec<TimelineEntry>> {
        let mut stmt = self.db.prepare("SELECT entry FROM timeline WHERE student = ?1 ORDER BY at, id")?;
        let rows = stmt.query_map([student], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(serde_json::from_str(&row?)?);
        }
        Ok(out)
    }

    /// `student` is `None` for class-wide announcements.
    pub fn add_message(&self, student: Option<&str>, message: &ChatMessage) -> Result<()> {
        self.db.execute(
            "INSERT INTO messages (student, message) VALUES (?1, ?2)",
            params![student, serde_json::to_string(message)?],
        )?;
        Ok(())
    }

    pub fn messages(&self, student: Option<&str>) -> Result<Vec<ChatMessage>> {
        let mut stmt = self.db.prepare("SELECT message FROM messages WHERE student IS ?1 ORDER BY id")?;
        let rows = stmt.query_map([student], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(serde_json::from_str(&row?)?);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskcheck_protocol::JournalBody;

    fn entry(seq: u64) -> JournalEntry {
        JournalEntry { seq, at: seq * 10, body: JournalBody::Navigate { question_id: format!("q{seq}") } }
    }

    #[test]
    fn journal_append_is_idempotent() {
        let mut s = Store::in_memory().unwrap();
        s.append_journal("a", 1, &[entry(1), entry(2)]).unwrap();
        s.append_journal("a", 2, &[entry(2), entry(3)]).unwrap();
        s.append_journal("b", 2, &[entry(1)]).unwrap();
        let seqs: Vec<u64> = s.journal("a").unwrap().iter().map(|e| e.seq).collect();
        assert_eq!(seqs, [1, 2, 3]);
        assert_eq!(s.journal("b").unwrap().len(), 1);
    }

    #[test]
    fn meta_round_trip_and_overwrite() {
        let s = Store::in_memory().unwrap();
        assert_eq!(s.get_meta::<u32>("x").unwrap(), None);
        s.put_meta("x", &1u32).unwrap();
        s.put_meta("x", &2u32).unwrap();
        assert_eq!(s.get_meta::<u32>("x").unwrap(), Some(2));
    }

    #[test]
    fn messages_are_scoped_by_student() {
        let s = Store::in_memory().unwrap();
        let m = |t: &str| ChatMessage { at: 1, from_student: false, text: t.into() };
        s.add_message(None, &m("everyone")).unwrap();
        s.add_message(Some("a"), &m("just a")).unwrap();
        assert_eq!(s.messages(None).unwrap()[0].text, "everyone");
        assert_eq!(s.messages(Some("a")).unwrap()[0].text, "just a");
        assert!(s.messages(Some("b")).unwrap().is_empty());
    }
}
