//! Card installments: one purchase paid over N months. Each month's payment is recorded in the
//! money book, starting in the month of the purchase: the first on the purchase date, the rest on
//! the card payment day (the 26th) of the following months.
//! A month's payment is recorded as soon as that month starts (`post_due`), once: deleting the
//! record does not bring it back. The plans live in the setting `expense.installments`.

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::db::Db;
use crate::expenses::Expense;

pub const KEY_LIST: &str = "expense.installments";
/// The card payment day every installment is paid on.
pub const PAY_DAY: u32 = 26;
pub const MAX_MONTHS: u32 = 60;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Installment {
    /// Empty when adding: a new id is made.
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// The whole purchase price.
    pub total: f64,
    pub months: u32,
    pub category: String,
    /// Purchase date; the first payment is recorded on it, the rest on the 26th of later months.
    pub bought: NaiveDate,
    /// Payments already recorded: "YYYY-MM" -> expense id.
    #[serde(default)]
    pub posted: BTreeMap<String, i64>,
}

/// One month of a plan.
#[derive(Clone, Debug, PartialEq)]
pub struct Payment {
    /// 1-based.
    pub no: u32,
    pub month: String,
    pub date: NaiveDate,
    pub amount: f64,
}

impl Installment {
    /// The monthly payments. Each is the total split evenly in whole units of the currency
    /// (`decimals` 0 for won and yen, 2 otherwise); the first one takes what is left over.
    pub fn payments(&self, decimals: u32) -> Vec<Payment> {
        let unit = 10f64.powi(decimals as i32);
        let n = self.months.max(1);
        let cents = (self.total * unit).round() as i64;
        let each = cents / n as i64;
        let first = cents - each * (n as i64 - 1);
        let start = self.bought.with_day(1).unwrap_or(self.bought);
        (1..=n)
            .filter_map(|no| {
                let m = start.checked_add_months(chrono::Months::new(no - 1))?;
                let last = m.checked_add_months(chrono::Months::new(1))?.pred_opt()?.day();
                Some(Payment {
                    no,
                    month: m.format("%Y-%m").to_string(),
                    date: if no == 1 { self.bought } else { m.with_day(PAY_DAY.min(last))? },
                    amount: (if no == 1 { first } else { each }) as f64 / unit,
                })
            })
            .collect()
    }

    pub fn checked(mut self) -> Result<Installment, String> {
        self.name = self.name.trim().to_string();
        if self.name.is_empty() || self.category.trim().is_empty() {
            return Err("할부 이름·카테고리 필요".into());
        }
        if !self.total.is_finite() || self.total <= 0.0 || self.total > 1e12 {
            return Err("금액 확인 필요".into());
        }
        if !(2..=MAX_MONTHS).contains(&self.months) {
            return Err("할부 개월 수는 2~60".into());
        }
        Ok(self)
    }
}

fn decimals(db: &Db) -> u32 {
    let cur = db.setting("expense.currency").ok().flatten().unwrap_or_else(|| "KRW".into());
    if cur.is_empty() || cur == "KRW" || cur == "JPY" { 0 } else { 2 }
}

pub fn list(db: &Db) -> Vec<Installment> {
    db.setting(KEY_LIST)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Vec<Installment>>(&raw).ok())
        .unwrap_or_default()
}

fn save_list(db: &Db, list: &[Installment]) -> Result<(), String> {
    let raw = serde_json::to_string(list).map_err(|e| e.to_string())?;
    db.set_setting(KEY_LIST, &raw).map_err(|e| e.to_string())
}

/// Adds a plan and records whatever is already due. Returns its id.
pub fn add(db: &Db, item: Installment, today: NaiveDate) -> Result<String, String> {
    let mut item = item.checked()?;
    item.posted.clear();
    if item.id.trim().is_empty() {
        item.id = format!("i{:x}", chrono::Local::now().timestamp_millis());
    }
    let mut all = list(db);
    all.retain(|x| x.id != item.id);
    let id = item.id.clone();
    all.push(item);
    save_list(db, &all)?;
    post_due(db, today)?;
    Ok(id)
}

