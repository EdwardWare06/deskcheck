//! Extra time the instructor has set up for particular students, kept on this
//! computer and given automatically whenever one of them joins an exam.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};
use ts_rs::TS;

const FILE: &str = "accommodations.json";
const MAX_MINUTES: u32 = 24 * 60;
const MAX_PERCENT: u32 = 400;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Accommodation {
    pub student_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub name: Option<String>,
    pub extra: ExtraTime,
    /// For the instructor only, e.g. "Letter from the disability office, fall 2026".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum ExtraTime {
    Minutes { minutes: u32 },
    /// A share of the exam's length: 50 is time-and-a-half.
    Percent { percent: u32 },
}

impl ExtraTime {
    /// Extra minutes on an exam of `duration` minutes, rounded up.
    pub fn minutes(self, duration: u32) -> u32 {
        match self {
            Self::Minutes { minutes } => minutes,
            Self::Percent { percent } => (u64::from(duration) * u64::from(percent)).div_ceil(100) as u32,
        }
    }
}

fn path<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join(FILE))
}

pub fn load<R: Runtime>(app: &AppHandle<R>) -> Result<Vec<Accommodation>, String> {
    match std::fs::read_to_string(path(app)?) {
        Ok(json) => serde_json::from_str(&json).map_err(|e| format!("The saved accommodations can't be read: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.to_string()),
    }
}

/// Student ID → extra minutes, for an exam of `duration` minutes.
pub fn minutes_by_id(list: &[Accommodation], duration: u32) -> HashMap<String, u32> {
    list.iter()
        .map(|a| (a.student_id.trim().to_owned(), a.extra.minutes(duration)))
        .filter(|(id, m)| !id.is_empty() && *m > 0)
        .collect()
}

/// Trim, drop empty rows, cap values, and keep the last entry per student ID.
fn clean(list: Vec<Accommodation>) -> Result<Vec<Accommodation>, String> {
    let mut out: Vec<Accommodation> = Vec::new();
    for mut a in list {
        a.student_id = a.student_id.trim().to_owned();
        if a.student_id.is_empty() {
            continue;
        }
        a.name = a.name.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
        a.note = a.note.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
        match a.extra {
            ExtraTime::Minutes { minutes } if minutes > MAX_MINUTES => {
                return Err(format!("{}: extra time can be at most {MAX_MINUTES} minutes.", a.student_id));
            }
            ExtraTime::Percent { percent } if percent > MAX_PERCENT => {
                return Err(format!("{}: extra time can be at most {MAX_PERCENT}%.", a.student_id));
            }
            _ => {}
        }
        let key = a.student_id.to_lowercase();
        out.retain(|b| b.student_id.to_lowercase() != key);
        out.push(a);
    }
    Ok(out)
}

#[tauri::command]
pub fn accommodations_get<R: Runtime>(app: AppHandle<R>) -> Result<Vec<Accommodation>, String> {
    load(&app)
}

#[tauri::command]
pub fn accommodations_set<R: Runtime>(app: AppHandle<R>, list: Vec<Accommodation>) -> Result<Vec<Accommodation>, String> {
    let list = clean(list)?;
    let path = path(&app)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(&list).expect("serializes")).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acc(id: &str, extra: ExtraTime) -> Accommodation {
        Accommodation { student_id: id.into(), name: None, extra, note: None }
    }

    #[test]
    fn percent_rounds_up() {
        assert_eq!(ExtraTime::Percent { percent: 50 }.minutes(75), 38);
        assert_eq!(ExtraTime::Percent { percent: 100 }.minutes(50), 50);
        assert_eq!(ExtraTime::Minutes { minutes: 20 }.minutes(50), 20);
    }

    #[test]
    fn clean_keeps_the_last_entry_per_id() {
        let list = clean(vec![
            acc(" A1 ", ExtraTime::Minutes { minutes: 10 }),
            acc("", ExtraTime::Minutes { minutes: 5 }),
            acc("a1", ExtraTime::Percent { percent: 50 }),
        ])
        .unwrap();
        assert_eq!(list, vec![acc("a1", ExtraTime::Percent { percent: 50 })]);
        assert!(clean(vec![acc("b", ExtraTime::Percent { percent: 900 })]).is_err());
    }

    #[test]
    fn minutes_by_id_skips_zero() {
        let m = minutes_by_id(
            &[acc("a", ExtraTime::Minutes { minutes: 0 }), acc("b", ExtraTime::Percent { percent: 50 })],
            60,
        );
        assert_eq!(m.len(), 1);
        assert_eq!(m["b"], 30);
    }
}
