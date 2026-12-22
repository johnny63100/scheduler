//! Fixed expenses: payments due every month (subscriptions, rent, phone bill...).
//! The list lives in the setting `expense.fixed`; which ones were paid in which month in
//! `expense.fixedPaid` as `{ "YYYY-MM": { "<fixed id>": <expense id> } }`.
//! Ticking one off records a real expense on its due date; unticking removes that record.
//! The PC page and the phone (through cloud sync) both go through `pay` / `unpay`.
//! An installment is a fixed expense with `start` (first month) and `count` (number of
//! payments): it is due only in those months, and each record notes its number ("3/12").

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::db::Db;
use crate::expenses::Expense;

pub const KEY_LIST: &str = "expense.fixed";
pub const KEY_PAID: &str = "expense.fixedPaid";
/// Paid marks older than this many months are dropped when saving.
const KEEP_MONTHS: i32 = 24;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Fixed {
    pub id: String,
    pub name: String,
    pub amount: f64,
    pub category: String,
    /// Day of the month it is due (1–31; clamped to the month's last day).
    pub day: u32,
    /// Set for yearly payments: the month (1–12) it is due in. Absent: every month.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub month: Option<u32>,
    /// Installments: the first month paid ("YYYY-MM").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    /// Installments: how many monthly payments in all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
}

/// "YYYY-MM" as a month number (year × 12 + month − 1).
fn month_index(month: &str) -> Option<i32> {
    let y: i32 = month.get(0..4)?.parse().ok()?;
    let m: i32 = month.get(5..7)?.parse().ok()?;
    (1..=12).contains(&m).then_some(y * 12 + m - 1)
}

impl Fixed {
    /// For an installment, which payment falls in `month` (1-based), if any.
    pub fn installment_no(&self, month: &str) -> Option<u32> {
        let (start, count) = (self.start.as_deref()?, self.count?);
        let n = month_index(month)? - month_index(start)? + 1;
        (n >= 1 && n as u32 <= count).then_some(n as u32)
    }

    pub fn is_installment(&self) -> bool {
        self.start.is_some() && self.count.is_some()
    }

    /// Whether it is due in `month` ("YYYY-MM").
    pub fn due_in(&self, month: &str) -> bool {
        if self.is_installment() {
            return self.installment_no(month).is_some();
        }
        match self.month {
            None => true,
            Some(m) => month.get(5..7).and_then(|s| s.parse::<u32>().ok()) == Some(m),
        }
    }

    /// Checks a fixed expense sent from outside the PC page (cloud sync).
    pub fn checked(mut self) -> Result<Fixed, String> {
        self.name = self.name.trim().to_string();
        if self.name.is_empty() || !self.amount.is_finite() || self.amount <= 0.0 || self.amount > 1e12 || self.category.trim().is_empty() {
            return Err("고정 지출 정보 오류".into());
        }
        self.day = self.day.clamp(1, 31);
        if self.month.is_some_and(|m| !(1..=12).contains(&m)) {
            return Err("연간 결제 달 오류".into());
        }
        match (&self.start, self.count) {
            (None, None) => {}
            (Some(s), Some(c)) if month_index(s).is_some() && (1..=120).contains(&c) => self.month = None,
            _ => return Err("할부 정보 오류".into()),
        }
        Ok(self)
    }
}

/// Adds a fixed expense (empty id: a new one) or replaces the one with the same id.
pub fn save(db: &Db, item: Fixed) -> Result<String, String> {
    let mut item = item.checked()?;
    if item.id.trim().is_empty() {
        item.id = format!("f{:x}", chrono::Local::now().timestamp_millis());
    }
    let mut all = list(db);
    match all.iter_mut().find(|f| f.id == item.id) {
        Some(f) => *f = item.clone(),
        None => all.push(item.clone()),
    }
    let raw = serde_json::to_string(&all).map_err(|e| e.to_string())?;
    db.set_setting(KEY_LIST, &raw).map_err(|e| e.to_string())?;
    Ok(item.id)
}

/// month ("YYYY-MM") -> fixed id -> expense id
pub type Paid = BTreeMap<String, BTreeMap<String, i64>>;

pub fn list(db: &Db) -> Vec<Fixed> {
    db.setting(KEY_LIST)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Vec<Fixed>>(&raw).ok())
        .unwrap_or_default()
}

pub fn paid(db: &Db) -> Paid {
    db.setting(KEY_PAID).ok().flatten().and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default()
}

fn save_paid(db: &Db, mut paid: Paid) -> Result<(), String> {
    // Keep the recent past only.
    let cutoff = {
        let today = chrono::Local::now().date_naive();
        let months = today.year() * 12 + today.month0() as i32 - KEEP_MONTHS;
        format!("{:04}-{:02}", months.div_euclid(12), months.rem_euclid(12) + 1)
    };
    paid.retain(|month, ids| month.as_str() >= cutoff.as_str() && !ids.is_empty());
    let raw = serde_json::to_string(&paid).map_err(|e| e.to_string())?;
    db.set_setting(KEY_PAID, &raw).map_err(|e| e.to_string())
}

