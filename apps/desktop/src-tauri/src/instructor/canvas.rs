//! Canvas LMS: rosters in, grades out.
//!
//! The instructor pastes a personal access token once. It lives in the OS
//! keychain (a private file on Linux) and never goes back to the web view; the
//! app data folder only remembers which Canvas it belongs to. Every request
//! goes through [`CanvasClient`], which takes the address and token directly so
//! the tests can point it at a local mock server.

use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::{Method, StatusCode, Url};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, Runtime};
use ts_rs::TS;

use crate::integrity::now_ms;

const CONFIG_FILE: &str = "canvas.json";
const LINK_FILE: &str = "canvas.json";
#[cfg_attr(any(target_os = "macos", target_os = "windows"), allow(dead_code))]
const TOKEN_FILE: &str = "canvas-token";
#[cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]
const KEYRING_SERVICE: &str = "Deskcheck Canvas";

/// Canvas accepts at most a few hundred grades per request in practice.
const GRADE_BATCH: usize = 500;
/// A runaway `next` link shouldn't keep us paging forever.
const MAX_PAGES: usize = 200;
const PROGRESS_CAP: Duration = Duration::from_secs(120);

// The frontend recognizes these two messages and asks for a new token
// (apps/desktop/src/instructor/canvas/api.ts, tokenProblem). Change both together.
const TOKEN_REJECTED: &str = "Canvas didn't accept the access token. It may have expired: Canvas tokens can last 90 days at most. Make a new one under Account → Settings → New access token.";
const NOT_ALLOWED: &str = "Your Canvas account isn't allowed to do that in this course.";
const NOT_FOUND: &str = "Canvas couldn't find that course or assignment.";
const NOT_CONNECTED: &str = "Connect Deskcheck to Canvas first.";
const HIDE_FAILED: &str = "Deskcheck couldn't hide these grades, so Canvas may show these grades to students right away.";

/// Whether Deskcheck is connected to Canvas. Reading it makes no network call.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct CanvasStatus {
    /// Like `https://school.instructure.com`.
    pub base_url: Option<String>,
    /// A token is stored for `base_url`.
    pub connected: bool,
    /// The name Canvas gave when the token was checked.
    pub user_name: Option<String>,
}

/// A course the instructor teaches (or assists in).
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct CanvasCourse {
    pub id: String,
    pub name: String,
    pub course_code: Option<String>,
    pub term: Option<String>,
    /// When the term starts, or the course if its term has no dates.
    #[ts(type = "number | null")]
    pub term_start: Option<u64>,
    #[ts(type = "number | null")]
    pub term_end: Option<u64>,
    /// Running now (or with no dates at all to say otherwise).
    pub current: bool,
    pub students: Option<u32>,
}

/// A student enrolled in a course.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct CanvasStudent {
    pub id: String,
    pub name: String,
    /// "Last, First", for sorting.
    pub sortable_name: Option<String>,
    /// The school's own student id, if Canvas has it.
    pub sis_user_id: Option<String>,
    pub login_id: Option<String>,
    pub email: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct CanvasAssignment {
    pub id: String,
    pub name: String,
    pub points_possible: Option<f64>,
    pub published: bool,
}

/// One student's exam grade, by Canvas user id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CanvasGrade {
    pub user_id: String,
    pub points: f64,
    /// Sent as a submission comment the student sees once grades are posted.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub comment: Option<String>,
}

/// Where grades go: an assignment that exists, or one to create.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum CanvasTarget {
    Existing { id: String },
    New { name: String, points: f64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct CanvasExportResult {
    pub assignment_id: String,
    pub assignment_name: String,
    /// The assignment's page in Canvas.
    pub assignment_url: String,
    pub graded: u32,
    /// Canvas confirmed the grades stay hidden until the instructor posts them.
    pub hidden: bool,
    /// Something the instructor should know, though the grades were sent.
    pub warning: Option<String>,
}

/// The Canvas course a session belongs to, and where its grades went.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SessionCanvasLink {
    pub course_id: String,
    pub course_name: String,
    pub assignment_id: Option<String>,
    pub assignment_name: Option<String>,
    #[ts(type = "number | null")]
    pub exported_at: Option<u64>,
    /// Comments have been sent at least once, so sending again repeats them.
    pub comments_sent: bool,
}

/// What the app data folder remembers about the connection. Not the token.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct CanvasConfig {
    base_url: String,
    user_name: Option<String>,
}

// ---------------------------------------------------------------------------
// Canvas's JSON

/// Canvas ids are numbers in JSON, sometimes past what JavaScript can hold.
fn flexible_id<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    match Value::deserialize(d)? {
        Value::Number(n) => Ok(n.to_string()),
        Value::String(s) => Ok(s),
        other => Err(serde::de::Error::custom(format!("expected an id, got {other}"))),
    }
}

#[derive(Deserialize)]
struct RawUser {
    #[serde(deserialize_with = "flexible_id")]
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    short_name: Option<String>,
    #[serde(default)]
    sortable_name: Option<String>,
    #[serde(default)]
    sis_user_id: Option<String>,
    #[serde(default)]
    login_id: Option<String>,
    #[serde(default)]
    email: Option<String>,
}

#[derive(Deserialize)]
struct RawTerm {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    start_at: Option<String>,
    #[serde(default)]
    end_at: Option<String>,
}

#[derive(Deserialize)]
struct RawEnrollment {
    #[serde(default, rename = "type")]
    kind: Option<String>,
}

#[derive(Deserialize)]
struct RawCourse {
    #[serde(deserialize_with = "flexible_id")]
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    course_code: Option<String>,
    #[serde(default)]
    start_at: Option<String>,
    #[serde(default)]
    end_at: Option<String>,
    #[serde(default)]
    term: Option<RawTerm>,
    #[serde(default)]
    total_students: Option<u32>,
    #[serde(default)]
    enrollments: Vec<RawEnrollment>,
    #[serde(default)]
    access_restricted_by_date: bool,
}

#[derive(Deserialize)]
struct RawAssignment {
    #[serde(deserialize_with = "flexible_id")]
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    points_possible: Option<f64>,
    #[serde(default)]
    published: bool,
    #[serde(default)]
    created_at: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
}

#[derive(Deserialize)]
struct RawProgress {
    #[serde(deserialize_with = "flexible_id")]
    id: String,
    #[serde(default)]
    workflow_state: String,
    #[serde(default)]
    message: Option<String>,
}

