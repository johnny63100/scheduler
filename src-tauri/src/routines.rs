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
    })
}

impl Db {
    pub fn routines(&self) -> DbResult<Vec<Routine>> {
        let mut st = self.conn.prepare(
            "SELECT id, title, group_id, weekdays, active, created_at, color, target, unit, position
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
        if r.id == 0 {
            let position: i64 = self.conn.query_row("SELECT COALESCE(MAX(position), 0) + 1 FROM routines", [], |x| x.get(0))?;
            self.conn.execute(
                "INSERT INTO routines(title, group_id, weekdays, active, created_at, color, target, unit, position)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![r.title, r.group_id, weekdays, r.active, now_ts(), r.color, target, unit, position],
            )?;
            return Ok(self.conn.last_insert_rowid());
        }
        self.conn.execute(
            "UPDATE routines SET title=?1, group_id=?2, weekdays=?3, active=?4, color=?5, target=?6, unit=?7 WHERE id=?8",
            params![r.title, r.group_id, weekdays, r.active, r.color, target, unit, r.id],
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
            return Ok(());
        }
        // Only for a habit that exists (a late request from the phone may name a deleted one).
        self.conn.execute(
            "INSERT INTO habit_logs(habit_id, day, count) SELECT id, ?2, ?3 FROM routines WHERE id=?1
             ON CONFLICT(habit_id, day) DO UPDATE SET count=excluded.count",
            params![id, day, count.min(999)],
        )?;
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
            color: None, target, unit: String::new(), position: 0,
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
    fn old_routine_copies_become_the_record() {
        let (db, path) = temp_db();
        let c = &db.conn;
        c.execute_batch(
            "ALTER TABLE routines DROP COLUMN color; ALTER TABLE routines DROP COLUMN target;
             ALTER TABLE routines DROP COLUMN unit; ALTER TABLE routines DROP COLUMN position;
             INSERT INTO routines(id, title, weekdays, active, created_at) VALUES(5, 'Water', '[]', 1, 0);
             INSERT INTO todos(title, done, due, created_at, routine_id) VALUES('Water', 1, '2026-10-29', 0, 5);
             INSERT INTO todos(title, done, due, created_at, routine_id) VALUES('Water', 0, '2026-10-30', 0, 5);
             INSERT INTO todos(title, done, due, created_at) VALUES('Plain', 0, NULL, 0);",
        )
        .unwrap();
        crate::db::migrate(c).unwrap();
        let hs = db.routines().unwrap();
        assert_eq!((hs[0].id, hs[0].target), (5, 1));
        assert_eq!(db.habit_logs(d("2026-10-01"), d("2026-10-31")).unwrap(), [HabitLog { habit_id: 5, day: "2026-10-29".into(), count: 1 }]);
        let titles: Vec<_> = db.todos().unwrap().into_iter().map(|t| t.title).collect();
        assert_eq!(titles, ["Plain"]);
        let _ = std::fs::remove_file(path);
    }
}