/// Removes a plan. Payments already recorded stay in the money book.
pub fn remove(db: &Db, id: &str) -> Result<(), String> {
    let mut all = list(db);
    all.retain(|x| x.id != id);
    save_list(db, &all)
}

/// Records every payment whose month has started and that was not recorded yet.
/// Returns how many were recorded.
pub fn post_due(db: &Db, today: NaiveDate) -> Result<usize, String> {
    let mut all = list(db);
    if all.is_empty() {
        return Ok(0);
    }
    let now = today.format("%Y-%m").to_string();
    let dec = decimals(db);
    let mut added = 0;
    for plan in &mut all {
        for p in plan.payments(dec) {
            if p.month > now || plan.posted.contains_key(&p.month) {
                continue;
            }
            let e = Expense {
                id: 0,
                amount: p.amount,
                category: plan.category.clone(),
                date: p.date,
                note: format!("{} 할부 ({}/{})", plan.name, p.no, plan.months),
                kind: "expense".into(),
            };
            let id = db.save_expense(&e).map_err(|e| e.to_string())?;
            plan.posted.insert(p.month, id);
            added += 1;
        }
    }
    if added > 0 {
        save_list(db, &all)?;
    }
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::tests::{d, temp_db};

    fn plan(total: f64, months: u32, bought: &str) -> Installment {
        Installment {
            id: String::new(),
            name: "맥북".into(),
            total,
            months,
            category: "shopping".into(),
            bought: d(bought),
            posted: BTreeMap::new(),
        }
    }

    #[test]
    fn payments_start_in_the_purchase_month_then_the_26th_and_add_up() {
        let p = plan(1_000_000.0, 3, "2026-12-22").payments(0);
        assert_eq!(p.iter().map(|x| x.date).collect::<Vec<_>>(), [d("2026-12-22"), d("2027-01-26"), d("2027-02-26")]);
        assert_eq!(p.iter().map(|x| x.month.as_str()).collect::<Vec<_>>(), ["2026-12", "2027-01", "2027-02"]);
        assert_eq!(p.iter().map(|x| x.amount).collect::<Vec<_>>(), [333_334.0, 333_333.0, 333_333.0]);
        assert_eq!(p.iter().map(|x| x.amount).sum::<f64>(), 1_000_000.0);
        let usd = plan(100.0, 3, "2026-01-31").payments(2);
        assert_eq!(usd[0].amount, 33.34);
        assert_eq!(usd[0].date, d("2026-01-31"));
        assert_eq!(usd[1].date, d("2026-02-26"));
    }

    #[test]
    fn due_months_are_recorded_once() {
        let (db, path) = temp_db();
        let id = add(&db, plan(1_800_000.0, 12, "2026-10-03"), d("2026-12-22")).unwrap();
        // Oct (purchase month), Nov and Dec have started: three payments recorded.
        let rows = db.expenses_between(d("2026-10-01"), d("2027-12-31")).unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].note, "맥북 할부 (3/12)");
        assert_eq!((rows[0].date, rows[0].amount), (d("2026-12-26"), 150_000.0));
        assert_eq!(rows[2].note, "맥북 할부 (1/12)");
        assert_eq!(rows[2].date, d("2026-10-03"));
        assert_eq!(post_due(&db, d("2026-12-31")).unwrap(), 0);
        // Deleting a record does not bring it back.
        db.delete_expense(rows[0].id).unwrap();
        assert_eq!(post_due(&db, d("2026-12-31")).unwrap(), 0);
        // January starts: the fourth payment.
        assert_eq!(post_due(&db, d("2027-01-01")).unwrap(), 1);
        assert_eq!(list(&db)[0].posted.len(), 4);
        remove(&db, &id).unwrap();
        assert!(list(&db).is_empty());
        assert!(add(&db, plan(1000.0, 1, "2026-12-01"), d("2026-12-22")).is_err());
        let _ = std::fs::remove_file(path);
    }
}