// ---------------------------------------------------------------------------
// Small helpers

/// The origin of a Canvas address as typed by a person: `school.instructure.com/courses/1`
/// becomes `https://school.instructure.com`.
pub fn normalize_base_url(input: &str) -> Result<String, String> {
    const BAD: &str = "That doesn't look like a Canvas address. It's usually like https://school.instructure.com.";
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Enter your school's Canvas address.".into());
    }
    let with_scheme = if trimmed.contains("://") { trimmed.to_owned() } else { format!("https://{trimmed}") };
    let url = Url::parse(&with_scheme).map_err(|_| BAD.to_owned())?;
    let host = url.host_str().filter(|h| !h.is_empty()).ok_or_else(|| BAD.to_owned())?;
    match url.scheme() {
        "https" => {}
        "http" if matches!(host, "127.0.0.1" | "localhost" | "[::1]") => {}
        "http" => return Err("Deskcheck only connects to Canvas over https.".into()),
        _ => return Err(BAD.into()),
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(BAD.into());
    }
    Ok(url.origin().ascii_serialization())
}

/// Canvas wants ids in paths; anything else could reach a different endpoint.
fn check_id(id: &str) -> Result<&str, String> {
    if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) { Ok(id) } else { Err(NOT_FOUND.into()) }
}

/// Points as Canvas expects to read them: `8`, not `8.0`.
fn format_points(points: f64) -> String {
    let rounded = (points * 10_000.0).round() / 10_000.0;
    // `+ 0.0` turns -0 into 0.
    (rounded + 0.0).to_string()
}

/// Milliseconds since the epoch for an ISO 8601 time as Canvas writes them
/// (`2024-08-26T05:00:00Z`, sometimes with fractions or an offset).
fn parse_time(s: &str) -> Option<u64> {
    let s = s.trim();
    let (date, rest) = s.split_once('T').unwrap_or((s, "00:00:00Z"));
    let mut d = date.splitn(3, '-');
    let year: i64 = d.next()?.parse().ok()?;
    let month: i64 = d.next()?.parse().ok()?;
    let day: i64 = d.next()?.parse().ok()?;

    let (clock, offset_secs) = if let Some(c) = rest.strip_suffix('Z').or_else(|| rest.strip_suffix('z')) {
        (c, 0)
    } else if let Some(i) = rest.rfind(['+', '-']) {
        let (c, off) = rest.split_at(i);
        let sign = if off.starts_with('-') { -1 } else { 1 };
        let off = &off[1..];
        let (h, m) = off.split_once(':').unwrap_or((off.get(..2)?, off.get(2..).unwrap_or("0")));
        (c, sign * (h.parse::<i64>().ok()? * 3600 + m.parse::<i64>().ok()? * 60))
    } else {
        (rest, 0)
    };
    let mut t = clock.splitn(3, ':');
    let hour: i64 = t.next()?.parse().ok()?;
    let minute: i64 = t.next().unwrap_or("0").parse().ok()?;
    let sec_part = t.next().unwrap_or("0");
    let (whole, frac) = sec_part.split_once('.').unwrap_or((sec_part, ""));
    let second: i64 = whole.parse().ok()?;
    let millis: i64 = format!("{frac:0<3}").get(..3)?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    // Days from civil, after Howard Hinnant.
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;

    let secs = days * 86_400 + hour * 3600 + minute * 60 + second - offset_secs;
    u64::try_from(secs * 1000 + millis).ok()
}

/// The `rel="next"` URL from a `Link` header.
fn next_link(header: &str) -> Option<&str> {
    header.split(',').find_map(|part| {
        let (url, params) = part.split_once(';')?;
        let is_next = params.split(';').any(|p| {
            let p = p.trim().replace(' ', "");
            p == "rel=\"next\"" || p == "rel=next"
        });
        is_next.then(|| url.trim().trim_start_matches('<').trim_end_matches('>'))
    })
}

/// The first readable message in a Canvas error body.
fn canvas_message(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    fn first(v: &Value) -> Option<String> {
        match v {
            Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
            Value::Array(items) => items.iter().find_map(first),
            Value::Object(map) => map
                .get("message")
                .and_then(first)
                .or_else(|| map.values().find_map(first)),
            _ => None,
        }
    }
    v.get("errors").and_then(first).or_else(|| v.get("message").and_then(first))
}

fn is_rate_limited(status: StatusCode, body: &str) -> bool {
    status == StatusCode::FORBIDDEN && body.contains("Rate Limit Exceeded")
}

fn error_for(status: StatusCode, body: &str) -> String {
    match status {
        StatusCode::UNAUTHORIZED => TOKEN_REJECTED.into(),
        _ if is_rate_limited(status, body) || status == StatusCode::TOO_MANY_REQUESTS => {
            "Canvas is busy right now. Try again in a minute.".into()
        }
        StatusCode::FORBIDDEN => NOT_ALLOWED.into(),
        StatusCode::NOT_FOUND => NOT_FOUND.into(),
        _ => match canvas_message(body) {
            Some(m) => format!("Canvas said: {m}"),
            None if status.is_server_error() => {
                format!("Canvas had a problem (error {}). Try again in a moment.", status.as_u16())
            }
            None => format!("Canvas refused the request (error {}).", status.as_u16()),
        },
    }
}

fn course_is_current(start: Option<u64>, end: Option<u64>, now: u64) -> bool {
    start.is_none_or(|s| s <= now) && end.is_none_or(|e| now <= e)
}

