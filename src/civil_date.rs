//! Conversions between days since the Unix epoch and proleptic Gregorian dates.

/// Howard Hinnant's `days_from_civil`: counts days in 400-year eras of years that start in
/// March, so the leap day falls at the end of a year.
pub(crate) fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month_from_march = (month + 9) % 12;
    let day_of_year = (153 * month_from_march + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Like [`days_from_civil`], but `None` for a date that does not exist, such as 2026-02-29.
pub(crate) fn checked_days_from_civil(year: i64, month: i64, day: i64) -> Option<i64> {
    if !(1..=12).contains(&month) || !(1..=days_in_month(year, month)).contains(&day) {
        return None;
    }
    Some(days_from_civil(year, month, day))
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if is_leap_year(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn is_leap_year(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

/// The inverse of [`days_from_civil`], returning `(year, month, day)`.
pub(crate) fn civil_from_days(days_since_epoch: i64) -> (i64, i64, i64) {
    let days_since_march_epoch = days_since_epoch + 719_468;
    let era = days_since_march_epoch.div_euclid(146_097);
    let day_of_era = days_since_march_epoch - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_epoch_is_the_first_of_january_1970() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(0), (1970, 1, 1));
    }

    #[test]
    fn a_leap_day_round_trips() {
        let days = days_from_civil(2028, 2, 29);

        assert_eq!(civil_from_days(days), (2028, 2, 29));
        assert_eq!(civil_from_days(days + 1), (2028, 3, 1));
    }

    #[test]
    fn february_has_a_29th_only_in_leap_years() {
        assert!(checked_days_from_civil(2028, 2, 29).is_some());
        assert!(checked_days_from_civil(2000, 2, 29).is_some());
        assert_eq!(checked_days_from_civil(2026, 2, 29), None);
        assert_eq!(checked_days_from_civil(1900, 2, 29), None);
        assert_eq!(checked_days_from_civil(2028, 2, 30), None);
        assert_eq!(checked_days_from_civil(2026, 2, 31), None);
    }

    #[test]
    fn thirty_day_months_have_no_31st() {
        assert_eq!(checked_days_from_civil(2026, 4, 31), None);
        assert!(checked_days_from_civil(2026, 4, 30).is_some());
        assert!(checked_days_from_civil(2026, 12, 31).is_some());
    }

    #[test]
    fn month_zero_month_thirteen_and_day_zero_are_rejected() {
        assert_eq!(checked_days_from_civil(2026, 0, 1), None);
        assert_eq!(checked_days_from_civil(2026, 13, 1), None);
        assert_eq!(checked_days_from_civil(2026, 1, 0), None);
    }

    #[test]
    fn dates_before_the_epoch_round_trip() {
        assert_eq!(
            civil_from_days(days_from_civil(1969, 12, 31)),
            (1969, 12, 31)
        );
    }
}
