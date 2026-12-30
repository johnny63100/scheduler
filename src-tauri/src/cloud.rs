//! Cloud sync through Supabase, so a phone can see and add events and todos.
//!
//! The local database stays the source of truth. A background thread
//! - uploads a snapshot of nearby events and open todos to `nora_snapshot`, and
//! - applies requests the phone left in `nora_inbox` (add event, add todo, tick a todo),
//!   then tells the windows to reload.
//!
//! Only the project URL, the public anon key, the account e-mail and a refresh token are kept
//! (in the settings table); the password is used once to sign in and never stored.
//! Table definitions: `mobile/supabase.sql`.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use chrono::{Datelike, Local, NaiveDate, NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Listener};

use crate::db::{self, Db, Event, Scope};
use crate::expenses::Expense;
use crate::health::{self, Meal, Workout};

pub const KEY_URL: &str = "cloud.url";
pub const KEY_ANON: &str = "cloud.anonKey";
pub const KEY_EMAIL: &str = "cloud.email";
pub const KEY_USER: &str = "cloud.userId";
pub const KEY_REFRESH: &str = "cloud.refreshToken";
const KEY_LAST_INBOX: &str = "cloud.lastInbox";
const KEY_LAST_PUSH: &str = "cloud.lastPush";
const KEY_LAST_ERROR: &str = "cloud.lastError";

/// How often the phone's requests are picked up when nothing else happens.
const POLL_EVERY: Duration = Duration::from_secs(20);
/// A fresh snapshot goes up at least this often (so "today" and routines stay current).
const PUSH_EVERY: Duration = Duration::from_secs(10 * 60);
/// Local edits arriving in a burst are sent together.
const SETTLE: Duration = Duration::from_millis(1500);
/// Events in the snapshot: this many days back and ahead of today.
const DAYS_BACK: i64 = 62;
const DAYS_AHEAD: i64 = 185;
/// Meals and workouts in the snapshot: this many days around today.
const HEALTH_DAYS: i64 = 14;
/// How far back habit counts go to the phone (its "whole record" view shows a year).
const HABIT_DAYS: i64 = 371;
/// Finished todos stay visible on the phone for this many days.
const DONE_KEEP_DAYS: i64 = 3;
const DEFAULT_COLOR: u32 = 0xc3c8f4;
/// Notes added on the phone get the butter-yellow of a classic sticky note.
const STICKY_COLOR: u32 = 0xf6ebb8;

const DATA_EVENT: &str = "nora://data";
const FROM_CLOUD: &str = "cloud";

/// Managed state: wakes the sync thread.
pub struct Cloud {
    wake: Sender<()>,
}

impl Cloud {
    pub fn wake(&self) {
        let _ = self.wake.send(());
    }
}

#[derive(Serialize)]
pub struct CloudStatus {
    pub configured: bool,
    pub url: String,
    pub email: String,
    /// RFC 3339 time of the last successful upload.
    pub last_push: Option<String>,
    pub last_error: Option<String>,
}

pub fn status(db: &Db) -> db::DbResult<CloudStatus> {
    let get = |k: &str| db.setting(k).map(|v| v.unwrap_or_default());
    Ok(CloudStatus {
        configured: !get(KEY_REFRESH)?.is_empty() && !get(KEY_URL)?.is_empty(),
        url: get(KEY_URL)?,
        email: get(KEY_EMAIL)?,
        last_push: db.setting(KEY_LAST_PUSH)?.filter(|s| !s.is_empty()),
        last_error: db.setting(KEY_LAST_ERROR)?.filter(|s| !s.is_empty()),
    })
}

pub fn sign_out(db: &Db) -> db::DbResult<()> {
    for key in [KEY_REFRESH, KEY_USER, KEY_LAST_ERROR, KEY_LAST_PUSH] {
        db.set_setting(key, "")?;
    }
    Ok(())
}

/// Signs in with e-mail and password and stores the session (blocking; call off the main thread).
pub fn sign_in(db: &Db, url: &str, anon_key: &str, email: &str, password: &str) -> Result<(), String> {
    let url = url.trim().trim_end_matches('/');
    if !url.starts_with("https://") {
        return Err("프로젝트 URL은 https://로 시작".into());
    }
    let client = client()?;
    let session = auth_request(&client, url, anon_key.trim(), "password", json!({ "email": email.trim(), "password": password }))?;
    db.set_setting(KEY_URL, url).map_err(|e| e.to_string())?;
    db.set_setting(KEY_ANON, anon_key.trim()).map_err(|e| e.to_string())?;
    db.set_setting(KEY_EMAIL, email.trim()).map_err(|e| e.to_string())?;
    db.set_setting(KEY_USER, &session.user.id).map_err(|e| e.to_string())?;
    db.set_setting(KEY_REFRESH, &session.refresh_token).map_err(|e| e.to_string())?;
    db.set_setting(KEY_LAST_ERROR, "").map_err(|e| e.to_string())?;
    Ok(())
}

/// Checks the phone-sync account password (used to reset a forgotten app-lock PIN).
/// Err when phone sync was never set up on this PC.
pub fn verify_password(db: &Db, password: &str) -> Result<bool, String> {
    let get = |k: &str| db.setting(k).ok().flatten().filter(|v| !v.is_empty());
    let (Some(url), Some(anon), Some(email)) = (get(KEY_URL), get(KEY_ANON), get(KEY_EMAIL)) else {
        return Err("휴대폰 동기화 계정 없음".into());
    };
    let client = client()?;
    match auth_request(&client, &url, &anon, "password", json!({ "email": email, "password": password })) {
        Ok(_) => Ok(true),
        Err(e) if e.starts_with("연결 실패") => Err(e),
        Err(_) => Ok(false),
    }
}

/// Starts the sync thread and listens for local edits. Returns the managed state.
pub fn start(app: AppHandle, db_path: std::path::PathBuf) -> Cloud {
    let (tx, rx) = mpsc::channel();
    // Every write in a window broadcasts `nora://data`; upload soon after.
    let on_edit = tx.clone();
    app.listen_any(DATA_EVENT, move |event| {
        let from_cloud = serde_json::from_str::<Value>(event.payload())
            .ok()
            .and_then(|v| v.get("from").and_then(|f| f.as_str()).map(|f| f == FROM_CLOUD))
            .unwrap_or(false);
        if !from_cloud {
            let _ = on_edit.send(());
        }
    });
    let spawned = std::thread::Builder::new().name("cloud".into()).spawn(move || {
        let db = match db::open_conn(&db_path) {
            Ok(conn) => Db { conn },
            Err(e) => return eprintln!("cloud sync could not open database: {e}"),
        };
        let images_dir = db_path.parent().map(|d| d.join("images")).unwrap_or_default();
        run(app, db, rx, images_dir);
    });
    if let Err(e) = spawned {
        eprintln!("failed to start cloud sync: {e}");
    }
    Cloud { wake: tx }
}

// ---------------------------------------------------------------------------

struct Worker {
    app: AppHandle,
    db: Db,
    client: reqwest::blocking::Client,
    /// Access token, the refresh token it came with, and when it should be renewed.
    token: Option<(String, String, Instant)>,
    dirty: bool,
    last_push: Option<Instant>,
    /// Where photos are kept (next to the database).
    images_dir: std::path::PathBuf,
}

/// Storage bucket for photos of first-time things.
const BUCKET: &str = "firsts";

