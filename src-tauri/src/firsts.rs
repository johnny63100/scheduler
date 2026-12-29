//! "처음 100": first-time things — ones done (with an optional photo) and ones to try.
//! A photo lives in the images folder (`photo`) and, once phone sync is on, also in the
//! `firsts` storage bucket (`photo_key`) so the phone can show it. Either side may be filled
//! in by the sync thread: it uploads local photos and downloads ones added on the phone.

use chrono::NaiveDate;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::db::{Db, DbResult, now_ts};

pub const MAX_TITLE: usize = 200;
pub const MAX_NOTE: usize = 2000;
/// Storage keys of removed photos, still to be deleted from the bucket (JSON list).
pub const KEY_TRASH: &str = "firsts.trash";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct First {
    pub id: i64,
    pub title: String,
    #[serde(default)]
    pub note: String,
    /// One of the idea fields (음식, 장소, 배움, 사람, 도전, 취미) or empty.
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub done: bool,
    #[serde(default)]
    pub done_on: Option<NaiveDate>,
    /// Image file name in the images folder.
    #[serde(default)]
    pub photo: Option<String>,
    /// Object path in the `firsts` storage bucket.
    #[serde(default)]
    pub photo_key: Option<String>,
}

fn row(r: &rusqlite::Row) -> rusqlite::Result<First> {
    Ok(First {
        id: r.get(0)?,
        title: r.get(1)?,
        note: r.get(2)?,
        category: r.get(3)?,
        done: r.get(4)?,
        done_on: r.get::<_, Option<String>>(5)?.and_then(|d| d.parse().ok()),
        photo: r.get(6)?,
        photo_key: r.get(7)?,
    })
}

const COLS: &str = "id, title, note, category, done, done_on, photo, photo_key";

impl Db {
    /// Done ones first by date, then the ones still to try (newest first).
    pub fn firsts(&self) -> DbResult<Vec<First>> {
        let mut st = self.conn.prepare(&format!(
            "SELECT {COLS} FROM firsts ORDER BY done DESC, done_on, id DESC"
        ))?;
        st.query_map([], row)?.collect()
    }

    pub fn first(&self, id: i64) -> DbResult<Option<First>> {
        self.conn.query_row(&format!("SELECT {COLS} FROM firsts WHERE id=?1"), [id], row).optional()
    }

    /// Adds (`id == 0`) or updates one. A changed local photo drops the old storage copy
    /// (it is uploaded again); a changed storage key drops the local copy (downloaded again).
    pub fn save_first(&self, f: &First) -> DbResult<i64> {
        let title: String = f.title.trim().chars().take(MAX_TITLE).collect();
        let note: String = f.note.chars().take(MAX_NOTE).collect();
        let done_on = if f.done { f.done_on.or_else(|| Some(chrono::Local::now().date_naive())) } else { None }.map(|d| d.to_string());
        if f.id == 0 {
            self.conn.execute(
                "INSERT INTO firsts(title, note, category, done, done_on, photo, photo_key, created_at)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![title, note, f.category, f.done, done_on, f.photo, f.photo_key, now_ts()],
            )?;
            return Ok(self.conn.last_insert_rowid());
        }
        let Some(old) = self.first(f.id)? else { return Ok(f.id) };
        let (photo, key) = if f.photo_key != old.photo_key && f.photo_key.is_some() {
            (None, f.photo_key.clone())
        } else if f.photo != old.photo {
            (f.photo.clone(), None)
        } else {
            (old.photo.clone(), old.photo_key.clone())
        };
        if old.photo_key.is_some() && old.photo_key != key {
            self.trash_photo_key(old.photo_key.as_deref().unwrap_or_default())?;
        }
        self.conn.execute(
            "UPDATE firsts SET title=?1, note=?2, category=?3, done=?4, done_on=?5, photo=?6, photo_key=?7 WHERE id=?8",
            params![title, note, f.category, f.done, done_on, photo, key, f.id],
        )?;
        Ok(f.id)
    }

    pub fn delete_first(&self, id: i64) -> DbResult<()> {
        if let Some(old) = self.first(id)?
            && let Some(key) = old.photo_key
        {
            self.trash_photo_key(&key)?;
        }
        self.conn.execute("DELETE FROM firsts WHERE id=?1", [id])?;
        Ok(())
    }

    /// Records the storage copy (after an upload) or the local copy (after a download).
    pub fn set_first_photo(&self, id: i64, photo: Option<&str>, key: Option<&str>) -> DbResult<()> {
        self.conn.execute("UPDATE firsts SET photo=?1, photo_key=?2 WHERE id=?3", params![photo, key, id])?;
        Ok(())
    }

    fn trash_photo_key(&self, key: &str) -> DbResult<()> {
        let mut list: Vec<String> = self.setting(KEY_TRASH)?.and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
        if !list.iter().any(|k| k == key) {
            list.push(key.to_string());
        }
        self.set_setting(KEY_TRASH, &serde_json::to_string(&list).unwrap_or_default())
    }

    pub fn first_photos(&self) -> DbResult<Vec<String>> {
        let mut st = self.conn.prepare("SELECT photo FROM firsts WHERE photo IS NOT NULL")?;
        st.query_map([], |r| r.get(0))?.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::tests::temp_db;

    #[test]
    fn firsts_round_trip_and_photo_handover() {
        let (db, path) = temp_db();
        let id = db.save_first(&First { title: "혼자 회전초밥".into(), category: "음식".into(), ..Default::default() }).unwrap();
        let mut f = db.first(id).unwrap().unwrap();
        assert!(!f.done && f.done_on.is_none());
        f.done = true;
        f.photo = Some("a.jpg".into());
        db.save_first(&f).unwrap();
        let f = db.first(id).unwrap().unwrap();
        assert!(f.done && f.done_on.is_some() && f.photo.as_deref() == Some("a.jpg") && f.photo_key.is_none());
        // Uploaded: both copies kept.
        db.set_first_photo(id, Some("a.jpg"), Some("u/a.jpg")).unwrap();
        // A new photo from the phone replaces both; the old storage copy goes to the trash.
        db.save_first(&First { photo_key: Some("u/b.jpg".into()), ..db.first(id).unwrap().unwrap() }).unwrap();
        let f = db.first(id).unwrap().unwrap();
        assert_eq!((f.photo, f.photo_key.as_deref()), (None, Some("u/b.jpg")));
        assert_eq!(db.setting(KEY_TRASH).unwrap().as_deref(), Some(r#"["u/a.jpg"]"#));
        db.delete_first(id).unwrap();
        assert!(db.firsts().unwrap().is_empty());
        assert_eq!(db.setting(KEY_TRASH).unwrap().as_deref(), Some(r#"["u/a.jpg","u/b.jpg"]"#));
        let _ = std::fs::remove_file(path);
    }
}
