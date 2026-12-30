//! Diet and exercise log: meals (eaten or still planned) and workouts, one row each, by date.

use chrono::NaiveDate;
use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::db::{D_FMT, Db, DbResult, now_ts, parse_d};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Meal {
    pub id: i64,
    pub date: NaiveDate,
    /// "breakfast", "lunch", "dinner" or "snack".
    pub slot: String,
    pub name: String,
    pub kcal: i64,
    /// false = planned (going to eat it), true = already eaten.
    pub eaten: bool,
    /// Carbohydrate, protein and fat in grams; None when not entered (rows from before these existed).
    #[serde(default)]
    pub carbs: Option<f64>,
    #[serde(default)]
    pub protein: Option<f64>,
    #[serde(default)]
    pub fat: Option<f64>,
    /// Health Connect record id, on meals brought in from Samsung Health.
    #[serde(default)]
    pub hc_id: Option<String>,
}

impl Meal {
    pub const SLOTS: [&'static str; 4] = ["breakfast", "lunch", "dinner", "snack"];

    /// Checks slot, calories and grams. Grams are rounded to 0.1 g.
    pub fn checked(self) -> Result<Meal, String> {
        let name = self.name.trim().to_string();
        if name.is_empty() {
            return Err("음식 이름 없음".into());
        }
        if !Self::SLOTS.contains(&self.slot.as_str()) || !(0..=MAX_KCAL).contains(&self.kcal) {
            return Err("식사 정보 오류".into());
        }
        let grams = |g: Option<f64>| -> Result<Option<f64>, String> {
            match g {
                None => Ok(None),
                Some(v) if v.is_finite() && (0.0..=MAX_GRAMS).contains(&v) => Ok(Some((v * 10.0).round() / 10.0)),
                Some(_) => Err("탄단지 값 오류".into()),
            }
        };
        Ok(Meal { name, carbs: grams(self.carbs)?, protein: grams(self.protein)?, fat: grams(self.fat)?, ..self })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Workout {
    pub id: i64,
    pub date: NaiveDate,
    /// Preset exercise id, e.g. "walking", "running" (see src/lib/health.svelte.ts).
    pub kind: String,
    pub minutes: i64,
    /// Calories burned: the estimate when it was saved, or the user's own number.
    pub kcal: i64,
    pub note: String,
    /// Set on workouts a ticked habit logged (they go when the tick does).
    #[serde(default)]
    pub habit_id: Option<i64>,
    /// Health Connect record id, on workouts brought in from Samsung Health.
    #[serde(default)]
    pub hc_id: Option<String>,
}

/// METs of the preset exercises (same table as src/lib/health.svelte.ts).
const METS: &[(&str, f64)] = &[
    ("walking", 3.5), ("running", 9.8), ("cycling", 7.5), ("swimming", 7.0), ("strength", 5.0), ("hiit", 8.0),
    ("yoga", 2.5), ("pilates", 3.0), ("hiking", 6.0), ("dance", 5.0), ("sports", 6.5), ("stretching", 2.3),
];

/// Estimated calories burned: MET × body weight (kg) × hours.
pub fn estimate_burn(kind: &str, minutes: i64, weight: f64) -> i64 {
    let met = METS.iter().find(|(k, _)| *k == kind).map_or(METS[0].1, |(_, m)| *m);
    if minutes <= 0 { 0 } else { (met * weight * minutes as f64 / 60.0).round() as i64 }
}

/// Upper limits that catch typos (an extra zero) without getting in anyone's way.
pub const MAX_KCAL: i64 = 20_000;
pub const MAX_MINUTES: i64 = 24 * 60;
/// More steps than this in a day is a typo or a broken sensor.
pub const MAX_STEPS: i64 = 200_000;
/// Grams of carbs, protein or fat in one food.
pub const MAX_GRAMS: f64 = 2_000.0;

const MEAL_COLS: &str = "id, date, slot, name, kcal, eaten, carbs, protein, fat, hc_id";
const WORKOUT_COLS: &str = "id, date, kind, minutes, kcal, note, habit_id, hc_id";

fn meal_from_row(r: &Row) -> DbResult<Meal> {
    Ok(Meal {
        id: r.get(0)?,
        date: parse_d(r.get(1)?),
        slot: r.get(2)?,
        name: r.get(3)?,
        kcal: r.get(4)?,
        eaten: r.get(5)?,
        carbs: r.get(6)?,
        protein: r.get(7)?,
        fat: r.get(8)?,
        hc_id: r.get(9)?,
    })
}

fn workout_from_row(r: &Row) -> DbResult<Workout> {
    Ok(Workout {
        id: r.get(0)?,
        date: parse_d(r.get(1)?),
        kind: r.get(2)?,
        minutes: r.get(3)?,
        kcal: r.get(4)?,
        note: r.get(5)?,
        habit_id: r.get(6)?,
        hc_id: r.get(7)?,
    })
}

impl Db {
    /// Meals dated within `from..=to`, oldest first and in the order they were added.
    /// Every food ever logged, once each (case-insensitive), with its latest calories:
    /// the app's own food book for filling in calories. Most logged first.
    pub fn food_book(&self) -> DbResult<Vec<(String, i64)>> {
        let mut st = self.conn.prepare(
            "SELECT m.name, m.kcal FROM meals m
             JOIN (SELECT lower(trim(name)) AS k, MAX(id) AS last, COUNT(*) AS n FROM meals GROUP BY k) g ON m.id = g.last
             ORDER BY g.n DESC, m.name",
        )?;
        st.query_map([], |r| Ok((r.get::<_, String>(0)?.trim().to_string(), r.get(1)?)))?.collect()
    }

    pub fn meals_between(&self, from: NaiveDate, to: NaiveDate) -> DbResult<Vec<Meal>> {
        let mut st =
            self.conn.prepare(&format!("SELECT {MEAL_COLS} FROM meals WHERE date >= ?1 AND date <= ?2 ORDER BY date, id"))?;
        st.query_map([from.format(D_FMT).to_string(), to.format(D_FMT).to_string()], meal_from_row)?.collect()
    }

    pub fn save_meal(&self, m: &Meal) -> DbResult<i64> {
        let date = m.date.format(D_FMT).to_string();
        if m.id == 0 {
            self.conn.execute(
                "INSERT INTO meals(date, slot, name, kcal, eaten, created_at, carbs, protein, fat, hc_id) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![date, m.slot, m.name, m.kcal, m.eaten, now_ts(), m.carbs, m.protein, m.fat, self.free_hc("meals", &m.hc_id)?],
            )?;
            Ok(self.conn.last_insert_rowid())
        } else {
            self.conn.execute(
                "UPDATE meals SET date=?1, slot=?2, name=?3, kcal=?4, eaten=?5, carbs=?6, protein=?7, fat=?8 WHERE id=?9",
                params![date, m.slot, m.name, m.kcal, m.eaten, m.carbs, m.protein, m.fat, m.id],
            )?;
            Ok(m.id)
        }
    }

    /// Deletes a meal and returns it, so the deletion can be undone.
    pub fn meal(&self, id: i64) -> DbResult<Option<Meal>> {
        self.conn.query_row(&format!("SELECT {MEAL_COLS} FROM meals WHERE id=?1"), [id], meal_from_row).optional()
    }

    pub fn delete_meal(&self, id: i64) -> DbResult<Option<Meal>> {
        let stored =
            self.conn.query_row(&format!("SELECT {MEAL_COLS} FROM meals WHERE id=?1"), [id], meal_from_row).optional()?;
        self.conn.execute("DELETE FROM meals WHERE id=?1", [id])?;
        Ok(stored)
    }

    /// Workouts dated within `from..=to`, oldest first and in the order they were added.
    pub fn workouts_between(&self, from: NaiveDate, to: NaiveDate) -> DbResult<Vec<Workout>> {
        let mut st = self
            .conn
            .prepare(&format!("SELECT {WORKOUT_COLS} FROM workouts WHERE date >= ?1 AND date <= ?2 ORDER BY date, id"))?;
        st.query_map([from.format(D_FMT).to_string(), to.format(D_FMT).to_string()], workout_from_row)?.collect()
    }

    pub fn save_workout(&self, w: &Workout) -> DbResult<i64> {
        let date = w.date.format(D_FMT).to_string();
        if w.id == 0 {
            self.conn.execute(
                "INSERT INTO workouts(date, kind, minutes, kcal, note, created_at, hc_id) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![date, w.kind, w.minutes, w.kcal, w.note, now_ts(), self.free_hc("workouts", &w.hc_id)?],
            )?;
            Ok(self.conn.last_insert_rowid())
        } else {
            self.conn.execute(
                "UPDATE workouts SET date=?1, kind=?2, minutes=?3, kcal=?4, note=?5 WHERE id=?6",
                params![date, w.kind, w.minutes, w.kcal, w.note, w.id],
            )?;
            Ok(w.id)
        }
    }

    /// Deletes a workout and returns it, so the deletion can be undone.
    pub fn delete_workout(&self, id: i64) -> DbResult<Option<Workout>> {
        let stored = self
            .conn
            .query_row(&format!("SELECT {WORKOUT_COLS} FROM workouts WHERE id=?1"), [id], workout_from_row)
            .optional()?;
        self.conn.execute("DELETE FROM workouts WHERE id=?1", [id])?;
        // The last workout a habit logged that day: the habit's tick goes too.
        if let Some(w) = &stored {
            if let Some(h) = w.habit_id {
                let date = w.date.format(D_FMT).to_string();
                let left: i64 = self.conn.query_row("SELECT COUNT(*) FROM workouts WHERE habit_id=?1 AND date=?2", params![h, date], |r| r.get(0))?;
                if left == 0 {
                    self.conn.execute("DELETE FROM habit_logs WHERE habit_id=?1 AND day=?2", params![h, date])?;
                }
            }
        }
        Ok(stored)
    }

    /// The Health Connect id for a new row, unless another row has it (a copy of an imported meal).
    fn free_hc(&self, table: &str, hc: &Option<String>) -> DbResult<Option<String>> {
        match hc.as_deref().filter(|h| !h.is_empty()) {
            Some(h) if self.id_by_hc(table, h)?.is_none() => Ok(Some(h.to_owned())),
            _ => Ok(None),
        }
    }

    /// The meal or workout brought in earlier under this Health Connect id.
    pub fn id_by_hc(&self, table: &str, hc_id: &str) -> DbResult<Option<i64>> {
        let table = if table == "meals" { "meals" } else { "workouts" };
        self.conn.query_row(&format!("SELECT id FROM {table} WHERE hc_id=?1"), [hc_id], |r| r.get(0)).optional()
    }

    /// A day's step count (from Samsung Health); 0 clears it.
    pub fn set_steps(&self, day: NaiveDate, steps: i64) -> DbResult<()> {
        let day = day.format(D_FMT).to_string();
        if steps <= 0 {
            self.conn.execute("DELETE FROM daily_steps WHERE date=?1", [day])?;
        } else {
            self.conn.execute(
                "INSERT INTO daily_steps(date, steps, updated_at) VALUES(?1, ?2, ?3)
                 ON CONFLICT(date) DO UPDATE SET steps=excluded.steps, updated_at=excluded.updated_at",
                params![day, steps.min(MAX_STEPS), now_ts()],
            )?;
        }
        Ok(())
    }

    /// (date, steps) within `from..=to`, oldest first.
    pub fn steps_between(&self, from: NaiveDate, to: NaiveDate) -> DbResult<Vec<(String, i64)>> {
        let mut st = self.conn.prepare("SELECT date, steps FROM daily_steps WHERE date BETWEEN ?1 AND ?2 ORDER BY date")?;
        st.query_map([from.format(D_FMT).to_string(), to.format(D_FMT).to_string()], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::tests::{d, temp_db};

    #[test]
    fn meals_are_queried_by_date_and_can_be_marked_eaten() {
        let (db, path) = temp_db();
        let meal = |day, name: &str, eaten| Meal {
            id: 0,
            date: d(day),
            slot: "lunch".into(),
            name: name.into(),
            kcal: 500,
            eaten,
            carbs: None,
            protein: None,
            fat: None,
            hc_id: None,
        };
        db.save_meal(&meal("2026-10-08", "yesterday", true)).unwrap();
        let salad = db.save_meal(&meal("2026-10-09", "salad", false)).unwrap();
        db.save_meal(&meal("2026-10-09", "soup", true)).unwrap();
        db.save_meal(&meal("2026-10-10", "tomorrow", false)).unwrap();

        let today = db.meals_between(d("2026-10-09"), d("2026-10-09")).unwrap();
        assert_eq!(today.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["salad", "soup"]);
        assert!(!today[0].eaten);

        db.save_meal(&Meal { id: salad, eaten: true, ..today[0].clone() }).unwrap();
        assert!(db.meals_between(d("2026-10-09"), d("2026-10-09")).unwrap()[0].eaten);

        let removed = db.delete_meal(salad).unwrap().unwrap();
        assert_eq!(removed.name, "salad");
        assert_eq!(db.meals_between(d("2026-10-08"), d("2026-10-10")).unwrap().len(), 3);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn macros_are_optional_and_kept() {
        let (db, path) = temp_db();
        let old: Meal = serde_json::from_str(r#"{"id":0,"date":"2026-12-22","slot":"lunch","name":"필라프","kcal":820,"eaten":true}"#).unwrap();
        assert!(old.carbs.is_none());
        db.save_meal(&old).unwrap();
        let with = Meal { carbs: Some(95.04), protein: Some(28.0), fat: Some(31.5), ..old.clone() }.checked().unwrap();
        assert_eq!(with.carbs, Some(95.0));
        db.save_meal(&with).unwrap();
        let day = db.meals_between(d("2026-12-22"), d("2026-12-22")).unwrap();
        assert_eq!((day[0].carbs, day[1].carbs, day[1].protein, day[1].fat), (None, Some(95.0), Some(28.0), Some(31.5)));
        assert!(Meal { fat: Some(-1.0), ..old.clone() }.checked().is_err());
        assert!(Meal { protein: Some(f64::NAN), ..old }.checked().is_err());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn food_book_keeps_each_food_once_with_its_latest_calories() {
        let (db, path) = temp_db();
        let meal = |name: &str, kcal| Meal { id: 0, date: d("2026-10-09"), slot: "lunch".into(), name: name.into(), kcal, eaten: true, carbs: None, protein: None, fat: None, hc_id: None };
        db.save_meal(&meal("김밥", 400)).unwrap();
        db.save_meal(&meal("라면", 500)).unwrap();
        db.save_meal(&meal("김밥 ", 450)).unwrap();
        assert_eq!(db.food_book().unwrap(), vec![("김밥".to_string(), 450), ("라면".to_string(), 500)]);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn workouts_are_queried_by_date_range() {
        let (db, path) = temp_db();
        let add = |day, kind: &str| {
            db.save_workout(&Workout { id: 0, date: d(day), kind: kind.into(), minutes: 30, kcal: 200, note: String::new(), habit_id: None, hc_id: None })
                .unwrap()
        };
        add("2026-10-01", "walking");
        let run = add("2026-10-05", "running");
        add("2026-10-12", "yoga");
        let week = db.workouts_between(d("2026-10-01"), d("2026-10-07")).unwrap();
        assert_eq!(week.iter().map(|w| w.kind.as_str()).collect::<Vec<_>>(), ["walking", "running"]);

        assert_eq!(db.delete_workout(run).unwrap().unwrap().kind, "running");
        assert!(db.delete_workout(run).unwrap().is_none());
        let _ = std::fs::remove_file(path);
    }
}
