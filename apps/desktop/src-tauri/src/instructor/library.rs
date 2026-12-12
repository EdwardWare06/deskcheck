//! The instructor's exams: `.deskcheck.toml` files in the app's data folder.
//!
//! The files are the source of truth, in the same format a person would write
//! by hand, so they can be exported, shared, kept in version control, or
//! edited in a text editor and imported again.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use deskcheck_exam_format::{
    Diagnostic, EditableExam, Exam, ExamFileError, ExamSettings, Language, SAMPLE_EXAM, Severity, languages,
    parse_exam_for_editing, to_toml,
};
use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime};
use ts_rs::TS;

const EXTENSION: &str = ".deskcheck.toml";

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct ExamSummary {
    pub id: String,
    pub title: String,
    pub course: Option<String>,
    pub question_count: u32,
    pub total_points: f64,
    pub duration_minutes: u32,
    #[ts(type = "number")]
    pub modified: u64,
    pub errors: u32,
    pub warnings: u32,
    /// Set when the file can't be read at all (not valid TOML, say).
    pub unreadable: Option<String>,
}

/// An exam opened for editing.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct ExamDocument {
    pub id: String,
    pub source: String,
    /// `None` when the file can't be parsed; only the source can be edited.
    pub exam: Option<Exam>,
    /// False when some question couldn't be read: editing the form would drop
    /// it, so only the source can be edited until it's fixed.
    pub complete: bool,
    pub diagnostics: Vec<Diagnostic>,
    pub file_error: Option<String>,
}

pub(crate) fn exams_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join("exams");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't create the exams folder: {e}"))?;
    Ok(dir)
}

/// Ids are file names, so they're limited to characters that are safe in
/// every file system and can't reach outside the folder.
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 80 && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

pub(crate) fn exam_path(dir: &Path, id: &str) -> Result<PathBuf, String> {
    if !valid_id(id) {
        return Err("That isn't a valid exam id.".into());
    }
    Ok(dir.join(format!("{id}{EXTENSION}")))
}

fn slug(title: &str) -> String {
    let mut out = String::new();
    for c in title.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
        if out.len() >= 48 {
            break;
        }
    }
    let out = out.trim_end_matches('-').to_owned();
    if out.is_empty() { "exam".into() } else { out }
}

fn unused_id(dir: &Path, title: &str) -> String {
    let base = slug(title);
    let mut id = base.clone();
    let mut n = 2;
    while dir.join(format!("{id}{EXTENSION}")).exists() {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

/// Write via a temporary file, so a crash mid-write never leaves half a file.
fn write_atomic(path: &Path, contents: &str) -> Result<(), String> {
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, contents).map_err(|e| format!("Couldn't save the exam: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("Couldn't save the exam: {e}"))
}

fn document(id: &str, source: String) -> ExamDocument {
    match parse_exam_for_editing(&source) {
        Ok(EditableExam { exam, diagnostics, complete }) => {
            ExamDocument { id: id.to_owned(), source, exam: Some(exam), complete, diagnostics, file_error: None }
        }
        Err(e) => ExamDocument {
            id: id.to_owned(),
            source,
            exam: None,
            complete: false,
            diagnostics: Vec::new(),
            file_error: Some(describe(&e)),
        },
    }
}

fn describe(e: &ExamFileError) -> String {
    match e {
        // toml's messages already point at the line and column.
        ExamFileError::Syntax(msg) => msg.clone(),
        other => other.to_string(),
    }
}

fn modified(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64)
}

fn summarize(id: String, path: &Path) -> ExamSummary {
    let mut summary = ExamSummary {
        title: id.clone(),
        id,
        course: None,
        question_count: 0,
        total_points: 0.0,
        duration_minutes: 0,
        modified: modified(path),
        errors: 0,
        warnings: 0,
        unreadable: None,
    };
    let source = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            summary.unreadable = Some(e.to_string());
            return summary;
        }
    };
    match parse_exam_for_editing(&source) {
        Ok(doc) => {
            summary.title = doc.exam.title.clone();
            summary.course = doc.exam.course.clone();
            summary.question_count = doc.exam.questions.len() as u32;
            summary.total_points = doc.exam.total_points();
            summary.duration_minutes = doc.exam.duration_minutes;
            summary.errors = doc.diagnostics.iter().filter(|d| d.severity == Severity::Error).count() as u32;
            summary.warnings = doc.diagnostics.len() as u32 - summary.errors;
        }
        Err(e) => summary.unreadable = Some(describe(&e)),
    }
    summary
}

/// The first time the library is opened it gets the sample exam, so there's
/// something to look at, preview and host right away.
fn seed_once(dir: &Path) -> Result<(), String> {
    let marker = dir.join(".seeded");
    if marker.exists() {
        return Ok(());
    }
    write_atomic(&dir.join(format!("practice-midterm{EXTENSION}")), SAMPLE_EXAM)?;
    std::fs::write(&marker, "").map_err(|e| e.to_string())
}

#[tauri::command]
pub fn library_list<R: Runtime>(app: AppHandle<R>) -> Result<Vec<ExamSummary>, String> {
    let dir = exams_dir(&app)?;
    seed_once(&dir)?;
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&dir).map_err(|e| e.to_string())?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(id) = name.strip_suffix(EXTENSION) else { continue };
        if valid_id(id) {
            out.push(summarize(id.to_owned(), &entry.path()));
        }
    }
    out.sort_by_key(|e| std::cmp::Reverse(e.modified));
    Ok(out)
}