/// Courses the user teaches or assists in, current ones first.
fn courses_from(raw: Vec<RawCourse>, now: u64) -> Vec<CanvasCourse> {
    let mut out: Vec<CanvasCourse> = raw
        .into_iter()
        .filter(|c| !c.access_restricted_by_date)
        .filter(|c| {
            c.enrollments.iter().any(|e| {
                let kind = e.kind.as_deref().unwrap_or("").to_ascii_lowercase();
                matches!(kind.as_str(), "teacher" | "ta" | "teacherenrollment" | "taenrollment")
            })
        })
        .filter_map(|c| {
            let name = c.name.filter(|n| !n.trim().is_empty())?;
            let term_start = c.term.as_ref().and_then(|t| t.start_at.as_deref()).and_then(parse_time);
            let term_end = c.term.as_ref().and_then(|t| t.end_at.as_deref()).and_then(parse_time);
            let (start, end) = if term_start.is_some() || term_end.is_some() {
                (term_start, term_end)
            } else {
                (c.start_at.as_deref().and_then(parse_time), c.end_at.as_deref().and_then(parse_time))
            };
            Some(CanvasCourse {
                id: c.id,
                name,
                course_code: c.course_code,
                term: c.term.and_then(|t| t.name),
                term_start: start,
                term_end: end,
                current: course_is_current(start, end, now),
                students: c.total_students,
            })
        })
        .collect();
    out.sort_by(|a, b| {
        b.current
            .cmp(&a.current)
            .then_with(|| b.term_start.cmp(&a.term_start))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

// ---------------------------------------------------------------------------
// HTTP

pub struct CanvasClient {
    base: Url,
    token: String,
    http: reqwest::Client,
}

impl CanvasClient {
    pub fn new(base_url: &str, token: &str) -> Result<Self, String> {
        let base = Url::parse(&normalize_base_url(base_url)?).map_err(|e| e.to_string())?;
        let token = token.trim();
        if token.is_empty() {
            return Err("Paste the access token you made in Canvas.".into());
        }
        // reqwest is built without a bundled TLS provider; the updater uses
        // ring too, and whichever runs first installs it. ring is deprecated
        // only for lacking post-quantum key exchange, which Canvas doesn't need.
        if rustls::crypto::CryptoProvider::get_default().is_none() {
            #[allow(deprecated)]
            let _ = rustls::crypto::ring::default_provider().install_default();
        }
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent(concat!("Deskcheck/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| format!("Deskcheck couldn't set up a connection: {e}"))?;
        Ok(Self { base, token: token.to_owned(), http })
    }

    pub fn base_url(&self) -> String {
        self.base.origin().ascii_serialization()
    }

    fn url(&self, path_and_query: &str) -> Result<Url, String> {
        self.base.join(path_and_query).map_err(|e| e.to_string())
    }

    fn host(&self) -> &str {
        self.base.host_str().unwrap_or("Canvas")
    }

    /// One request, retried when Canvas is rate limiting or briefly down.
    /// Returns the body and the `next` page link, if any.
    async fn send(&self, method: Method, url: Url, body: Option<&Value>) -> Result<(String, Option<String>), String> {
        // The token only ever goes to the Canvas the user connected.
        if url.origin() != self.base.origin() {
            return Err("Canvas sent Deskcheck to a different website, so it stopped.".into());
        }
        let mut attempt = 0;
        loop {
            let mut req = self.http.request(method.clone(), url.clone()).bearer_auth(&self.token);
            if let Some(b) = body {
                req = req.json(b);
            }
            let res = match req.send().await {
                Ok(res) => res,
                Err(e) if e.is_timeout() => return Err("Canvas took too long to answer. Try again in a moment.".into()),
                Err(_) => return Err(format!("Couldn't reach {}. Check the address and your connection.", self.host())),
            };
            let status = res.status();
            let link = res
                .headers()
                .get(reqwest::header::LINK)
                .and_then(|v| v.to_str().ok())
                .and_then(next_link)
                .map(str::to_owned);
            let text = res.text().await.unwrap_or_default();
            if status.is_success() {
                return Ok((text, link));
            }
            let retryable = is_rate_limited(status, &text)
                || status == StatusCode::TOO_MANY_REQUESTS
                || status.is_server_error();
            if retryable && attempt < 2 {
                attempt += 1;
                tokio::time::sleep(Duration::from_millis(500 * 3u64.pow(attempt - 1))).await;
                continue;
            }
            return Err(error_for(status, &text));
        }
    }

    fn parse<T: DeserializeOwned>(text: &str) -> Result<T, String> {
        serde_json::from_str(text).map_err(|_| "Canvas sent back something Deskcheck didn't understand.".to_owned())
    }

    async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        let (text, _) = self.send(Method::GET, self.url(path)?, None).await?;
        Self::parse(&text)
    }

    async fn post<T: DeserializeOwned>(&self, path: &str, body: &Value) -> Result<T, String> {
        let (text, _) = self.send(Method::POST, self.url(path)?, Some(body)).await?;
        Self::parse(&text)
    }

    /// Every page of a list.
    async fn get_all<T: DeserializeOwned>(&self, path: &str) -> Result<Vec<T>, String> {
        let mut out = Vec::new();
        let mut url = self.url(path)?;
        for _ in 0..MAX_PAGES {
            let (text, next) = self.send(Method::GET, url, None).await?;
            out.extend(Self::parse::<Vec<T>>(&text)?);
            match next {
                Some(n) => {
                    url = Url::parse(&n)
                        .map_err(|_| "Canvas sent back something Deskcheck didn't understand.".to_owned())?;
                    if url.origin() != self.base.origin() {
                        return Err("Canvas sent Deskcheck to a different website, so it stopped.".into());
                    }
                }
                None => return Ok(out),
            }
        }
        Ok(out)
    }

    /// The name of the token's owner, which also proves the token works.
    pub async fn user_name(&self) -> Result<Option<String>, String> {
        let me: RawUser = self.get("/api/v1/users/self").await?;
        Ok(me.name.or(me.short_name))
    }

    pub async fn courses(&self, now: u64) -> Result<Vec<CanvasCourse>, String> {
        let raw = self
            .get_all::<RawCourse>("/api/v1/courses?include[]=term&include[]=total_students&per_page=100")
            .await?;
        Ok(courses_from(raw, now))
    }

    pub async fn students(&self, course_id: &str) -> Result<Vec<CanvasStudent>, String> {
        let id = check_id(course_id)?;
        let raw = self
            .get_all::<RawUser>(&format!(
                "/api/v1/courses/{id}/users?enrollment_type[]=student&enrollment_state[]=active&include[]=email&per_page=100"
            ))
            .await?;
        let mut out: Vec<CanvasStudent> = raw
            .into_iter()
            .map(|u| CanvasStudent {
                name: u.name.clone().or_else(|| u.sortable_name.clone()).unwrap_or_else(|| u.id.clone()),
                id: u.id,
                sortable_name: u.sortable_name,
                sis_user_id: u.sis_user_id,
                login_id: u.login_id,
                email: u.email,
            })
            .collect();
        // Someone enrolled in two sections appears twice.
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out.dedup_by(|a, b| a.id == b.id);
        out.sort_by_key(|s| s.sortable_name.as_deref().unwrap_or(&s.name).to_lowercase());
        Ok(out)
    }

    pub async fn assignments(&self, course_id: &str) -> Result<Vec<CanvasAssignment>, String> {
        let id = check_id(course_id)?;
        let mut raw = self.get_all::<RawAssignment>(&format!("/api/v1/courses/{id}/assignments?per_page=100")).await?;
        raw.sort_by_key(|a| std::cmp::Reverse(a.created_at.as_deref().and_then(parse_time)));
        Ok(raw
            .into_iter()
            .map(|a| CanvasAssignment {
                name: a.name.unwrap_or_else(|| format!("Assignment {}", a.id)),
                id: a.id,
                points_possible: a.points_possible,
                published: a.published,
            })
            .collect())
    }

    /// Asks Canvas to keep this assignment's grades hidden until posted.
    /// `Ok(false)` when Canvas answered but didn't confirm it.
    async fn hide_grades(&self, assignment_id: &str) -> Result<bool, String> {
        let query = "mutation DeskcheckHideGrades($id: ID!) {
  setAssignmentPostPolicy(input: {assignmentId: $id, postManually: true}) {
    postPolicy { postManually }
    errors { attribute message }
  }
}";
        let res: Value = self.post("/api/graphql", &json!({ "query": query, "variables": { "id": assignment_id } })).await?;
        let payload = &res["data"]["setAssignmentPostPolicy"];
        let errors = res["errors"].as_array().is_some_and(|e| !e.is_empty())
            || payload["errors"].as_array().is_some_and(|e| !e.is_empty());
        Ok(!errors && payload["postPolicy"]["postManually"].as_bool() == Some(true))
    }

    /// Sends one batch of grades and waits for Canvas to finish saving them.
    async fn upload_batch(&self, course_id: &str, assignment_id: &str, grades: &[CanvasGrade]) -> Result<(), String> {
        let mut data = serde_json::Map::new();
        for g in grades {
            let mut entry = serde_json::Map::new();
            entry.insert("posted_grade".into(), Value::String(format_points(g.points)));
            if let Some(c) = g.comment.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
                entry.insert("text_comment".into(), Value::String(c.to_owned()));
            }
            data.insert(g.user_id.clone(), Value::Object(entry));
        }
        let progress: RawProgress = self
            .post(
                &format!("/api/v1/courses/{course_id}/assignments/{assignment_id}/submissions/update_grades"),
                &json!({ "grade_data": data }),
            )
            .await?;
        self.wait_for(progress).await
    }

    async fn wait_for(&self, mut progress: RawProgress) -> Result<(), String> {
        let started = std::time::Instant::now();
        let mut delay = Duration::from_millis(500);
        loop {
            match progress.workflow_state.as_str() {
                "completed" => return Ok(()),
                "failed" => {
                    return Err(match progress.message.filter(|m| !m.trim().is_empty()) {
                        Some(m) => format!("Canvas couldn't save the grades: {m}"),
                        None => "Canvas couldn't save the grades. Try again in a moment.".into(),
                    });
                }
                _ => {}
            }
            if started.elapsed() >= PROGRESS_CAP {
                return Err("Canvas is still saving the grades. Check the gradebook in a few minutes.".into());
            }
            tokio::time::sleep(delay).await;
            delay = (delay * 2).min(Duration::from_secs(2));
            let id = check_id(&progress.id).map_err(|_| "Canvas sent back something Deskcheck didn't understand.")?;
            progress = self.get(&format!("/api/v1/progress/{id}")).await?;
        }
    }

    pub async fn export(
        &self,
        course_id: &str,
        target: &CanvasTarget,
        grades: &[CanvasGrade],
        hide_grades: bool,
    ) -> Result<CanvasExportResult, String> {
        let course_id = check_id(course_id)?;
        if grades.is_empty() {
            return Err("There are no grades to send.".into());
        }
        for g in grades {
            check_id(&g.user_id).map_err(|_| "One of the students isn't linked to a Canvas account.".to_owned())?;
            if !g.points.is_finite() {
                return Err("One of the grades isn't a number.".into());
            }
        }

        let assignment: RawAssignment = match target {
            CanvasTarget::New { name, points } => {
                let name = name.trim();
                if name.is_empty() {
                    return Err("Give the new assignment a name.".into());
                }
                if !points.is_finite() || *points < 0.0 {
                    return Err("The assignment's points must be zero or more.".into());
                }
                // Canvas refuses grades on unpublished assignments.
                let body = json!({ "assignment": {
                    "name": name,
                    "points_possible": points,
                    "grading_type": "points",
                    "submission_types": ["on_paper"],
                    "published": true,
                }});
                self.post(&format!("/api/v1/courses/{course_id}/assignments"), &body).await?
            }
            CanvasTarget::Existing { id } => {
                let id = check_id(id)?;
                let a: RawAssignment = self.get(&format!("/api/v1/courses/{course_id}/assignments/{id}")).await?;
                if !a.published {
                    return Err("That assignment isn't published in Canvas, so it can't take grades. Publish it, then try again.".into());
                }
                a
            }
        };
        let assignment_id = check_id(&assignment.id)?.to_owned();

        // Before any grade exists, so none is ever visible.
        let (hidden, warning) = if hide_grades {
            match self.hide_grades(&assignment_id).await {
                Ok(true) => (true, None),
                Ok(false) | Err(_) => (false, Some(HIDE_FAILED.to_owned())),
            }
        } else {
            (false, None)
        };

        for batch in grades.chunks(GRADE_BATCH) {
            self.upload_batch(course_id, &assignment_id, batch).await?;
        }

        let assignment_url = assignment
            .html_url
            .filter(|u| Url::parse(u).is_ok_and(|u| u.origin() == self.base.origin()))
            .unwrap_or_else(|| format!("{}/courses/{course_id}/assignments/{assignment_id}", self.base_url()));
        Ok(CanvasExportResult {
            assignment_name: assignment.name.unwrap_or_else(|| format!("Assignment {assignment_id}")),
            assignment_id,
            assignment_url,
            graded: grades.len() as u32,
            hidden,
            warning,
        })
    }
}

// ---------------------------------------------------------------------------
// Storage

fn app_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn write_atomic(path: &Path, contents: &str) -> Result<(), String> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, contents).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

fn load_config(dir: &Path) -> Option<CanvasConfig> {
    serde_json::from_str(&std::fs::read_to_string(dir.join(CONFIG_FILE)).ok()?).ok()
}

fn save_config(dir: &Path, config: &CanvasConfig) -> Result<(), String> {
    write_atomic(&dir.join(CONFIG_FILE), &serde_json::to_string_pretty(config).expect("config serializes"))
}

/// The token as a private file, for systems without a keychain we rely on.
#[cfg_attr(any(target_os = "macos", target_os = "windows"), allow(dead_code))]
mod token_file {
    use std::io::Write;
    use std::path::Path;

    use super::TOKEN_FILE;

    pub fn save(dir: &Path, token: &str) -> Result<(), String> {
        let path = dir.join(TOKEN_FILE);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            options.mode(0o600);
            // An existing file keeps its old mode through `open`.
            if path.exists() {
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
            }
        }
        let mut file = options.open(&path).map_err(|e| format!("Deskcheck couldn't save the token: {e}"))?;
        file.write_all(token.as_bytes()).map_err(|e| format!("Deskcheck couldn't save the token: {e}"))
    }

    pub fn load(dir: &Path) -> Option<String> {
        let token = std::fs::read_to_string(dir.join(TOKEN_FILE)).ok()?;
        let token = token.trim();
        (!token.is_empty()).then(|| token.to_owned())
    }

    pub fn delete(dir: &Path) {
        let _ = std::fs::remove_file(dir.join(TOKEN_FILE));
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod token_store {
    use std::path::Path;

    use super::KEYRING_SERVICE;

    fn entry(base_url: &str) -> Result<keyring::Entry, String> {
        keyring::Entry::new(KEYRING_SERVICE, base_url)
            .map_err(|_| "Deskcheck couldn't open this computer's password store.".to_owned())
    }

    pub fn save(_dir: &Path, base_url: &str, token: &str) -> Result<(), String> {
        entry(base_url)?
            .set_password(token)
            .map_err(|_| "Deskcheck couldn't save the token in this computer's password store.".to_owned())
    }

    pub fn load(_dir: &Path, base_url: &str) -> Option<String> {
        entry(base_url).ok()?.get_password().ok().filter(|t| !t.is_empty())
    }

    pub fn delete(_dir: &Path, base_url: &str) {
        if let Ok(e) = entry(base_url) {
            let _ = e.delete_credential();
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod token_store {
    use std::path::Path;

    use super::token_file;

    pub fn save(dir: &Path, _base_url: &str, token: &str) -> Result<(), String> {
        token_file::save(dir, token)
    }

    pub fn load(dir: &Path, _base_url: &str) -> Option<String> {
        token_file::load(dir)
    }

    pub fn delete(dir: &Path, _base_url: &str) {
        token_file::delete(dir)
    }
}

fn client<R: Runtime>(app: &AppHandle<R>) -> Result<CanvasClient, String> {
    let dir = app_dir(app)?;
    let config = load_config(&dir).ok_or_else(|| NOT_CONNECTED.to_owned())?;
    let token = token_store::load(&dir, &config.base_url).ok_or_else(|| NOT_CONNECTED.to_owned())?;
    CanvasClient::new(&config.base_url, &token)
}

fn existing_session_dir<R: Runtime>(app: &AppHandle<R>, session_id: &str) -> Result<PathBuf, String> {
    let dir = super::hosting::session_dir(app, session_id)?;
    if !dir.is_dir() {
        return Err("That session no longer exists.".into());
    }
    Ok(dir)
}

fn load_link(session_dir: &Path) -> Result<Option<SessionCanvasLink>, String> {
    match std::fs::read_to_string(session_dir.join(LINK_FILE)) {
        Ok(json) => serde_json::from_str(&json).map(Some).map_err(|e| format!("The saved Canvas link can't be read: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn save_link(session_dir: &Path, link: &SessionCanvasLink) -> Result<(), String> {
    write_atomic(&session_dir.join(LINK_FILE), &serde_json::to_string_pretty(link).expect("link serializes"))
}

/// The link after linking a session to a course: the assignment is kept only
/// if it is still the same course.
fn relinked(old: Option<SessionCanvasLink>, course_id: String, course_name: String) -> SessionCanvasLink {
    match old {
        Some(old) if old.course_id == course_id => SessionCanvasLink { course_name, ..old },
        _ => SessionCanvasLink {
            course_id,
            course_name,
            assignment_id: None,
            assignment_name: None,
            exported_at: None,
            comments_sent: false,
        },
    }
}

// ---------------------------------------------------------------------------
// Commands

#[tauri::command]
pub fn canvas_status<R: Runtime>(app: AppHandle<R>) -> Result<CanvasStatus, String> {
    let dir = app_dir(&app)?;
    Ok(match load_config(&dir) {
        Some(c) => CanvasStatus {
            connected: token_store::load(&dir, &c.base_url).is_some(),
            base_url: Some(c.base_url),
            user_name: c.user_name,
        },
        None => CanvasStatus { base_url: None, connected: false, user_name: None },
    })
}

#[tauri::command]
pub async fn canvas_connect<R: Runtime>(app: AppHandle<R>, base_url: String, token: String) -> Result<CanvasStatus, String> {
    let client = CanvasClient::new(&base_url, &token)?;
    let user_name = client.user_name().await?;
    let base_url = client.base_url();
    let dir = app_dir(&app)?;
    if let Some(old) = load_config(&dir)
        && old.base_url != base_url
    {
        token_store::delete(&dir, &old.base_url);
    }
    token_store::save(&dir, &base_url, token.trim())?;
    save_config(&dir, &CanvasConfig { base_url: base_url.clone(), user_name: user_name.clone() })?;
    Ok(CanvasStatus { base_url: Some(base_url), connected: true, user_name })
}

#[tauri::command]
pub fn canvas_disconnect<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    let dir = app_dir(&app)?;
    if let Some(c) = load_config(&dir) {
        token_store::delete(&dir, &c.base_url);
    }
    match std::fs::remove_file(dir.join(CONFIG_FILE)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
pub async fn canvas_courses<R: Runtime>(app: AppHandle<R>) -> Result<Vec<CanvasCourse>, String> {
    client(&app)?.courses(now_ms()).await
}

#[tauri::command]
pub async fn canvas_students<R: Runtime>(app: AppHandle<R>, course_id: String) -> Result<Vec<CanvasStudent>, String> {
    client(&app)?.students(&course_id).await
}

#[tauri::command]
pub async fn canvas_assignments<R: Runtime>(app: AppHandle<R>, course_id: String) -> Result<Vec<CanvasAssignment>, String> {
    client(&app)?.assignments(&course_id).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn canvas_export<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
    course_id: String,
    course_name: String,
    target: CanvasTarget,
    grades: Vec<CanvasGrade>,
    hide_grades: bool,
) -> Result<CanvasExportResult, String> {
    let dir = existing_session_dir(&app, &session_id)?;
    let result = client(&app)?.export(&course_id, &target, &grades, hide_grades).await?;
    let old = load_link(&dir).ok().flatten().filter(|l| l.course_id == course_id);
    let comments = grades.iter().any(|g| g.comment.as_deref().is_some_and(|c| !c.trim().is_empty()));
    let link = SessionCanvasLink {
        course_id,
        course_name,
        assignment_id: Some(result.assignment_id.clone()),
        assignment_name: Some(result.assignment_name.clone()),
        exported_at: Some(now_ms()),
        comments_sent: comments || old.is_some_and(|l| l.comments_sent && l.assignment_id.as_deref() == Some(&result.assignment_id)),
    };
    // The grades are in Canvas either way; a failed note shouldn't say otherwise.
    if let Err(e) = save_link(&dir, &link) {
        tracing::warn!("couldn't save the Canvas link for session {session_id}: {e}");
    }
    Ok(result)
}

#[tauri::command]
pub fn session_canvas_link<R: Runtime>(app: AppHandle<R>, session_id: String) -> Result<Option<SessionCanvasLink>, String> {
    let dir = super::hosting::session_dir(&app, &session_id)?;
    load_link(&dir)
}

#[tauri::command]
pub fn canvas_link_session<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
    course_id: String,
    course_name: String,
) -> Result<(), String> {
    check_id(&course_id)?;
    let dir = existing_session_dir(&app, &session_id)?;
    let link = relinked(load_link(&dir)?, course_id, course_name);
    save_link(&dir, &link)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::extract::{Request, State};
    use axum::http::{HeaderMap, HeaderValue, StatusCode as AxStatus};
    use axum::response::{IntoResponse, Response};

    use super::*;

    #[derive(Debug, Clone)]
    struct Seen {
        method: String,
        path_and_query: String,
        auth: Option<String>,
        body: Value,
    }

    type Handler = Arc<dyn Fn(&Seen, &str) -> Response + Send + Sync>;

    #[derive(Clone)]
    struct Mock {
        seen: Arc<Mutex<Vec<Seen>>>,
        handler: Handler,
    }

    /// A Canvas stand-in on a random local port. `handler` gets each request
    /// and the server's own base URL.
    async fn serve(handler: impl Fn(&Seen, &str) -> Response + Send + Sync + 'static) -> (String, Arc<Mutex<Vec<Seen>>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let mock = Mock { seen: Arc::default(), handler: Arc::new(handler) };
        let seen = mock.seen.clone();
        let base_for = base.clone();
        let router = Router::new().fallback(move |State(m): State<Mock>, req: Request| {
            let base = base_for.clone();
            async move {
                let method = req.method().to_string();
                let path_and_query = req.uri().path_and_query().map(|p| p.to_string()).unwrap_or_default();
                let auth = req.headers().get("authorization").and_then(|v| v.to_str().ok()).map(str::to_owned);
                let bytes = axum::body::to_bytes(req.into_body(), usize::MAX).await.unwrap();
                let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
                let s = Seen { method, path_and_query, auth, body };
                m.seen.lock().unwrap().push(s.clone());
                (m.handler)(&s, &base)
            }
        });
        let router = router.with_state(mock);
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        (base, seen)
    }

    fn json_response(v: Value) -> Response {
        axum::Json(v).into_response()
    }

    fn with_link(v: Value, link: &str) -> Response {
        let mut headers = HeaderMap::new();
        headers.insert("link", HeaderValue::from_str(link).unwrap());
        (headers, axum::Json(v)).into_response()
    }

    #[test]
    fn normalizes_addresses() {
        assert_eq!(normalize_base_url("  school.instructure.com ").unwrap(), "https://school.instructure.com");
        assert_eq!(
            normalize_base_url("https://school.instructure.com/courses/12?x=1").unwrap(),
            "https://school.instructure.com"
        );
        assert_eq!(normalize_base_url("HTTPS://Canvas.School.EDU:8443/").unwrap(), "https://canvas.school.edu:8443");
        assert_eq!(normalize_base_url("https://school.edu:443").unwrap(), "https://school.edu");
        assert_eq!(normalize_base_url("http://127.0.0.1:4000/api").unwrap(), "http://127.0.0.1:4000");
        assert_eq!(normalize_base_url("http://localhost:4000").unwrap(), "http://localhost:4000");
        assert!(normalize_base_url("http://school.instructure.com").unwrap_err().contains("https"));
        assert!(normalize_base_url("").is_err());
        assert!(normalize_base_url("ftp://school.edu").is_err());
        assert!(normalize_base_url("https://user:pw@school.edu").is_err());
        assert!(normalize_base_url("https://").is_err());
    }

    #[test]
    fn helpers() {
        assert_eq!(format_points(8.0), "8");
        assert_eq!(format_points(7.5), "7.5");
        assert_eq!(format_points(-0.0), "0");
        assert_eq!(format_points(2.0 / 3.0), "0.6667");

        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_time("2024-08-26T05:00:00Z"), Some(1_724_648_400_000));
        assert_eq!(parse_time("2024-08-26T00:00:00-05:00"), Some(1_724_648_400_000));
        assert_eq!(parse_time("2024-08-26T05:00:00.250Z"), Some(1_724_648_400_250));
        assert_eq!(parse_time("nonsense"), None);

        let link = r#"<https://x.edu/api/v1/courses?page=1>; rel="current", <https://x.edu/api/v1/courses?page=2>; rel="next", <https://x.edu/api/v1/courses?page=9>; rel="last""#;
        assert_eq!(next_link(link), Some("https://x.edu/api/v1/courses?page=2"));
        assert_eq!(next_link(r#"<https://x.edu/a>; rel="last""#), None);

        assert_eq!(canvas_message(r#"{"errors":[{"message":"Nope"}]}"#).as_deref(), Some("Nope"));
        assert_eq!(canvas_message(r#"{"errors":{"name":[{"message":"is too long"}]}}"#).as_deref(), Some("is too long"));
        assert_eq!(error_for(StatusCode::UNAUTHORIZED, r#"{"errors":[{"message":"Invalid access token."}]}"#), TOKEN_REJECTED);
        assert_eq!(error_for(StatusCode::BAD_REQUEST, r#"{"errors":[{"message":"Nope"}]}"#), "Canvas said: Nope");
        assert_eq!(error_for(StatusCode::FORBIDDEN, "{}"), NOT_ALLOWED);
        assert!(check_id("12/../x").is_err());
    }

    #[test]
    fn token_file_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(token_file::load(dir.path()), None);
        token_file::save(dir.path(), "secret-1").unwrap();
        token_file::save(dir.path(), "secret-2").unwrap();
        assert_eq!(token_file::load(dir.path()).as_deref(), Some("secret-2"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.path().join(TOKEN_FILE)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        token_file::delete(dir.path());
        assert_eq!(token_file::load(dir.path()), None);
    }

    #[test]
    fn relinking_keeps_the_assignment_only_for_the_same_course() {
        let old = SessionCanvasLink {
            course_id: "1".into(),
            course_name: "Old".into(),
            assignment_id: Some("9".into()),
            assignment_name: Some("Midterm".into()),
            exported_at: Some(5),
            comments_sent: true,
        };
        let same = relinked(Some(old.clone()), "1".into(), "Renamed".into());
        assert_eq!(same.assignment_id.as_deref(), Some("9"));
        assert_eq!(same.course_name, "Renamed");
        let other = relinked(Some(old), "2".into(), "Other".into());
        assert_eq!(other.assignment_id, None);
        assert!(!other.comments_sent);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn connects_and_pages_through_lists() {
        let (base, seen) = serve(|s, base| match s.path_and_query.as_str() {
            "/api/v1/users/self" => json_response(json!({ "id": 1, "name": "Prof. Ada" })),
            p if p.starts_with("/api/v1/courses/5/users") && !p.contains("page=2") => with_link(
                json!([{ "id": 30, "name": "Zed Young", "sortable_name": "Young, Zed" }]),
                &format!(r#"<{base}/api/v1/courses/5/users?page=2&per_page=100>; rel="next""#),
            ),
            p if p.starts_with("/api/v1/courses/5/users") => json_response(json!([
                { "id": 123456789012345678_u64, "name": "Amy Adams", "sortable_name": "Adams, Amy", "sis_user_id": "S1", "login_id": "amy", "email": "amy@x.edu" },
                { "id": 30, "name": "Zed Young", "sortable_name": "Young, Zed" }
            ])),
            p if p.starts_with("/api/v1/courses/6/users") => with_link(
                json!([{ "id": 31, "name": "Eve" }]),
                r#"<https://evil.example/api/v1/courses/6/users?page=2>; rel="next""#,
            ),
            _ => AxStatus::NOT_FOUND.into_response(),
        })
        .await;
        let client = CanvasClient::new(&base, " tok-123 ").unwrap();
        assert_eq!(client.user_name().await.unwrap().as_deref(), Some("Prof. Ada"));

        let students = client.students("5").await.unwrap();
        assert_eq!(students.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Amy Adams", "Zed Young"]);
        assert_eq!(students[0].id, "123456789012345678");
        assert_eq!(students[0].email.as_deref(), Some("amy@x.edu"));

        let err = client.students("6").await.unwrap_err();
        assert!(err.contains("different website"), "{err}");
        assert_eq!(client.students("nope").await.unwrap_err(), NOT_FOUND);

        let seen = seen.lock().unwrap();
        assert!(seen.iter().all(|s| s.auth.as_deref() == Some("Bearer tok-123")));
        assert!(seen.iter().all(|s| !s.path_and_query.contains("evil")));
        assert!(seen[1].path_and_query.contains("enrollment_type[]=student"));
        assert!(seen[2].path_and_query.contains("page=2"));
        assert_eq!(seen.len(), 4);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn maps_errors_and_retries() {
        let calls = Arc::new(Mutex::new(0));
        let c = calls.clone();
        let (base, _) = serve(move |s, _| match s.path_and_query.as_str() {
            "/api/v1/users/self" => (AxStatus::UNAUTHORIZED, axum::Json(json!({ "errors": [{ "message": "Invalid access token." }] }))).into_response(),
            p if p.starts_with("/api/v1/courses?") => {
                let mut n = c.lock().unwrap();
                *n += 1;
                if *n == 1 {
                    (AxStatus::FORBIDDEN, "403 Forbidden (Rate Limit Exceeded)").into_response()
                } else {
                    json_response(json!([]))
                }
            }
            _ => AxStatus::NOT_FOUND.into_response(),
        })
        .await;
        let client = CanvasClient::new(&base, "bad").unwrap();
        assert_eq!(client.user_name().await.unwrap_err(), TOKEN_REJECTED);
        assert_eq!(client.courses(0).await.unwrap(), vec![]);
        assert_eq!(*calls.lock().unwrap(), 2);
        assert_eq!(client.assignments("4").await.unwrap_err(), NOT_FOUND);

        let unreachable = CanvasClient::new("http://127.0.0.1:1", "t").unwrap();
        assert_eq!(
            unreachable.user_name().await.unwrap_err(),
            "Couldn't reach 127.0.0.1. Check the address and your connection."
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn lists_courses_taught_current_first() {
        let now = parse_time("2026-10-01T00:00:00Z").unwrap();
        let (base, _) = serve(|s, _| {
            if !s.path_and_query.starts_with("/api/v1/courses?") {
                return AxStatus::NOT_FOUND.into_response();
            }
            assert!(s.path_and_query.contains("include[]=term"));
            assert!(s.path_and_query.contains("include[]=total_students"));
            json_response(json!([
                { "id": 1, "name": "CS 101 (Spring)", "course_code": "CS101",
                  "term": { "name": "Spring 2026", "start_at": "2026-01-10T00:00:00Z", "end_at": "2026-05-20T00:00:00Z" },
                  "total_students": 40, "enrollments": [{ "type": "teacher" }] },
                { "id": 2, "name": "CS 201", "term": { "name": "Fall 2026", "start_at": "2026-08-20T00:00:00Z", "end_at": "2026-12-20T00:00:00Z" },
                  "enrollments": [{ "type": "ta" }] },
                { "id": 3, "name": "History", "term": { "name": "Fall 2026", "start_at": "2026-08-20T00:00:00Z", "end_at": "2026-12-20T00:00:00Z" },
                  "enrollments": [{ "type": "student" }] },
                { "id": 4, "access_restricted_by_date": true },
                { "id": 5, "name": "Algorithms", "term": { "name": "Default Term" },
                  "start_at": "2025-01-01T00:00:00Z", "end_at": "2025-06-01T00:00:00Z",
                  "enrollments": [{ "type": "teacher" }] },
                { "id": 6, "name": "Advising", "term": { "name": "Default Term" }, "enrollments": [{ "type": "teacher" }, { "type": "student" }] },
                { "id": 7, "name": "CS 101 (Fall 2025)", "term": { "name": "Fall 2025", "start_at": "2025-08-20T00:00:00Z", "end_at": "2025-12-20T00:00:00Z" },
                  "enrollments": [{ "type": "teacher" }] }
            ]))
        })
        .await;
        let courses = CanvasClient::new(&base, "t").unwrap().courses(now).await.unwrap();
        let order: Vec<(&str, bool)> = courses.iter().map(|c| (c.id.as_str(), c.current)).collect();
        // Current: 2 (dated), 6 (no dates at all). Then past, newest first.
        assert_eq!(order, [("2", true), ("6", true), ("1", false), ("7", false), ("5", false)]);
        let spring = courses.iter().find(|c| c.id == "1").unwrap();
        assert_eq!(spring.students, Some(40));
        assert_eq!(spring.term.as_deref(), Some("Spring 2026"));
        assert_eq!(spring.course_code.as_deref(), Some("CS101"));
        let algo = courses.iter().find(|c| c.id == "5").unwrap();
        assert_eq!(algo.term_start, parse_time("2025-01-01T00:00:00Z"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn exports_to_a_new_hidden_assignment() {
        let polls = Arc::new(Mutex::new(0));
        let p = polls.clone();
        let (base, seen) = serve(move |s, base| match (s.method.as_str(), s.path_and_query.as_str()) {
            ("POST", "/api/v1/courses/5/assignments") => json_response(json!({
                "id": 77, "name": "Midterm", "published": true, "points_possible": 20.0,
                "html_url": format!("{base}/courses/5/assignments/77")
            })),
            ("POST", "/api/graphql") => json_response(json!({
                "data": { "setAssignmentPostPolicy": { "postPolicy": { "postManually": true }, "errors": null } }
            })),
            ("POST", "/api/v1/courses/5/assignments/77/submissions/update_grades") => {
                json_response(json!({ "id": 900, "workflow_state": "queued", "url": format!("{base}/api/v1/progress/900") }))
            }
            ("GET", "/api/v1/progress/900") => {
                let mut n = p.lock().unwrap();
                *n += 1;
                let state = if *n < 2 { "running" } else { "completed" };
                json_response(json!({ "id": 900, "workflow_state": state }))
            }
            _ => AxStatus::NOT_FOUND.into_response(),
        })
        .await;
        let client = CanvasClient::new(&base, "t").unwrap();
        let grades = vec![
            CanvasGrade { user_id: "11".into(), points: 18.0, comment: Some("Nice work on Q3.".into()) },
            CanvasGrade { user_id: "12".into(), points: 12.5, comment: None },
        ];
        let target = CanvasTarget::New { name: " Midterm ".into(), points: 20.0 };
        let result = client.export("5", &target, &grades, true).await.unwrap();
        assert_eq!(
            result,
            CanvasExportResult {
                assignment_id: "77".into(),
                assignment_name: "Midterm".into(),
                assignment_url: format!("{base}/courses/5/assignments/77"),
                graded: 2,
                hidden: true,
                warning: None,
            }
        );

        let seen = seen.lock().unwrap();
        let steps: Vec<_> = seen.iter().map(|s| format!("{} {}", s.method, s.path_and_query)).collect();
        assert_eq!(
            steps,
            [
                "POST /api/v1/courses/5/assignments",
                "POST /api/graphql",
                "POST /api/v1/courses/5/assignments/77/submissions/update_grades",
                "GET /api/v1/progress/900",
                "GET /api/v1/progress/900",
            ]
        );
        assert_eq!(
            seen[0].body,
            json!({ "assignment": {
                "name": "Midterm", "points_possible": 20.0, "grading_type": "points",
                "submission_types": ["on_paper"], "published": true
            }})
        );
        assert_eq!(seen[1].body["variables"], json!({ "id": "77" }));
        let query = seen[1].body["query"].as_str().unwrap();
        assert!(query.contains("setAssignmentPostPolicy(input: {assignmentId: $id, postManually: true})"));
        assert_eq!(
            seen[2].body,
            json!({ "grade_data": {
                "11": { "posted_grade": "18", "text_comment": "Nice work on Q3." },
                "12": { "posted_grade": "12.5" }
            }})
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn export_warns_when_grades_cannot_be_hidden() {
        let (base, seen) = serve(|s, _| match (s.method.as_str(), s.path_and_query.as_str()) {
            ("GET", "/api/v1/courses/5/assignments/8") => {
                json_response(json!({ "id": 8, "name": "Quiz 1", "published": true }))
            }
            ("POST", "/api/graphql") => json_response(json!({
                "data": { "setAssignmentPostPolicy": null },
                "errors": [{ "message": "not authorized" }]
            })),
            ("POST", "/api/v1/courses/5/assignments/8/submissions/update_grades") => {
                json_response(json!({ "id": 3, "workflow_state": "completed" }))
            }
            ("GET", "/api/v1/courses/5/assignments/9") => {
                json_response(json!({ "id": 9, "name": "Draft", "published": false }))
            }
            _ => AxStatus::NOT_FOUND.into_response(),
        })
        .await;
        let client = CanvasClient::new(&base, "t").unwrap();
        let grades = [CanvasGrade { user_id: "11".into(), points: 3.0, comment: None }];
        let result = client.export("5", &CanvasTarget::Existing { id: "8".into() }, &grades, true).await.unwrap();
        assert!(!result.hidden);
        assert_eq!(result.warning.as_deref(), Some(HIDE_FAILED));
        assert_eq!(result.assignment_url, format!("{base}/courses/5/assignments/8"));

        let err = client.export("5", &CanvasTarget::Existing { id: "9".into() }, &grades, false).await.unwrap_err();
        assert!(err.contains("isn't published"), "{err}");
        // Nothing was uploaded to the unpublished assignment.
        assert!(!seen.lock().unwrap().iter().any(|s| s.path_and_query.contains("/9/submissions")));
    }
}
