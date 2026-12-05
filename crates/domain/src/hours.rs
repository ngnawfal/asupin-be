//! Vendor opening hours (`vendors.open_hours` JSON: `{"mon":[["07:00","21:00"]], ...}`).

use chrono::{Datelike, NaiveDateTime, NaiveTime, Weekday};
use serde_json::Value;

fn day_key(w: Weekday) -> &'static str {
    match w {
        Weekday::Mon => "mon",
        Weekday::Tue => "tue",
        Weekday::Wed => "wed",
        Weekday::Thu => "thu",
        Weekday::Fri => "fri",
        Weekday::Sat => "sat",
        Weekday::Sun => "sun",
    }
}

fn ranges_for(hours: &Value, w: Weekday) -> Vec<(NaiveTime, NaiveTime)> {
    hours
        .get(day_key(w))
        .and_then(Value::as_array)
        .map(|ranges| {
            ranges
                .iter()
                .filter_map(|r| {
                    let r = r.as_array()?;
                    let from = NaiveTime::parse_from_str(r.first()?.as_str()?, "%H:%M").ok()?;
                    let to = NaiveTime::parse_from_str(r.get(1)?.as_str()?, "%H:%M").ok()?;
                    Some((from, to))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Whether the vendor is open at `local` (the user's local wall-clock time).
///
/// `None` hours mean "always open". Ranges whose end is not after the start run past midnight
/// (e.g. `["18:00","02:00"]`), so the previous day's ranges are checked too.
pub fn is_open_at(open_hours: Option<&Value>, local: NaiveDateTime) -> bool {
    let Some(hours) = open_hours else {
        return true;
    };
    let t = local.time();
    let today = local.date().weekday();
    for (from, to) in ranges_for(hours, today) {
        if from < to {
            if t >= from && t < to {
                return true;
            }
        } else if t >= from {
            return true;
        }
    }
    for (from, to) in ranges_for(hours, today.pred()) {
        if to <= from && t < to {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use serde_json::json;

    fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(h, min, 0)
            .unwrap()
    }

    #[test]
    fn open_inside_range_closed_outside() {
        // 2026-03-02 is a Monday
        let h = json!({"mon": [["07:00", "21:00"]]});
        assert!(is_open_at(Some(&h), at(2026, 3, 2, 12, 0)));
        assert!(is_open_at(Some(&h), at(2026, 3, 2, 7, 0)));
        assert!(!is_open_at(Some(&h), at(2026, 3, 2, 21, 0)));
        assert!(!is_open_at(Some(&h), at(2026, 3, 2, 6, 59)));
        // Tuesday has no entry => closed
        assert!(!is_open_at(Some(&h), at(2026, 3, 3, 12, 0)));
    }

    #[test]
    fn missing_hours_means_always_open() {
        assert!(is_open_at(None, at(2026, 3, 2, 3, 0)));
    }

    #[test]
    fn overnight_ranges_spill_into_next_day() {
        let h = json!({"mon": [["18:00", "02:00"]]});
        assert!(is_open_at(Some(&h), at(2026, 3, 2, 23, 0)));
        assert!(is_open_at(Some(&h), at(2026, 3, 3, 1, 0)));
        assert!(!is_open_at(Some(&h), at(2026, 3, 3, 2, 0)));
    }
}