#[tauri::command]
pub fn library_read<R: Runtime>(app: AppHandle<R>, id: String) -> Result<ExamDocument, String> {
    let path = exam_path(&exams_dir(&app)?, &id)?;
    let source = std::fs::read_to_string(&path).map_err(|e| format!("Couldn't open the exam: {e}"))?;
    Ok(document(&id, source))
}

/// Save from the form editor.
#[tauri::command]
pub fn library_save<R: Runtime>(app: AppHandle<R>, id: String, exam: Exam) -> Result<ExamDocument, String> {
    let path = exam_path(&exams_dir(&app)?, &id)?;
    let source = to_toml(&exam);
    write_atomic(&path, &source)?;
    Ok(document(&id, source))
}

/// Save from the source editor, exactly as typed (even if it has problems).
#[tauri::command]
pub fn library_save_source<R: Runtime>(app: AppHandle<R>, id: String, source: String) -> Result<ExamDocument, String> {
    let path = exam_path(&exams_dir(&app)?, &id)?;
    write_atomic(&path, &source)?;
    Ok(document(&id, source))
}

#[tauri::command]
pub fn library_create<R: Runtime>(app: AppHandle<R>, title: String) -> Result<String, String> {
    let dir = exams_dir(&app)?;
    let title = if title.trim().is_empty() { "Untitled exam".to_owned() } else { title.trim().to_owned() };
    let id = unused_id(&dir, &title);
    let exam = Exam {
        title,
        course: None,
        instructions: None,
        duration_minutes: 50,
        settings: ExamSettings::default(),
        pools: Vec::new(),
        questions: Vec::new(),
    };
    write_atomic(&dir.join(format!("{id}{EXTENSION}")), &to_toml(&exam))?;
    Ok(id)
}

#[tauri::command]
pub fn library_duplicate<R: Runtime>(app: AppHandle<R>, id: String) -> Result<String, String> {
    let dir = exams_dir(&app)?;
    let source = std::fs::read_to_string(exam_path(&dir, &id)?).map_err(|e| e.to_string())?;
    let (title, contents) = match parse_exam_for_editing(&source) {
        Ok(doc) if doc.complete => {
            let mut exam = doc.exam;
            exam.title = format!("{} (copy)", exam.title);
            (exam.title.clone(), to_toml(&exam))
        }
        // Keep a file that can't be fully read exactly as it is.
        _ => (format!("{id} copy"), source),
    };
    let new_id = unused_id(&dir, &title);
    write_atomic(&dir.join(format!("{new_id}{EXTENSION}")), &contents)?;
    Ok(new_id)
}

/// Deleted exams go to a `.trash` folder next to the library rather than
/// disappearing.
#[tauri::command]
pub fn library_delete<R: Runtime>(app: AppHandle<R>, id: String) -> Result<(), String> {
    let dir = exams_dir(&app)?;
    let path = exam_path(&dir, &id)?;
    let trash = dir.join(".trash");
    std::fs::create_dir_all(&trash).map_err(|e| e.to_string())?;
    let stamp = crate::integrity::now_ms();
    std::fs::rename(&path, trash.join(format!("{id}-{stamp}{EXTENSION}"))).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn library_import<R: Runtime>(app: AppHandle<R>, path: String) -> Result<String, String> {
    let source = std::fs::read_to_string(&path).map_err(|e| format!("Couldn't read that file: {e}"))?;
    // Anything that is TOML is accepted; problems are shown in the editor.
    let title = match parse_exam_for_editing(&source) {
        Ok(doc) => doc.exam.title,
        Err(ExamFileError::Syntax(msg)) => return Err(format!("That file isn't a Deskcheck exam: {msg}")),
        Err(e) => return Err(e.to_string()),
    };
    let dir = exams_dir(&app)?;
    let id = unused_id(&dir, &title);
    write_atomic(&dir.join(format!("{id}{EXTENSION}")), &source)?;
    Ok(id)
}

#[tauri::command]
pub fn library_export<R: Runtime>(app: AppHandle<R>, id: String, path: String) -> Result<(), String> {
    if !path.ends_with(".toml") {
        return Err("Exams are saved as .deskcheck.toml files.".into());
    }
    let from = exam_path(&exams_dir(&app)?, &id)?;
    std::fs::copy(from, &path).map(|_| ()).map_err(|e| format!("Couldn't export the exam: {e}"))
}

#[tauri::command]
pub fn exam_languages() -> Vec<Language> {
    languages().to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_are_safe_file_names() {
        assert_eq!(slug("CSC 132: Midterm #2"), "csc-132-midterm-2");
        assert_eq!(slug("  ../../etc  "), "etc");
        assert_eq!(slug("???"), "exam");
        assert!(valid_id(&slug("Ünïcode Exam")));
    }

    #[test]
    fn ids_cannot_leave_the_folder() {
        for bad in ["../x", "a/b", "a\\b", "", "UPPER", "x.toml"] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    #[test]
    fn new_ids_never_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(format!("quiz{EXTENSION}")), "").unwrap();
        assert_eq!(unused_id(dir.path(), "Quiz"), "quiz-2");
    }
}