fn run(app: AppHandle, db: Db, rx: Receiver<()>, images_dir: std::path::PathBuf) {
    let client = match client() {
        Ok(c) => c,
        Err(e) => return eprintln!("cloud sync: {e}"),
    };
    let mut w = Worker { app, db, client, token: None, dirty: true, last_push: None, images_dir };
    loop {
        match rx.recv_timeout(POLL_EVERY) {
            Ok(()) => {
                w.dirty = true;
                std::thread::sleep(SETTLE);
                while rx.try_recv().is_ok() {}
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // A new month may have started while the app is open: record its installment payments.
        if crate::installments::post_due(&w.db, chrono::Local::now().date_naive()).unwrap_or(0) > 0 {
            let _ = w.app.emit(DATA_EVENT, json!({ "from": FROM_CLOUD }));
            w.dirty = true;
        }
        match w.cycle() {
            Ok(()) => {}
            Err(e) => {
                w.token = None;
                let _ = w.db.set_setting(KEY_LAST_ERROR, &e);
            }
        }
    }
}

struct Config {
    url: String,
    anon: String,
    user: String,
    refresh: String,
}

impl Worker {
    fn config(&self) -> Option<Config> {
        let get = |k: &str| self.db.setting(k).ok().flatten().filter(|s| !s.is_empty());
        Some(Config { url: get(KEY_URL)?, anon: get(KEY_ANON)?, user: get(KEY_USER)?, refresh: get(KEY_REFRESH)? })
    }

    fn cycle(&mut self) -> Result<(), String> {
        let Some(cfg) = self.config() else {
            self.token = None;
            return Ok(());
        };
        let access = self.access_token(&cfg)?;
        let applied = self.apply_inbox(&cfg, &access)?;
        // Photos of first-time things: upload new local ones, fetch ones added on the phone.
        if self.sync_first_photos(&cfg, &access).unwrap_or_else(|e| { eprintln!("photo sync: {e}"); false }) {
            let _ = self.app.emit(DATA_EVENT, json!({ "from": FROM_CLOUD }));
            self.dirty = true;
        }
        if applied {
            let _ = self.app.emit(DATA_EVENT, json!({ "from": FROM_CLOUD }));
            self.dirty = true;
        }
        let stale = self.last_push.is_none_or(|t| t.elapsed() >= PUSH_EVERY);
        if self.dirty || stale {
            self.push_snapshot(&cfg, &access)?;
            self.dirty = false;
            self.last_push = Some(Instant::now());
            let _ = self.db.set_setting(KEY_LAST_PUSH, &chrono::Utc::now().to_rfc3339());
            let _ = self.db.set_setting(KEY_LAST_ERROR, "");
        }
        Ok(())
    }

    /// A valid access token, renewing it with the stored refresh token when needed.
    fn access_token(&mut self, cfg: &Config) -> Result<String, String> {
        if let Some((access, refresh, renew_at)) = &self.token
            && *refresh == cfg.refresh
            && Instant::now() < *renew_at
        {
            return Ok(access.clone());
        }
        let session = auth_request(&self.client, &cfg.url, &cfg.anon, "refresh_token", json!({ "refresh_token": cfg.refresh }))
            .map_err(|e| format!("로그인 만료 · 설정에서 다시 로그인 필요 ({e})"))?;
        // Refresh tokens are single-use: keep the new one right away.
        self.db.set_setting(KEY_REFRESH, &session.refresh_token).map_err(|e| e.to_string())?;
        let renew_at = Instant::now() + Duration::from_secs(session.expires_in.saturating_sub(120).max(60));
        self.token = Some((session.access_token.clone(), session.refresh_token, renew_at));
        Ok(session.access_token)
    }

    fn rest(&self, cfg: &Config, access: &str, method: reqwest::Method, path: &str) -> reqwest::blocking::RequestBuilder {
        self.client
            .request(method, format!("{}/rest/v1/{path}", cfg.url))
            .header("apikey", &cfg.anon)
            .bearer_auth(access)
    }

    /// Applies the phone's pending requests in order. Returns whether anything changed locally.
    fn apply_inbox(&self, cfg: &Config, access: &str) -> Result<bool, String> {
        let items: Vec<InboxItem> = check(
            self.rest(cfg, access, reqwest::Method::GET, "nora_inbox?select=id,kind,payload&applied_at=is.null&order=id.asc&limit=100")
                .send(),
        )?
        .json()
        .map_err(|e| e.to_string())?;
        // Ids up to this one were applied already (the remote mark may have failed afterwards).
        let last: i64 = self.db.setting_or(KEY_LAST_INBOX, 0);
        let mut changed = false;
        for item in items {
            let error = if item.id > last {
                let result = apply(&self.db, &item);
                self.db.set_setting(KEY_LAST_INBOX, &item.id.to_string()).map_err(|e| e.to_string())?;
                changed |= result.is_ok();
                result.err()
            } else {
                None
            };
            check(
                self.rest(cfg, access, reqwest::Method::PATCH, &format!("nora_inbox?id=eq.{}", item.id))
                    .header("Prefer", "return=minimal")
                    .json(&json!({ "applied_at": chrono::Utc::now().to_rfc3339(), "error": error }))
                    .send(),
            )?;
        }
        Ok(changed)
    }

    fn storage(&self, cfg: &Config, access: &str, method: reqwest::Method, path: &str) -> reqwest::blocking::RequestBuilder {
        self.client
            .request(method, format!("{}/storage/v1/object/{path}", cfg.url))
            .header("apikey", &cfg.anon)
            .bearer_auth(access)
    }

    /// Returns whether anything changed locally.
    fn sync_first_photos(&self, cfg: &Config, access: &str) -> Result<bool, String> {
        let firsts = self.db.firsts().map_err(|e| e.to_string())?;
        let mut changed = false;
        for f in firsts {
            match (&f.photo, &f.photo_key) {
                (Some(name), None) => {
                    let Ok(bytes) = std::fs::read(self.images_dir.join(name)) else { continue };
                    let key = format!("{}/{}", cfg.user, name);
                    check(
                        self.storage(cfg, access, reqwest::Method::POST, &format!("{BUCKET}/{key}"))
                            .header("Content-Type", crate::images::content_type(name))
                            .header("x-upsert", "true")
                            .body(bytes)
                            .send(),
                    )?;
                    self.db.set_first_photo(f.id, Some(name), Some(&key)).map_err(|e| e.to_string())?;
                }
                (None, Some(key)) => {
                    let bytes = check(self.storage(cfg, access, reqwest::Method::GET, &format!("authenticated/{BUCKET}/{key}")).send())?
                        .bytes()
                        .map_err(|e| e.to_string())?;
                    let ext = if key.ends_with(".png") { "png" } else { "jpg" };
                    let name = crate::images::store(&self.images_dir, &bytes, ext).map_err(|e| e.to_string())?;
                    self.db.set_first_photo(f.id, Some(&name), Some(key)).map_err(|e| e.to_string())?;
                    changed = true;
                }
                _ => {}
            }
        }
        // Photos removed or replaced: delete the stored copies.
        let trash: Vec<String> = self.db.setting(crate::firsts::KEY_TRASH).ok().flatten().and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
        if !trash.is_empty() {
            check(
                self.storage(cfg, access, reqwest::Method::DELETE, BUCKET)
                    .json(&json!({ "prefixes": trash }))
                    .send(),
            )?;
            let _ = self.db.set_setting(crate::firsts::KEY_TRASH, "[]");
        }
        Ok(changed)
    }

    fn push_snapshot(&self, cfg: &Config, access: &str) -> Result<(), String> {
        let data = snapshot(&self.db).map_err(|e| e.to_string())?;
        check(
            self.rest(cfg, access, reqwest::Method::POST, "nora_snapshot?on_conflict=owner")
                .header("Prefer", "resolution=merge-duplicates,return=minimal")
                .json(&json!({ "owner": cfg.user, "data": data, "updated_at": chrono::Utc::now().to_rfc3339() }))
                .send(),
        )?;
        // Requests applied more than a week ago are no longer needed.
        // `Z` form: no `+` that would need escaping in the URL.
        let cutoff = (chrono::Utc::now() - chrono::Duration::days(7)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let _ = self.rest(cfg, access, reqwest::Method::DELETE, &format!("nora_inbox?applied_at=lt.{cutoff}")).send();
        Ok(())
    }
}

// ---- snapshot -----------------------------------------------------------------

fn snapshot(db: &Db) -> db::DbResult<Value> {
    let today = Local::now().date_naive();
    let from = today - chrono::Duration::days(DAYS_BACK);
    let to = today + chrono::Duration::days(DAYS_AHEAD);
    let events: Vec<Value> = db
        .events_between(from, to)?
        .into_iter()
        .map(|e| {
            json!({
                "id": e.id,
                "occurrence": e.occurrence,
                "title": e.title,
                "start": e.start,
                "end": e.end,
                "all_day": e.all_day,
                "color": e.color,
                "location": e.location,
                "memo": e.memo,
                "cancelled": e.cancelled,
                "repeats": e.repeat.is_some(),
                "reminder": e.reminder,
                "tags": e.tags,
            })
        })
        .collect();
    let recent = db::now_ts() - DONE_KEEP_DAYS * 86_400;
    let all = db.todos()?;
    // Goals and pins (and a goal's steps) always go along, finished or not.
    let goal_ids: Vec<i64> = all.iter().filter(|t| t.kind == "goal").map(|t| t.id).collect();
    let todos: Vec<Value> = all
        .into_iter()
        .filter(|t| {
            t.kind != "task"
                || t.parent_id.is_some_and(|p| goal_ids.contains(&p))
                || !t.done
                || t.completed_at.is_some_and(|c| c >= recent)
        })
        .map(|t| {
            json!({
                "id": t.id,
                "group_id": t.group_id,
                "parent_id": t.parent_id,
                "title": t.title,
                "done": t.done,
                "due": t.due,
                "due_time": t.due_time,
                "kind": t.kind,
            })
        })
        .collect();
    let habits: Vec<Value> = db
        .routines()?
        .into_iter()
        .map(|r| json!({
            "id": r.id, "title": r.title, "group_id": r.group_id, "weekdays": r.weekdays, "active": r.active,
            "color": r.color, "target": r.target, "unit": r.unit, "created_at": r.created_at, "link": r.link,
        }))
        .collect();
    // A year of habit counts, for the week, today and the whole-record views.
    let habit_logs: Vec<Value> = db
        .habit_logs(today - chrono::Duration::days(HABIT_DAYS), today)?
        .into_iter()
        .map(|l| json!([l.habit_id, l.day, l.count]))
        .collect();
    let groups: Vec<Value> = db
        .todo_groups()?
        .into_iter()
        .map(|g| json!({ "id": g.id, "name": g.name, "color": g.color }))
        .collect();
    let (hfrom, hto) = (today - chrono::Duration::days(HEALTH_DAYS), today + chrono::Duration::days(HEALTH_DAYS));
    let health = json!({
        "goal": db.setting_or("health.goal", 2000i64),
        "weight": db.setting_or("health.weight", 60f64),
        "meals": db.meals_between(hfrom, hto)?,
        "workouts": db.workouts_between(hfrom, hto)?,
        // Steps per day from Samsung Health: [["YYYY-MM-DD", n], ...].
        "steps": db.steps_between(hfrom, today)?,
        // Every food logged so far with its latest calories, for filling them in.
        "foods": db.food_book()?.into_iter().take(800).map(|(n, k)| json!([n, k])).collect::<Vec<_>>(),
        // Favourite foods and workout routines, as the PC keeps them (JSON lists).
        "favorites": db.setting("health.favorites")?.and_then(|v| serde_json::from_str::<Value>(&v).ok()).unwrap_or(json!([])),
        "routines": db.setting("health.routines")?.and_then(|v| serde_json::from_str::<Value>(&v).ok()).unwrap_or(json!([])),
    });
    // Money book: from the first day of last month to a month ahead (planned payments).
    let this_month = today.with_day(1).unwrap_or(today);
    let mfrom = (this_month - chrono::Duration::days(1)).with_day(1).unwrap_or(this_month);
    let money = json!({
        "currency": db.setting("expense.currency")?.filter(|c| !c.is_empty()).unwrap_or_else(|| "KRW".into()),
        "budget": db.setting("expense.budget")?.and_then(|b| b.parse::<f64>().ok()).filter(|b| *b > 0.0),
        // Fixed monthly payments and which were ticked off (this month and last).
        "fixed": crate::fixed::list(db),
        // Card installments: each plan with the payments already recorded ("YYYY-MM" -> expense id).
        "installments": crate::installments::list(db),
        // "category" (grouped by category, in the PC's order) or "date" (by due day).
        "fixed_sort": db.setting("expense.fixedSort")?.unwrap_or_else(|| "category".into()),
        "fixed_paid": crate::fixed::paid(db)
            .into_iter()
            .filter(|(m, _)| m.as_str() >= mfrom.format("%Y-%m").to_string().as_str())
            .collect::<std::collections::BTreeMap<_, _>>(),
        // Fixed payments skipped for a month: { "YYYY-MM": ["<fixed id>", ...] }.
        "fixed_skipped": db
            .setting("expense.fixedSkipped")?
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .unwrap_or_else(|| json!({})),
        // The user's category list (renamed, re-iconed, hidden or added categories).
        "categories": db
            .setting("expense.categories")?
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .filter(Value::is_array)
            .unwrap_or_else(|| json!([])),
        // Monthly target per category (JSON object), set in the Budget tab.
        "category_budgets": db
            .setting("expense.categoryBudgets")?
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({})),
        "expenses": db.expenses_between(mfrom, today + chrono::Duration::days(31))?,
    });
    Ok(json!({
        "version": 1,
        "health": health,
        "money": money,
        "stickies": db.stickies()?,
        // First-time things; photos are shown from the storage bucket.
        "firsts": db.firsts()?.into_iter().map(|f| json!({
            "id": f.id, "title": f.title, "note": f.note, "category": f.category,
            "done": f.done, "done_on": f.done_on, "photo_key": f.photo_key,
        })).collect::<Vec<_>>(),
        "generated_at": chrono::Utc::now().to_rfc3339(),
        "today": today,
        "from": from,
        "to": to,
        "events": events,
        "tags": db.tags()?,
        "todo_groups": groups,
        "todos": todos,
        "habits": habits,
        "habit_logs": habit_logs,
    }))
}

// ---- inbox ------------------------------------------------------------------

#[derive(Deserialize)]
struct Steps {
    date: NaiveDate,
    steps: i64,
}

#[derive(Deserialize)]
struct Reorder {
    ids: Vec<i64>,
}

#[derive(Deserialize)]
struct HabitCount {
    id: i64,
    day: NaiveDate,
    count: i64,
}

#[derive(Deserialize)]
struct InboxItem {
    id: i64,
    kind: String,
    payload: Value,
}

#[derive(Deserialize)]
struct NewEvent {
    title: String,
    start_date: NaiveDate,
    end_date: Option<NaiveDate>,
    start_time: Option<String>,
    end_time: Option<String>,
    #[serde(default)]
    all_day: bool,
    #[serde(default)]
    location: String,
    #[serde(default)]
    memo: String,
    color: Option<u32>,
    reminder: Option<i64>,
    /// Tag ids in the order picked (the first gives the colour). `None` = leave as is.
    tags: Option<Vec<i64>>,
}

/// The picked tags that still exist on the PC, in order, without repeats.
fn known_tags(db: &Db, picked: &[i64]) -> Result<Vec<i64>, String> {
    let all = db.tags().map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for id in picked {
        if all.iter().any(|t| t.id == *id) && !out.contains(id) {
            out.push(*id);
        }
    }
    Ok(out)
}

/// Edit of an event shown on the phone. `occurrence` and `scope` matter only for repeating events.
#[derive(Deserialize)]
struct EditEvent {
    id: i64,
    occurrence: Option<NaiveDate>,
    #[serde(default = "scope_one")]
    scope: Scope,
    #[serde(flatten)]
    fields: NewEvent,
}

#[derive(Deserialize)]
struct RemoveEvent {
    id: i64,
    occurrence: Option<NaiveDate>,
    #[serde(default = "scope_one")]
    scope: Scope,
}

fn scope_one() -> Scope {
    Scope::One
}

/// Complete / not complete for an event shown on the phone.
#[derive(Deserialize)]
struct EventDone {
    id: i64,
    occurrence: Option<NaiveDate>,
    #[serde(default = "scope_one")]
    scope: Scope,
    done: bool,
}

#[derive(Deserialize)]
struct NewTodo {
    title: String,
    group_id: Option<i64>,
    due: Option<NaiveDate>,
    due_time: Option<String>,
    /// A step of a goal (or a sub-todo).
    #[serde(default)]
    parent_id: Option<i64>,
    /// `task`, `goal` or `pin`.
    #[serde(default)]
    kind: Option<String>,
}

#[derive(Deserialize)]
struct ById {
    id: i64,
}

#[derive(Deserialize)]
struct TodoDone {
    id: i64,
    done: bool,
}

#[derive(Deserialize)]
struct NewFirst {
    #[serde(default)]
    id: i64,
    title: String,
    #[serde(default)]
    note: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    done: bool,
    #[serde(default)]
    done_on: Option<NaiveDate>,
    /// Absent: keep the photo; "": remove it; else the new object path.
    #[serde(default)]
    photo_key: Option<String>,
}

fn parse<T: for<'de> Deserialize<'de>>(v: &Value) -> Result<T, String> {
    serde_json::from_value(v.clone()).map_err(|e| format!("잘못된 요청: {e}"))
}

fn time(s: &Option<String>) -> Option<NaiveTime> {
    s.as_deref().and_then(db::normalize_time).and_then(|t| NaiveTime::parse_from_str(&t, "%H:%M").ok())
}

/// Title and start/end from the phone's form fields (all-day end dates are inclusive).
fn event_times(n: &NewEvent) -> Result<(String, NaiveDateTime, NaiveDateTime), String> {
    let title = n.title.trim();
    if title.is_empty() {
        return Err("제목 없음".into());
    }
    let end_date = n.end_date.unwrap_or(n.start_date).max(n.start_date);
    let (start, end) = if n.all_day {
        (n.start_date.and_time(NaiveTime::MIN), end_date.and_time(NaiveTime::MIN))
    } else {
        let start = n.start_date.and_time(time(&n.start_time).unwrap_or(NaiveTime::from_hms_opt(9, 0, 0).unwrap()));
        let end = time(&n.end_time).map(|t| end_date.and_time(t)).filter(|e| *e > start);
        (start, end.unwrap_or(start + chrono::Duration::hours(1)))
    };
    Ok((title.into(), start, end))
}

/// The stored row of an event (not an expanded occurrence), or `None` if it is gone.
fn stored_event(db: &Db, id: i64) -> Result<Option<Event>, String> {
    let row = db
        .conn
        .query_row(
            "SELECT color, links, repeat, exdates, cancelled, tags FROM events WHERE id=?1",
            [id],
            |r| {
                Ok((
                    r.get::<_, u32>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, bool>(4)?,
                    r.get::<_, String>(5)?,
                ))
            },
        )
        .map(Some)
        .or_else(|e| if matches!(e, rusqlite::Error::QueryReturnedNoRows) { Ok(None) } else { Err(e) })
        .map_err(|e| e.to_string())?;
    Ok(row.map(|(color, links, repeat, exdates, cancelled, tags)| Event {
        id,
        title: String::new(),
        start: NaiveDateTime::MIN,
        end: NaiveDateTime::MIN,
        all_day: false,
        color,
        location: String::new(),
        links: links.lines().filter(|l| !l.trim().is_empty()).map(str::to_owned).collect(),
        memo: String::new(),
        repeat: repeat.and_then(|s| serde_json::from_str(&s).ok()),
        exdates: serde_json::from_str(&exdates).unwrap_or_default(),
        occurrence: None,
        cancelled,
        tags: serde_json::from_str(&tags).unwrap_or_default(),
        reminder: None,
    }))
}

fn apply(db: &Db, item: &InboxItem) -> Result<(), String> {
    match item.kind.as_str() {
        "add_event" => {
            let n: NewEvent = parse(&item.payload)?;
            let (title, start, end) = event_times(&n)?;
            let event = Event {
                id: 0,
                title,
                start,
                end,
                all_day: n.all_day,
                color: n.color.unwrap_or(DEFAULT_COLOR),
                location: n.location.trim().into(),
                links: vec![],
                memo: n.memo,
                repeat: None,
                exdates: vec![],
                occurrence: None,
                cancelled: false,
                tags: known_tags(db, n.tags.as_deref().unwrap_or(&[]))?,
                reminder: n.reminder.filter(|m| *m >= 0),
            };
            db.save_event(&event, Scope::All).map(|_| ()).map_err(|e| e.to_string())
        }
        "update_event" => {
            let edit: EditEvent = parse(&item.payload)?;
            let Some(stored) = stored_event(db, edit.id)? else {
                return Err("PC에서 이미 삭제된 일정".into());
            };
            let n = edit.fields;
            let (title, start, end) = event_times(&n)?;
            let event = Event {
                id: edit.id,
                title,
                start,
                end,
                all_day: n.all_day,
                color: n.color.unwrap_or(stored.color),
                location: n.location.trim().into(),
                memo: n.memo,
                reminder: n.reminder.filter(|m| *m >= 0),
                occurrence: edit.occurrence.filter(|_| stored.repeat.is_some()),
                tags: match &n.tags { Some(t) => known_tags(db, t)?, None => stored.tags.clone() },
                ..stored
            };
            db.save_event(&event, edit.scope).map(|_| ()).map_err(|e| e.to_string())
        }
        "delete_event" => {
            let r: RemoveEvent = parse(&item.payload)?;
            db.delete_event(r.id, r.occurrence, r.scope).map(|_| ()).map_err(|e| e.to_string())
        }
        "set_event_done" => {
            let r: EventDone = parse(&item.payload)?;
            match db.set_event_done(r.id, r.occurrence, r.scope, r.done) {
                Ok(true) => Ok(()),
                Ok(false) => Err("PC에서 이미 삭제된 일정".into()),
                Err(e) => Err(e.to_string()),
            }
        }
        "add_todo" => {
            let n: NewTodo = parse(&item.payload)?;
            let title = n.title.trim();
            if title.is_empty() {
                return Err("제목 없음".into());
            }
            // A group deleted on the PC in the meantime: add it ungrouped instead of failing.
            let group = n.group_id.filter(|g| db.todo_groups().map(|gs| gs.iter().any(|x| x.id == *g)).unwrap_or(false));
            let todos = db.todos().map_err(|e| e.to_string())?;
            let parent = match n.parent_id {
                Some(p) => Some(todos.iter().find(|t| t.id == p).ok_or("상위 항목 없음")?),
                None => None,
            };
            let group = parent.map_or(group, |p| p.group_id);
            let id = db
                .add_todo(group, parent.map(|p| p.id), title, n.due, n.due_time.as_deref())
                .map_err(|e| e.to_string())?;
            match n.kind.as_deref() {
                Some(k) if k != "task" && parent.is_none() => db.set_todo_kind(id, k).map_err(|e| e.to_string()),
                _ => Ok(()),
            }
        }
        "habit_count" => {
            let n: HabitCount = parse(&item.payload)?;
            db.set_habit_count(n.id, n.day, n.count).map_err(|e| e.to_string())
        }
        "save_habit" => {
            let r: crate::routines::Routine = parse(&item.payload)?;
            // An older phone page doesn't know about links: keep the stored one.
            let mut r = r;
            if item.payload.get("link").is_none() {
                r.link = db.routines().map_err(|e| e.to_string())?.into_iter().find(|x| x.id == r.id).map(|x| x.link).unwrap_or_default();
            }
            let title = r.title.trim().to_owned();
            if title.is_empty() {
                return Err("제목 없음".into());
            }
            let group = r.group_id.filter(|g| db.todo_groups().map(|gs| gs.iter().any(|x| x.id == *g)).unwrap_or(false));
            // Edits keep the PC's order and created time; a habit deleted meanwhile isn't brought back.
            if r.id != 0 && !db.routines().map_err(|e| e.to_string())?.iter().any(|x| x.id == r.id) {
                return Err("없는 습관".into());
            }
            db.save_routine(&crate::routines::Routine { title, group_id: group, ..r }).map(|_| ()).map_err(|e| e.to_string())
        }
        "reorder_habits" => {
            let r: Reorder = parse(&item.payload)?;
            db.reorder_routines(&r.ids).map_err(|e| e.to_string())
        }
        "delete_habit" => {
            let r: ById = parse(&item.payload)?;
            db.delete_routine(r.id).map_err(|e| e.to_string())
        }
        "delete_todo" => {
            let r: ById = parse(&item.payload)?;
            db.delete_todo(r.id).map_err(|e| e.to_string())
        }
        "set_todo_done" => {
            let n: TodoDone = parse(&item.payload)?;
            db.set_todo_done(n.id, n.done).map_err(|e| e.to_string())
        }
        "save_meal" => {
            let mut m: Meal = parse::<Meal>(&item.payload)?.checked()?;
            // From Samsung Health: the same record again updates the meal it made.
            if let Some(hc) = m.hc_id.clone().filter(|h| !h.is_empty()) {
                m.id = db.id_by_hc("meals", &hc).map_err(|e| e.to_string())?.unwrap_or(0);
                // Samsung Health only names the meal ("점심"): a name or meal slot set in Holmes stays.
                if m.id != 0 {
                    if let Some(old) = db.meal(m.id).map_err(|e| e.to_string())? {
                        m.name = old.name;
                        m.slot = old.slot;
                    }
                }
            }
            db.save_meal(&m).map(|_| ()).map_err(|e| e.to_string())
        }
        "delete_meal" => {
            let r: ById = parse(&item.payload)?;
            db.delete_meal(r.id).map(|_| ()).map_err(|e| e.to_string())
        }
        "save_workout" => {
            let mut payload = item.payload.clone();
            // Calories left out (Samsung Health had none): the usual estimate.
            if payload.get("kcal").map_or(true, |k| k.is_null()) {
                let kind = payload["kind"].as_str().unwrap_or("").to_owned();
                let minutes = payload["minutes"].as_i64().unwrap_or(0);
                payload["kcal"] = health::estimate_burn(&kind, minutes, db.setting_or("health.weight", 60f64)).into();
            }
            let mut w: Workout = parse(&payload)?;
            if let Some(hc) = w.hc_id.clone().filter(|h| !h.is_empty()) {
                w.id = db.id_by_hc("workouts", &hc).map_err(|e| e.to_string())?.unwrap_or(0);
            }
            if w.kind.trim().is_empty() || !(1..=health::MAX_MINUTES).contains(&w.minutes) || !(0..=health::MAX_KCAL).contains(&w.kcal) {
                return Err("운동 정보 오류".into());
            }
            db.save_workout(&Workout { note: w.note.trim().into(), ..w }).map(|_| ()).map_err(|e| e.to_string())
        }
        "set_steps" => {
            let s: Steps = parse(&item.payload)?;
            if !(0..=health::MAX_STEPS).contains(&s.steps) {
                return Err("걸음 수 오류".into());
            }
            db.set_steps(s.date, s.steps).map_err(|e| e.to_string())
        }
        "delete_workout" => {
            let r: ById = parse(&item.payload)?;
            db.delete_workout(r.id).map(|_| ()).map_err(|e| e.to_string())
        }
        "save_expense" => {
            let mut x: Expense = parse(&item.payload)?;
            if !x.amount.is_finite() || x.amount <= 0.0 || x.amount > 1e12 {
                return Err("금액 확인 필요".into());
            }
            if !Expense::KINDS.contains(&x.kind.as_str()) || x.category.trim().is_empty() {
                return Err("가계부 항목 오류".into());
            }
            x.note = x.note.trim().into();
            db.save_expense(&x).map(|_| ()).map_err(|e| e.to_string())
        }
        "save_first" => {
            let n: NewFirst = parse(&item.payload)?;
            let title = n.title.trim();
            if title.is_empty() {
                return Err("제목 없음".into());
            }
            let old = if n.id > 0 { Some(db.first(n.id).map_err(|e| e.to_string())?.ok_or("없는 항목")?) } else { None };
            let key = match n.photo_key {
                Some(k) if !k.is_empty() => Some(k),
                Some(_) => None, // "" removes the photo
                None => old.as_ref().and_then(|o| o.photo_key.clone()),
            };
            let photo = if key == old.as_ref().and_then(|o| o.photo_key.clone()) { old.as_ref().and_then(|o| o.photo.clone()) } else { None };
            let first = crate::firsts::First {
                id: n.id, title: title.into(), note: n.note, category: n.category, done: n.done, done_on: n.done_on,
                photo, photo_key: key,
            };
            db.save_first(&first).map(|_| ()).map_err(|e| e.to_string())
        }
        "delete_first" => {
            let r: ById = parse(&item.payload)?;
            db.delete_first(r.id).map_err(|e| e.to_string())
        }
        "add_sticky" => {
            #[derive(Deserialize)]
            struct NewSticky {
                text: String,
                color: Option<u32>,
            }
            let n: NewSticky = parse(&item.payload)?;
            let text = crate::stickies::clean(&n.text).ok_or("메모 내용 없음")?;
            db.add_sticky(&text, n.color.unwrap_or(STICKY_COLOR)).map(|_| ()).map_err(|e| e.to_string())
        }
        "delete_sticky" => {
            let r: ById = parse(&item.payload)?;
            db.delete_sticky(r.id).map_err(|e| e.to_string())
        }
        "pay_fixed" | "unpay_fixed" => {
            #[derive(Deserialize)]
            struct FixedMonth {
                id: String,
                month: String,
            }
            let r: FixedMonth = parse(&item.payload)?;
            if item.kind == "pay_fixed" { crate::fixed::pay(db, &r.id, &r.month).map(|_| ()) } else { crate::fixed::unpay(db, &r.id, &r.month) }
        }
        "add_installment" => {
            let plan: crate::installments::Installment = parse(&item.payload)?;
            crate::installments::add(db, plan, chrono::Local::now().date_naive()).map(|_| ())
        }
        "delete_expense" => {
            let r: ById = parse(&item.payload)?;
            db.delete_expense(r.id).map(|_| ()).map_err(|e| e.to_string())
        }
        other => Err(format!("알 수 없는 요청: {other}")),
    }
}

// ---- HTTP -------------------------------------------------------------------

#[derive(Deserialize)]
struct Session {
    access_token: String,
    refresh_token: String,
    #[serde(default = "default_expiry")]
    expires_in: u64,
    user: SessionUser,
}

#[derive(Deserialize)]
struct SessionUser {
    id: String,
}

fn default_expiry() -> u64 {
    3600
}

fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent(concat!("NoraSchedule/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())
}

fn auth_request(client: &reqwest::blocking::Client, url: &str, anon: &str, grant: &str, body: Value) -> Result<Session, String> {
    let response = check(
        client
            .post(format!("{url}/auth/v1/token?grant_type={grant}"))
            .header("apikey", anon)
            .json(&body)
            .send(),
    )?;
    response.json().map_err(|e| e.to_string())
}

/// Turns transport errors and non-2xx answers into readable messages.
fn check(result: reqwest::Result<reqwest::blocking::Response>) -> Result<reqwest::blocking::Response, String> {
    let response = result.map_err(|e| format!("연결 실패: {e}"))?;
    if response.status().is_success() {
        return Ok(response);
    }
    let status = response.status();
    let body = response.text().unwrap_or_default();
    let message = serde_json::from_str::<Value>(&body)
        .ok()
        .and_then(|v| {
            ["msg", "message", "error_description", "error"]
                .iter()
                .find_map(|k| v.get(*k).and_then(|m| m.as_str()).map(str::to_owned))
        })
        .unwrap_or(body);
    Err(format!("{status}: {message}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Tag;

    fn temp_db() -> Db {
        let path = std::env::temp_dir().join(format!("nora-cloud-test-{}.sqlite3", std::process::id() as u128 * 1000 + rand_suffix()));
        let _ = std::fs::remove_file(&path);
        Db::open(&path).unwrap()
    }

    fn rand_suffix() -> u128 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos() as u128
    }

    fn item(kind: &str, payload: Value) -> InboxItem {
        InboxItem { id: 1, kind: kind.into(), payload }
    }

    #[test]
    fn phone_firsts() {
        let db = temp_db();
        apply(&db, &item("save_first", json!({ "title": "미역국 끓이기", "category": "음식" }))).unwrap();
        let f = db.firsts().unwrap().remove(0);
        assert!(!f.done);
        apply(&db, &item("save_first", json!({ "id": f.id, "title": "미역국 끓이기", "done": true, "done_on": "2027-01-03", "photo_key": "u/x.jpg" }))).unwrap();
        let f = db.first(f.id).unwrap().unwrap();
        assert_eq!((f.done, f.done_on.map(|d| d.to_string()), f.photo_key.as_deref()), (true, Some("2027-01-03".into()), Some("u/x.jpg")));
        // Editing the text keeps the photo.
        apply(&db, &item("save_first", json!({ "id": f.id, "title": "미역국", "done": true, "done_on": "2027-01-03" }))).unwrap();
        assert_eq!(db.first(f.id).unwrap().unwrap().photo_key.as_deref(), Some("u/x.jpg"));
        assert_eq!(snapshot(&db).unwrap()["firsts"][0]["title"], "미역국");
        apply(&db, &item("delete_first", json!({ "id": f.id }))).unwrap();
        assert!(db.firsts().unwrap().is_empty());
    }

    /// Every request kind the PC applies must be allowed by the inbox table's check in
    /// mobile/supabase.sql (a missing one is refused by Supabase before the PC ever sees it).
    #[test]
    fn supabase_allows_every_kind() {
        let sql = include_str!("../../mobile/supabase.sql");
        let check = sql.rsplit("nora_inbox_kind_check").next().unwrap();
        let src = include_str!("cloud.rs");
        let body = src.split("fn apply(").nth(1).unwrap().split("\n}\n").next().unwrap();
        for line in body.lines().filter(|l| l.starts_with("        \"") && l.trim_end().ends_with("=> {")) {
            for kind in line.split('"').skip(1).step_by(2) {
                assert!(check.contains(&format!("'{kind}'")), "{kind} missing from the kind check in mobile/supabase.sql");
            }
        }
    }

    #[test]
    fn samsung_health_records_come_in_once() {
        let db = temp_db();
        let meal = json!({ "id": 0, "date": "2027-01-03", "slot": "lunch", "name": "비빔밥", "kcal": 600, "eaten": true, "hc_id": "m-1" });
        apply(&db, &item("save_meal", meal.clone())).unwrap();
        let mut again = meal.clone();
        again["kcal"] = 650.into();
        apply(&db, &item("save_meal", again)).unwrap();
        let day = NaiveDate::from_ymd_opt(2027, 1, 3).unwrap();
        let meals = db.meals_between(day, day).unwrap();
        assert_eq!((meals.len(), meals[0].kcal), (1, 650));
        // Renamed in Holmes, then changed in Samsung Health: the name stays, the numbers follow.
        db.save_meal(&Meal { name: "비빔밥, 된장국".into(), ..meals[0].clone() }).unwrap();
        let mut third = meal.clone();
        third["kcal"] = 700.into();
        apply(&db, &item("save_meal", third)).unwrap();
        let meals = db.meals_between(day, day).unwrap();
        assert_eq!((meals[0].name.as_str(), meals[0].kcal), ("비빔밥, 된장국", 700));
        let w = json!({ "id": 0, "date": "2027-01-03", "kind": "running", "minutes": 30, "note": "삼성헬스", "hc_id": "w-1" });
        apply(&db, &item("save_workout", w.clone())).unwrap();
        apply(&db, &item("save_workout", w)).unwrap();
        let ws = db.workouts_between(day, day).unwrap();
        assert_eq!(ws.len(), 1);
        assert!(ws[0].kcal > 0, "estimated");
        apply(&db, &item("set_steps", json!({ "date": "2027-01-03", "steps": 4000 }))).unwrap();
        apply(&db, &item("set_steps", json!({ "date": "2027-01-03", "steps": 8123 }))).unwrap();
        assert_eq!(db.steps_between(day, day).unwrap(), [("2027-01-03".to_string(), 8123)]);
        assert!(apply(&db, &item("set_steps", json!({ "date": "2027-01-03", "steps": -1 }))).is_err());
    }

    #[test]
    fn phone_habits() {
        let db = temp_db();
        apply(&db, &item("save_habit", json!({ "id": 0, "title": "물", "target": 8, "unit": "잔", "color": 0xbfe3ee }))).unwrap();
        let h = db.routines().unwrap().remove(0);
        assert_eq!((h.target, h.color), (8, Some(0xbfe3ee)));
        apply(&db, &item("habit_count", json!({ "id": h.id, "day": "2027-01-03", "count": 3 }))).unwrap();
        apply(&db, &item("save_habit", json!({ "id": h.id, "title": "물 마시기", "target": 8, "weekdays": [1, 3] }))).unwrap();
        assert!(apply(&db, &item("save_habit", json!({ "id": 999, "title": "x" }))).is_err());
        let snap = snapshot(&db).unwrap();
        assert_eq!(snap["habits"][0]["title"], "물 마시기");
        assert_eq!(snap["habits"].as_array().unwrap().len(), 1);
        apply(&db, &item("save_habit", json!({ "id": 0, "title": "일기" }))).unwrap();
        let second = db.routines().unwrap()[1].id;
        apply(&db, &item("reorder_habits", json!({ "ids": [second, h.id] }))).unwrap();
        assert_eq!(snapshot(&db).unwrap()["habits"][0]["title"], "일기");
        apply(&db, &item("delete_habit", json!({ "id": second }))).unwrap();
        apply(&db, &item("delete_habit", json!({ "id": h.id }))).unwrap();
        assert!(db.routines().unwrap().is_empty());
    }

    #[test]
    fn phone_goals_steps_and_pins() {
        let db = temp_db();
        apply(&db, &item("add_todo", json!({ "title": "자격증", "kind": "goal", "due": "2027-02-28" }))).unwrap();
        apply(&db, &item("add_todo", json!({ "title": "쉬기", "kind": "pin" }))).unwrap();
        let goal = db.todos().unwrap().into_iter().find(|t| t.title == "자격증").unwrap();
        assert_eq!(goal.kind, "goal");
        apply(&db, &item("add_todo", json!({ "title": "기출", "parent_id": goal.id, "kind": "goal" }))).unwrap();
        assert!(apply(&db, &item("add_todo", json!({ "title": "x", "parent_id": 9999 }))).is_err());
        let step = db.todos().unwrap().into_iter().find(|t| t.title == "기출").unwrap();
        assert_eq!((step.parent_id, step.kind.as_str()), (Some(goal.id), "task"));
        // Finished goals stay in the snapshot.
        db.set_todo_done(goal.id, true).unwrap();
        db.conn.execute("UPDATE todos SET completed_at = 1 WHERE id IN (?1, ?2)", [goal.id, step.id]).unwrap();
        let snap = snapshot(&db).unwrap();
        let titles: Vec<&str> = snap["todos"].as_array().unwrap().iter().map(|t| t["title"].as_str().unwrap()).collect();
        assert!(titles.contains(&"자격증") && titles.contains(&"기출") && titles.contains(&"쉬기"));
        apply(&db, &item("delete_todo", json!({ "id": goal.id }))).unwrap();
        assert!(db.todos().unwrap().iter().all(|t| t.title != "자격증" && t.title != "기출"));
    }

    #[test]
    fn phone_events_keep_their_tags() {
        let db = temp_db();
        let today = Local::now().date_naive();
        let a = db.save_tag(&Tag { id: 0, name: "공부".into(), color: 0x4aa8ff, category: String::new() }).unwrap();
        let b = db.save_tag(&Tag { id: 0, name: "약속".into(), color: 0xff8800, category: String::new() }).unwrap();
        apply(&db, &item("add_event", json!({ "title": "학원", "start_date": today, "tags": [b, 9999, a, b] }))).unwrap();
        let snap = snapshot(&db).unwrap();
        assert_eq!(snap["tags"].as_array().unwrap().len(), 2);
        let e = snap["events"][0].clone();
        assert_eq!(e["tags"], json!([b, a]));
        let id = e["id"].as_i64().unwrap();
        // Leaving tags out keeps them; an empty list clears them.
        apply(&db, &item("update_event", json!({ "id": id, "title": "학원2", "start_date": today }))).unwrap();
        assert_eq!(snapshot(&db).unwrap()["events"][0]["tags"], json!([b, a]));
        apply(&db, &item("update_event", json!({ "id": id, "title": "학원3", "start_date": today, "tags": [] }))).unwrap();
        assert_eq!(snapshot(&db).unwrap()["events"][0]["tags"], json!([]));
    }

    #[test]
    fn phone_requests_reach_the_database() {
        let db = temp_db();
        let today = Local::now().date_naive();
        apply(&db, &item("add_event", json!({ "title": " 세션 ", "start_date": today, "start_time": "20:00", "end_time": "23:30" }))).unwrap();
        apply(&db, &item("add_event", json!({ "title": "여행", "start_date": today, "end_date": today + chrono::Duration::days(2), "all_day": true }))).unwrap();
        // End before start falls back to one hour.
        apply(&db, &item("add_event", json!({ "title": "짧게", "start_date": today, "start_time": "10:00", "end_time": "09:00" }))).unwrap();
        assert!(apply(&db, &item("add_event", json!({ "title": "  ", "start_date": today }))).is_err());

        let group = db.add_todo_group("공부", 0x4aa8ff).unwrap();
        apply(&db, &item("add_todo", json!({ "title": "컴활 기출", "group_id": group, "due": today, "due_time": "18:00" }))).unwrap();
        apply(&db, &item("add_todo", json!({ "title": "없는 그룹", "group_id": 9999 }))).unwrap();

        let snap = snapshot(&db).unwrap();
        let events = snap["events"].as_array().unwrap();
        assert!(events.iter().any(|e| e["title"] == "세션" && e["start"].as_str().unwrap().ends_with("20:00:00")));
        let short = events.iter().find(|e| e["title"] == "짧게").unwrap();
        assert!(short["end"].as_str().unwrap().ends_with("11:00:00"));
        let todos = snap["todos"].as_array().unwrap();
        let t = todos.iter().find(|t| t["title"] == "컴활 기출").unwrap();
        assert_eq!(t["group_id"], group);
        assert_eq!(t["due_time"], "18:00");
        assert!(todos.iter().find(|t| t["title"] == "없는 그룹").unwrap()["group_id"].is_null());

        let id = t["id"].as_i64().unwrap();
        apply(&db, &item("set_todo_done", json!({ "id": id, "done": true }))).unwrap();
        let snap = snapshot(&db).unwrap();
        assert_eq!(snap["todos"].as_array().unwrap().iter().find(|t| t["id"] == id).unwrap()["done"], true);
        assert!(apply(&db, &item("delete_everything", json!({}))).is_err());
    }

    #[test]
    fn phone_edits_and_deletes_events() {
        let db = temp_db();
        let today = Local::now().date_naive();
        apply(&db, &item("add_event", json!({ "title": "원래", "start_date": today, "start_time": "10:00", "end_time": "11:00" }))).unwrap();
        let id = snapshot(&db).unwrap()["events"][0]["id"].as_i64().unwrap();
        apply(&db, &item("update_event", json!({ "id": id, "title": "바뀜", "start_date": today, "start_time": "14:00", "end_time": "15:30", "location": "카페" }))).unwrap();
        let e = snapshot(&db).unwrap()["events"][0].clone();
        assert_eq!(e["title"], "바뀜");
        assert!(e["start"].as_str().unwrap().ends_with("14:00:00"));
        assert_eq!(e["location"], "카페");
        apply(&db, &item("delete_event", json!({ "id": id }))).unwrap();
        assert!(snapshot(&db).unwrap()["events"].as_array().unwrap().is_empty());
        assert!(apply(&db, &item("update_event", json!({ "id": id, "title": "x", "start_date": today }))).is_err());

        // Repeating series: edit one occurrence, then delete another one only.
        let series = Event {
            id: 0, title: "매일".into(), start: today.and_hms_opt(8, 0, 0).unwrap(), end: today.and_hms_opt(9, 0, 0).unwrap(),
            all_day: false, color: DEFAULT_COLOR, location: String::new(), links: vec![], memo: String::new(),
            repeat: serde_json::from_value(json!({ "freq": "daily", "interval": 1 })).ok(),
            exdates: vec![], occurrence: None, cancelled: false, tags: vec![], reminder: None,
        };
        assert!(series.repeat.is_some(), "repeat json format");
        let sid = db.save_event(&series, Scope::All).unwrap();
        let day2 = today + chrono::Duration::days(1);
        let day3 = today + chrono::Duration::days(2);
        apply(&db, &item("update_event", json!({ "id": sid, "occurrence": day2, "scope": "one", "title": "하루만", "start_date": day2, "start_time": "12:00", "end_time": "13:00" }))).unwrap();
        apply(&db, &item("delete_event", json!({ "id": sid, "occurrence": day3, "scope": "one" }))).unwrap();
        let evs: Vec<Value> = snapshot(&db).unwrap()["events"].as_array().unwrap().clone();
        let on = |d: NaiveDate| evs.iter().filter(|e| e["start"].as_str().unwrap().starts_with(&d.to_string())).cloned().collect::<Vec<_>>();
        assert_eq!(on(today)[0]["title"], "매일");
        assert_eq!(on(day2).len(), 1);
        assert_eq!(on(day2)[0]["title"], "하루만");
        assert!(on(day3).is_empty());

        // Complete: a single event, then one day of the series, then the whole series.
        apply(&db, &item("add_event", json!({ "title": "병원", "start_date": today, "start_time": "15:00" }))).unwrap();
        let single = db.events_between(today, today).unwrap().into_iter().find(|e| e.title == "병원").unwrap().id;
        let single_done = |db: &Db| db.events_between(today, today).unwrap().iter().find(|e| e.id == single).unwrap().cancelled;
        apply(&db, &item("set_event_done", json!({ "id": single, "done": true }))).unwrap();
        assert!(single_done(&db));
        apply(&db, &item("set_event_done", json!({ "id": single, "done": false }))).unwrap();
        assert!(!single_done(&db));
        let day4 = today + chrono::Duration::days(3);
        let day5 = today + chrono::Duration::days(4);
        apply(&db, &item("set_event_done", json!({ "id": sid, "occurrence": day4, "scope": "one", "done": true }))).unwrap();
        let d4 = db.events_between(day4, day4).unwrap();
        assert_eq!(d4.len(), 1);
        assert!(d4[0].cancelled && d4[0].repeat.is_none() && d4[0].title == "매일");
        assert_eq!(d4[0].start, day4.and_hms_opt(8, 0, 0).unwrap());
        assert!(!db.events_between(day5, day5).unwrap()[0].cancelled);
        // A day already removed from the series is reported, not recreated.
        assert!(apply(&db, &item("set_event_done", json!({ "id": sid, "occurrence": day3, "scope": "one", "done": true }))).is_err());
        assert!(db.events_between(day3, day3).unwrap().is_empty());
        apply(&db, &item("set_event_done", json!({ "id": sid, "occurrence": day5, "scope": "all", "done": true }))).unwrap();
        assert!(db.events_between(day5, day5).unwrap()[0].cancelled);
        assert!(apply(&db, &item("set_event_done", json!({ "id": 987654, "done": true }))).is_err());
    }

    #[test]
    fn phone_logs_meals_and_workouts() {
        let db = temp_db();
        let today = Local::now().date_naive();
        apply(&db, &item("save_meal", json!({ "id": 0, "date": today, "slot": "lunch", "name": "제육", "kcal": 750, "eaten": false }))).unwrap();
        assert!(apply(&db, &item("save_meal", json!({ "id": 0, "date": today, "slot": "brunch", "name": "x", "kcal": 1, "eaten": true }))).is_err());
        let meal = snapshot(&db).unwrap()["health"]["meals"][0].clone();
        assert_eq!(meal["name"], "제육");
        let id = meal["id"].as_i64().unwrap();
        apply(&db, &item("save_meal", json!({ "id": id, "date": today, "slot": "lunch", "name": "제육", "kcal": 750, "eaten": true }))).unwrap();
        assert_eq!(snapshot(&db).unwrap()["health"]["meals"][0]["eaten"], true);
        apply(&db, &item("save_meal", json!({ "id": id, "date": today, "slot": "lunch", "name": "제육", "kcal": 750, "eaten": true, "carbs": 80, "protein": 35.5, "fat": 28 }))).unwrap();
        let meal = snapshot(&db).unwrap()["health"]["meals"][0].clone();
        assert_eq!((meal["carbs"].as_f64(), meal["protein"].as_f64(), meal["fat"].as_f64()), (Some(80.0), Some(35.5), Some(28.0)));
        assert!(apply(&db, &item("save_meal", json!({ "id": id, "date": today, "slot": "lunch", "name": "제육", "kcal": 750, "eaten": true, "fat": -3 }))).is_err());
        apply(&db, &item("save_workout", json!({ "id": 0, "date": today, "kind": "walking", "minutes": 40, "kcal": 140, "note": "" }))).unwrap();
        assert!(apply(&db, &item("save_workout", json!({ "id": 0, "date": today, "kind": "walking", "minutes": 0, "kcal": 0, "note": "" }))).is_err());
        let snap = snapshot(&db).unwrap();
        assert_eq!(snap["health"]["workouts"][0]["minutes"], 40);
        assert_eq!(snap["health"]["goal"], 2000);
        apply(&db, &item("delete_meal", json!({ "id": id }))).unwrap();
        let wid = snap["health"]["workouts"][0]["id"].as_i64().unwrap();
        apply(&db, &item("delete_workout", json!({ "id": wid }))).unwrap();
        let snap = snapshot(&db).unwrap();
        assert!(snap["health"]["meals"].as_array().unwrap().is_empty());
        assert!(snap["health"]["workouts"].as_array().unwrap().is_empty());
    }

    #[test]
    fn phone_keeps_the_money_book() {
        let db = temp_db();
        let today = Local::now().date_naive();
        apply(&db, &item("save_expense", json!({ "id": 0, "amount": 4500, "category": "cafe", "date": today, "note": "라떼", "kind": "expense" }))).unwrap();
        apply(&db, &item("save_expense", json!({ "id": 0, "amount": 300000, "category": "commission", "date": today, "note": "", "kind": "income" }))).unwrap();
        assert!(apply(&db, &item("save_expense", json!({ "id": 0, "amount": 0, "category": "food", "date": today, "note": "", "kind": "expense" }))).is_err());
        assert!(apply(&db, &item("save_expense", json!({ "id": 0, "amount": 10, "category": "food", "date": today, "note": "", "kind": "gift" }))).is_err());
        let snap = snapshot(&db).unwrap();
        assert_eq!(snap["money"]["currency"], "KRW");
        let list = snap["money"]["expenses"].as_array().unwrap();
        assert_eq!(list.len(), 2);
        let latte = list.iter().find(|x| x["note"] == "라떼").unwrap();
        let id = latte["id"].as_i64().unwrap();
        apply(&db, &item("save_expense", json!({ "id": id, "amount": 5000, "category": "cafe", "date": today, "note": "라떼 큰거", "kind": "expense" }))).unwrap();
        apply(&db, &item("delete_expense", json!({ "id": id }))).unwrap();
        assert_eq!(snapshot(&db).unwrap()["money"]["expenses"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn old_palette_colors_become_pastel_once() {
        let path = std::env::temp_dir().join(format!("nora-pastel-{}.sqlite3", rand_suffix()));
        let _ = std::fs::remove_file(&path);
        {
            let db = Db::open(&path).unwrap();
            // Pretend this database predates the pastel palette.
            db.conn.execute("DELETE FROM settings WHERE key='palette.v3'", []).unwrap();
            db.conn.execute("INSERT INTO todo_groups(name, color) VALUES('a', ?1), ('b', 1193046)", [0x34c38fu32]).unwrap();
        }
        let db = Db::open(&path).unwrap();
        let colors: Vec<u32> = db.todo_groups().unwrap().iter().map(|g| g.color).collect();
        assert_eq!(colors, vec![0xc4e3cc, 1193046]);
        // A color picked later that happens to equal an old value is left alone.
        db.conn.execute("UPDATE todo_groups SET color=?1 WHERE name='b'", [0x34c38fu32]).unwrap();
        drop(db);
        let db = Db::open(&path).unwrap();
        assert!(db.todo_groups().unwrap().iter().any(|g| g.color == 0x34c38f));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn phone_adds_and_removes_one_line_notes() {
        let db = temp_db();
        apply(&db, &item("add_sticky", json!({ "text": "  우유 사기  " }))).unwrap();
        apply(&db, &item("add_sticky", json!({ "text": "세션 BGM 확인", "color": 0xc3c8f4u32 }))).unwrap();
        assert!(apply(&db, &item("add_sticky", json!({ "text": "   " }))).is_err());
        let list = snapshot(&db).unwrap()["stickies"].as_array().unwrap().clone();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0]["text"], "세션 BGM 확인"); // newest first
        assert_eq!(list[1]["text"], "우유 사기");
        assert_eq!(list[1]["color"], STICKY_COLOR);
        db.reorder_stickies(&[list[1]["id"].as_i64().unwrap(), list[0]["id"].as_i64().unwrap()]).unwrap();
        assert_eq!(db.stickies().unwrap()[0].text, "우유 사기");
        apply(&db, &item("delete_sticky", json!({ "id": list[1]["id"] }))).unwrap();
        assert_eq!(db.stickies().unwrap().len(), 1);
    }

    #[test]
    fn fixed_expenses_ticked_off_from_the_phone() {
        let db = temp_db();
        let fixed = json!([{ "id": "roll20", "name": "Roll20 Pro", "amount": 13000, "category": "bills", "day": 31 }]);
        db.set_setting(crate::fixed::KEY_LIST, &fixed.to_string()).unwrap();
        apply(&db, &item("pay_fixed", json!({ "id": "roll20", "month": "2026-11" }))).unwrap();
        apply(&db, &item("pay_fixed", json!({ "id": "roll20", "month": "2026-11" }))).unwrap(); // twice: still one record
        let rows = db.expenses_between(NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(), NaiveDate::from_ymd_opt(2026, 11, 30).unwrap()).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].note, "Roll20 Pro");
        assert_eq!(rows[0].date, NaiveDate::from_ymd_opt(2026, 11, 30).unwrap()); // day 31 → Nov 30
        assert_eq!(crate::fixed::paid(&db)["2026-11"]["roll20"], rows[0].id);
        apply(&db, &item("unpay_fixed", json!({ "id": "roll20", "month": "2026-11" }))).unwrap();
        assert!(db.expenses_between(NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(), NaiveDate::from_ymd_opt(2026, 11, 30).unwrap()).unwrap().is_empty());
        assert!(crate::fixed::paid(&db).get("2026-11").is_none());
        assert!(apply(&db, &item("pay_fixed", json!({ "id": "gone", "month": "2026-11" }))).is_err());
        apply(&db, &item("add_installment", json!({ "id": "", "name": "맥북", "total": 1800000, "months": 12, "category": "shopping", "bought": "2026-12-22" }))).unwrap();
        let plan = snapshot(&db).unwrap()["money"]["installments"][0].clone();
        assert_eq!((plan["name"].as_str(), plan["months"].as_u64()), (Some("맥북"), Some(12)));
        assert!(apply(&db, &item("add_installment", json!({ "id": "", "name": "x", "total": 1000, "months": 1, "category": "shopping", "bought": "2026-12-22" }))).is_err());
    }
}
