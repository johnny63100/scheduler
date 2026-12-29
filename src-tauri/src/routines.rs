//! Habits (stored as "routines"): things to do every day or on chosen weekdays, once or a
//! number of times a day (8 glasses of water). Each day's count is kept in `habit_logs`.
//! (Routines used to be copied into the todo list each day; those copies were turned into
//! habit logs once, see `db::migrate`.)

use chrono::{Datelike, NaiveDate};
use rusqlite::{params, Row};
use serde::{Deserialize, Serialize};

use crate::db::{D_FMT, Db, DbResult, now_ts};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Routine {
    pub id: i64,
    pub title: String,
    /// The todo group it belongs to, used to filter habits ("Health", "Study").
    #[serde(default)]
    pub group_id: Option<i64>,
    /// Days it repeats on, 0 = Sunday … 6 = Saturday; empty means every day.
    #[serde(default)]
    pub weekdays: Vec<u8>,
    /// Paused habits are kept (with their record) but not shown for today.
    #[serde(default = "Routine::yes")]
    pub active: bool,
    #[serde(default)]
    pub created_at: i64,
    /// 0xRRGGBB, or none for the group's color.
    #[serde(default)]
    pub color: Option<i64>,
    /// Times a day that count as done (1 for a simple tick).
    #[serde(default = "Routine::one")]
    pub target: i64,
    /// What one time is called ("glasses"); empty for a plain tick.
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub position: i64,
    /// What a tick also logs in the diet and exercise page, as JSON: empty for nothing,
    /// {"type":"water"}, {"type":"routine","id":3} (a saved workout routine) or
    /// {"type":"exercise","kind":"strength","minutes":60}.
    #[serde(default)]
    pub link: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HabitLog {
    pub habit_id: i64,
    pub day: String,
    pub count: i64,
}

impl Routine {
    fn yes() -> bool {
        true
    }
    fn one() -> i64 {
        1
    }

    pub fn is_due(&self, day: NaiveDate) -> bool {
        let weekday = day.weekday().num_days_from_sunday() as u8;
        self.active && (self.weekdays.is_empty() || self.weekdays.contains(&weekday))
    }
}

/// Keeps a link only when it's one of the known kinds.
fn normalize_link(raw: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(raw.trim()).unwrap_or_default();
    match v["type"].as_str() {
        Some("water") => r#"{"type":"water"}"#.into(),
        Some("routine") if v["id"].is_i64() => serde_json::json!({ "type": "routine", "id": v["id"] }).to_string(),
        Some("exercise") => {
            let mut j = serde_json::json!({
                "type": "exercise",
                "kind": v["kind"].as_str().unwrap_or("strength"),
                "minutes": v["minutes"].as_i64().unwrap_or(60).clamp(1, crate::health::MAX_MINUTES),
            });
            // Optional own intensity (lighter or harder than the preset).
            if let Some(met) = v["met"].as_f64().filter(|m| (0.5..=20.0).contains(m)) {
                j["met"] = met.into();
            }
            j.to_string()
        }
        _ => String::new(),
    }
}

fn routine_from_row(r: &Row) -> DbResult<Routine> {
    let weekdays: String = r.get(3)?;
    Ok(Routine {
        id: r.get(0)?,
        title: r.get(1)?,
        group_id: r.get(2)?,
        weekdays: serde_json::from_str(&weekdays).unwrap_or_default(),
        active: r.get(4)?,
        created_at: r.get(5)?,
        color: r.get(6)?,
        target: r.get(7)?,
        unit: r.get(8)?,
        position: r.get(9)?,
        link: r.get(10)?,
    })
}

impl Db {
    pub fn routines(&self) -> DbResult<Vec<Routine>> {
        let mut st = self.conn.prepare(
            "SELECT id, title, group_id, weekdays, active, created_at, color, target, unit, position, link
             FROM routines ORDER BY position, id",
        )?;
        st.query_map([], routine_from_row)?.collect()
    }

    pub fn save_routine(&self, r: &Routine) -> DbResult<i64> {
        let mut weekdays: Vec<u8> = r.weekdays.iter().copied().filter(|d| *d < 7).collect();
        weekdays.sort_unstable();
        weekdays.dedup();
        // All seven days is the same as every day.
        if weekdays.len() == 7 {
            weekdays.clear();
        }
        let weekdays = serde_json::to_string(&weekdays).unwrap_or_else(|_| "[]".into());
        let target = r.target.clamp(1, 99);
        let unit = r.unit.trim();
        let link = normalize_link(&r.link);
        if r.id == 0 {
            let position: i64 = self.conn.query_row("SELECT COALESCE(MAX(position), 0) + 1 FROM routines", [], |x| x.get(0))?;
            self.conn.execute(
                "INSERT INTO routines(title, group_id, weekdays, active, created_at, color, target, unit, position, link)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![r.title, r.group_id, weekdays, r.active, now_ts(), r.color, target, unit, position, link],
            )?;
            return Ok(self.conn.last_insert_rowid());
        }
        self.conn.execute(
            "UPDATE routines SET title=?1, group_id=?2, weekdays=?3, active=?4, color=?5, target=?6, unit=?7, link=?8 WHERE id=?9",
            params![r.title, r.group_id, weekdays, r.active, r.color, target, unit, link, r.id],
        )?;
        Ok(r.id)
    }

    /// Deletes a habit and its record.
    pub fn delete_routine(&self, id: i64) -> DbResult<()> {
        self.conn.execute("DELETE FROM habit_logs WHERE habit_id=?1", [id])?;
        self.conn.execute("DELETE FROM routines WHERE id=?1", [id])?;
        Ok(())
    }

    /// Puts habits in the given order (ids not listed keep their place after them).
    pub fn reorder_routines(&self, ids: &[i64]) -> DbResult<()> {
        for (i, id) in ids.iter().enumerate() {
            self.conn.execute("UPDATE routines SET position=?1 WHERE id=?2", params![i as i64, id])?;
        }
        Ok(())
    }

    pub fn habit_logs(&self, from: NaiveDate, to: NaiveDate) -> DbResult<Vec<HabitLog>> {
        let mut st = self.conn.prepare(
            "SELECT habit_id, day, count FROM habit_logs WHERE day BETWEEN ?1 AND ?2 AND count > 0 ORDER BY day, habit_id",
        )?;
        let rows = st.query_map(
            params![from.format(D_FMT).to_string(), to.format(D_FMT).to_string()],
            |r| Ok(HabitLog { habit_id: r.get(0)?, day: r.get(1)?, count: r.get(2)? }),
        )?;
        rows.collect()
    }

    /// Sets how many times a habit was done on a day (0 clears it).
    pub fn set_habit_count(&self, id: i64, day: NaiveDate, count: i64) -> DbResult<()> {
        let day = day.format(D_FMT).to_string();
        if count <= 0 {
            self.conn.execute("DELETE FROM habit_logs WHERE habit_id=?1 AND day=?2", params![id, day])?;
        } else {
            // Only for a habit that exists (a late request from the phone may name a deleted one).
            self.conn.execute(
                "INSERT INTO habit_logs(habit_id, day, count) SELECT id, ?2, ?3 FROM routines WHERE id=?1
                 ON CONFLICT(habit_id, day) DO UPDATE SET count=excluded.count",
                params![id, day, count.min(999)],
            )?;
        }
        self.log_habit_workouts(id, &day, count)
    }

    /// A habit linked to a workout logs it once when the day's target is reached, and takes
    /// it away again when the tick is undone.
    fn log_habit_workouts(&self, id: i64, day: &str, count: i64) -> DbResult<()> {
        let Some(h) = self.routines()?.into_iter().find(|h| h.id == id) else { return Ok(()) };
        let link: serde_json::Value = serde_json::from_str(&h.link).unwrap_or_default();
        let weight: f64 = self.setting_or("health.weight", 60f64);
        let items: Vec<(String, i64, Option<i64>, String)> = match link["type"].as_str() {
            Some("exercise") => {
                let minutes = link["minutes"].as_i64().unwrap_or(60).clamp(1, crate::health::MAX_MINUTES);
                let kcal = link["met"].as_f64().map(|met| (met * weight * minutes as f64 / 60.0).round() as i64);
                vec![(link["kind"].as_str().unwrap_or("strength").to_owned(), minutes, kcal, String::new())]
            }
            Some("routine") => {
                let saved: serde_json::Value = self
                    .setting("health.routines")?
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or_default();
                let found = saved.as_array().and_then(|l| l.iter().find(|r| r["id"].as_i64() == link["id"].as_i64())).cloned();
                found
                    .and_then(|r| r["items"].as_array().cloned())
                    .unwrap_or_default()
                    .iter()
                    .map(|i| (
                        i["kind"].as_str().unwrap_or("strength").to_owned(),
                        i["minutes"].as_i64().unwrap_or(30).clamp(1, crate::health::MAX_MINUTES),
                        i["kcal"].as_i64(),
                        i["note"].as_str().unwrap_or("").to_owned(),
                    ))
                    .collect()
            }
            _ => return Ok(()),
        };
        let have: i64 = self.conn.query_row("SELECT COUNT(*) FROM workouts WHERE habit_id=?1 AND date=?2", params![id, day], |r| r.get(0))?;
        if count >= h.target.max(1) {
            if have > 0 {
                return Ok(());
            }
            for (kind, minutes, kcal, note) in items {
                let kcal = kcal.unwrap_or_else(|| crate::health::estimate_burn(&kind, minutes, weight));
                let note = if note.is_empty() { h.title.clone() } else { note };
                self.conn.execute(
                    "INSERT INTO workouts(date, kind, minutes, kcal, note, created_at, habit_id) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![day, kind, minutes, kcal, note, now_ts(), id],
                )?;
            }
        } else if have > 0 {
            self.conn.execute("DELETE FROM workouts WHERE habit_id=?1 AND date=?2", params![id, day])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::tests::{d, temp_db};

    fn habit(title: &str, weekdays: Vec<u8>, target: i64) -> Routine {
        Routine {
            id: 0, title: title.into(), group_id: None, weekdays, active: true, created_at: 0,
            color: None, target, unit: String::new(), position: 0, link: String::new(),
        }
    }

    #[test]
    fn habits_keep_a_count_per_day() {
        let (db, path) = temp_db();
        let water = db.save_routine(&Routine { unit: " glasses ".into(), ..habit("Water", vec![], 8) }).unwrap();
        let gym = db.save_routine(&habit("Gym", vec![1, 3, 5, 0, 2, 4, 6], 0)).unwrap();
        let hs = db.routines().unwrap();
        assert_eq!((hs[0].target, hs[0].unit.as_str()), (8, "glasses"));
        assert_eq!((hs[1].target, hs[1].weekdays.len()), (1, 0), "target at least 1; all days = every day");
        // 2026-10-29 is a Thursday.
        assert!(hs[0].is_due(d("2026-10-29")));

        db.set_habit_count(water, d("2026-10-29"), 3).unwrap();
        db.set_habit_count(water, d("2026-10-29"), 5).unwrap();
        db.set_habit_count(gym, d("2026-10-30"), 1).unwrap();
        db.set_habit_count(999, d("2026-10-30"), 1).unwrap();
        let logs = db.habit_logs(d("2026-10-01"), d("2026-10-31")).unwrap();
        assert_eq!(logs.len(), 2);
        assert_eq!(logs[0], HabitLog { habit_id: water, day: "2026-10-29".into(), count: 5 });

        db.set_habit_count(gym, d("2026-10-30"), 0).unwrap();
        db.reorder_routines(&[gym, water]).unwrap();
        assert_eq!(db.routines().unwrap()[0].id, gym);
        db.delete_routine(water).unwrap();
        assert!(db.habit_logs(d("2026-10-01"), d("2026-10-31")).unwrap().is_empty());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn linked_habits_log_workouts() {
        let (db, path) = temp_db();
        db.set_setting("health.routines", r#"[{"id":7,"name":"PT","items":[{"kind":"strength","minutes":50,"kcal":null,"note":""},{"kind":"stretching","minutes":10,"kcal":20,"note":"쿨다운"}]}]"#).unwrap();
        let pt = db.save_routine(&Routine { link: r#"{"type":"routine","id":7}"#.into(), ..habit("PT", vec![], 1) }).unwrap();
        let walk = db.save_routine(&Routine { link: r#"{"type":"exercise","kind":"walking","minutes":"x"}"#.into(), ..habit("산책", vec![], 1) }).unwrap();
        let own = db.save_routine(&Routine { link: r#"{"type":"exercise","kind":"strength","minutes":50,"met":3.5}"#.into(), ..habit("개인운동", vec![], 1) }).unwrap();
        db.set_habit_count(own, d("2026-10-01"), 1).unwrap();
        assert_eq!(db.workouts_between(d("2026-10-01"), d("2026-10-01")).unwrap()[0].kcal, 175, "3.5 MET × 60 kg × 50 min");
        let water = db.save_routine(&Routine { link: r#"{"type":"water","extra":1}"#.into(), ..habit("물", vec![], 8) }).unwrap();
        assert!(db.routines().unwrap()[2].link.contains("3.5"));
        assert_eq!(db.routines().unwrap()[3].link, r#"{"type":"water"}"#);
        let day = d("2026-10-29");
        db.set_habit_count(pt, day, 1).unwrap();
        db.set_habit_count(pt, day, 1).unwrap();
        db.set_habit_count(walk, day, 1).unwrap();
        db.set_habit_count(water, day, 8).unwrap();
        let ws = db.workouts_between(day, day).unwrap();
        let got: Vec<_> = ws.iter().map(|w| (w.kind.as_str(), w.minutes, w.note.as_str(), w.habit_id)).collect();
        assert_eq!(got, [("strength", 50, "PT", Some(pt)), ("stretching", 10, "쿨다운", Some(pt)), ("walking", 60, "산책", Some(walk))]);
        assert_eq!(ws[1].kcal, 20);
        assert!(ws[0].kcal > 0, "estimated");
        // Unticking takes them away; deleting the logged workout unticks the habit.
        db.set_habit_count(pt, day, 0).unwrap();
        assert_eq!(db.workouts_between(day, day).unwrap().len(), 1);
        db.delete_workout(ws[2].id).unwrap();
        assert!(db.habit_logs(day, day).unwrap().iter().all(|l| l.habit_id != walk));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn old_routine_copies_become_the_record() {
        let (db, path) = temp_db();
        let c = &db.conn;
        c.execute_batch(
            "ALTER TABLE routines DROP COLUMN color; ALTER TABLE routines DROP COLUMN target;
             ALTER TABLE routines DROP COLUMN unit; ALTER TABLE routines DROP COLUMN position; ALTER TABLE routines DROP COLUMN link;
             INSERT INTO routines(id, title, weekdays, active, created_at) VALUES(5, 'Water', '[]', 1, 0);
             INSERT INTO routines(id, title, weekdays, active, created_at) VALUES(6, 'PT 가기', '[1,3,5]', 1, 0);
             INSERT INTO routines(id, title, weekdays, active, created_at) VALUES(7, '개인 운동!', '[0]', 1, 0);
             INSERT INTO todos(title, done, due, created_at, routine_id) VALUES('Water', 1, '2026-10-29', 0, 5);
             INSERT INTO todos(title, done, due, created_at, routine_id) VALUES('Water', 0, '2026-10-30', 0, 5);
             INSERT INTO todos(title, done, due, created_at) VALUES('Plain', 0, NULL, 0);",
        )
        .unwrap();
        crate::db::migrate(c).unwrap();
        let hs = db.routines().unwrap();
        assert_eq!((hs[0].id, hs[0].target), (5, 1));
        assert!(hs[1].link.contains("strength") && !hs[1].link.contains("met"));
        assert!(hs[2].link.contains("\"met\":3.5"));
        assert_eq!(db.habit_logs(d("2026-10-01"), d("2026-10-31")).unwrap(), [HabitLog { habit_id: 5, day: "2026-10-29".into(), count: 1 }]);
        let titles: Vec<_> = db.todos().unwrap().into_iter().map(|t| t.title).collect();
        assert_eq!(titles, ["Plain"]);
        let _ = std::fs::remove_file(path);
    }
}
