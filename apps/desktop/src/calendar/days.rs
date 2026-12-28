// SPDX-License-Identifier: MPL-2.0

//! What day it is, as a number, so that one can count with it.

/// The number of a date, counted from 1970-01-01.
pub fn number(year: i64, month: i64, day: i64) -> i64 {
    // Years that start in March put the leap day at the end.
    let (y, m) = match month {
        1 | 2 => (year - 1, month + 9),
        _ => (year, month - 3),
    };
    let era = y.div_euclid(400);
    let of_era = y.rem_euclid(400);
    era * 146_097 + 365 * of_era + of_era / 4 - of_era / 100 + (153 * m + 2) / 5 + day - 1 - 719_468
}

/// Year, month and day of a number.
pub fn date(number: i64) -> (i64, i64, i64) {
    let z = number + 719_468;
    let era = z.div_euclid(146_097);
    let left = z.rem_euclid(146_097);
    let of_era = (left - left / 1460 + left / 36_524 - left / 146_096) / 365;
    let day = left - (365 * of_era + of_era / 4 - of_era / 100);
    let m = (5 * day + 2) / 153;
    let month = if m < 10 { m + 3 } else { m - 9 };
    let year = era * 400 + of_era + i64::from(month <= 2);
    (year, month, day - (153 * m + 2) / 5 + 1)
}

/// 0 for Monday to 6 for Sunday.
pub fn weekday(number: i64) -> u32 {
    // 1970 began on a Thursday.
    (number + 3).rem_euclid(7) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_days() {
        assert_eq!(number(1970, 1, 1), 0);
        assert_eq!(number(2026, 12, 24), 20_811);
        for n in [-1, 0, 59, 11_016, 20_811, 21_243, 400_000] {
            let (y, m, d) = date(n);
            assert_eq!(number(y, m, d), n);
        }
        assert_eq!(date(number(2028, 2, 29)), (2028, 2, 29));
        // Christmas Eve 2026 is a Thursday.
        assert_eq!(weekday(20_811), 3);
    }
}