/// The due date of a fixed expense in `month` ("YYYY-MM"), clamped to the month's length.
pub fn due_date(month: &str, day: u32) -> Result<NaiveDate, String> {
    let first = NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d").map_err(|_| format!("잘못된 달: {month}"))?;
    let next = first.checked_add_months(chrono::Months::new(1)).ok_or("잘못된 달")?;
    let last = next.pred_opt().ok_or("잘못된 달")?.day();
    Ok(first.with_day(day.clamp(1, last)).unwrap_or(first))
}

/// Marks a fixed expense as paid for `month`, recording the expense. Returns the expense id.
pub fn pay(db: &Db, fixed_id: &str, month: &str) -> Result<i64, String> {
    let item = list(db).into_iter().find(|f| f.id == fixed_id).ok_or("고정 지출 없음")?;
    if !item.due_in(month) {
        return Err("이 달 납부 항목 아님".into());
    }
    let mut paid = paid(db);
    if let Some(existing) = paid.get(month).and_then(|m| m.get(fixed_id)).copied() {
        let still_there = db
            .conn
            .query_row("SELECT 1 FROM expenses WHERE id=?1", [existing], |_| Ok(()))
            .is_ok();
        if still_there {
            return Ok(existing);
        }
    }
    let expense = Expense {
        id: 0,
        amount: item.amount,
        category: item.category.clone(),
        date: due_date(month, item.day)?,
        note: match (item.installment_no(month), item.count) {
            (Some(n), Some(c)) => format!("{} ({n}/{c})", item.name),
            _ => item.name.clone(),
        },
        kind: "expense".into(),
    };
    let id = db.save_expense(&expense).map_err(|e| e.to_string())?;
    paid.entry(month.to_owned()).or_default().insert(fixed_id.to_owned(), id);
    save_paid(db, paid)?;
    Ok(id)
}

/// Undoes `pay`: removes the recorded expense and the mark.
pub fn unpay(db: &Db, fixed_id: &str, month: &str) -> Result<(), String> {
    let mut paid = paid(db);
    if let Some(id) = paid.get_mut(month).and_then(|m| m.remove(fixed_id)) {
        db.delete_expense(id).map_err(|e| e.to_string())?;
    }
    save_paid(db, paid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_dates_fit_the_month() {
        assert_eq!(due_date("2026-02", 31).unwrap(), NaiveDate::from_ymd_opt(2026, 2, 28).unwrap());
        assert_eq!(due_date("2026-11", 15).unwrap(), NaiveDate::from_ymd_opt(2026, 11, 15).unwrap());
        assert_eq!(due_date("2026-12", 0).unwrap(), NaiveDate::from_ymd_opt(2026, 12, 1).unwrap());
        assert!(due_date("nope", 1).is_err());
    }

    #[test]
    fn yearly_items_are_due_in_their_month_only() {
        let f: Fixed = serde_json::from_str(r#"{"id":"a","name":"x","amount":1,"category":"bills","day":3,"month":3}"#).unwrap();
        assert!(f.due_in("2026-03") && !f.due_in("2026-04"));
        let m: Fixed = serde_json::from_str(r#"{"id":"b","name":"y","amount":1,"category":"bills","day":3}"#).unwrap();
        assert!(m.due_in("2026-04") && m.month.is_none());
    }

    #[test]
    fn installments_are_due_in_their_months_only() {
        let f: Fixed = serde_json::from_str(r#"{"id":"mac","name":"맥북","amount":150000,"category":"shopping","day":15,"start":"2026-11","count":12}"#).unwrap();
        assert!(!f.due_in("2026-10"));
        assert_eq!(f.installment_no("2026-11"), Some(1));
        assert_eq!(f.installment_no("2027-01"), Some(3));
        assert_eq!(f.installment_no("2027-10"), Some(12));
        assert!(!f.due_in("2027-11"));
        let plain: Fixed = serde_json::from_str(r#"{"id":"b","name":"y","amount":1,"category":"bills","day":3}"#).unwrap();
        assert!(plain.installment_no("2026-11").is_none() && !plain.is_installment());
        assert!(!serde_json::to_string(&plain).unwrap().contains("start"));
    }

    #[test]
    fn paying_an_installment_notes_its_number() {
        let (db, path) = crate::db::tests::temp_db();
        save(&db, serde_json::from_str(r#"{"id":"","name":"맥북","amount":150000,"category":"shopping","day":15,"start":"2026-11","count":12}"#).unwrap()).unwrap();
        let id = list(&db)[0].id.clone();
        assert!(!id.is_empty());
        let eid = pay(&db, &id, "2027-01").unwrap();
        let rows = db.expenses_between(NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(), NaiveDate::from_ymd_opt(2027, 1, 31).unwrap()).unwrap();
        assert_eq!((rows[0].id, rows[0].note.as_str(), rows[0].amount), (eid, "맥북 (3/12)", 150000.0));
        assert!(pay(&db, &id, "2027-11").is_err());
        assert!(save(&db, serde_json::from_str(r#"{"id":"","name":"x","amount":1,"category":"bills","day":1,"start":"2026-13","count":3}"#).unwrap()).is_err());
        assert!(save(&db, serde_json::from_str(r#"{"id":"","name":"x","amount":1,"category":"bills","day":1,"count":3}"#).unwrap()).is_err());
        let _ = std::fs::remove_file(path);
    }
}
