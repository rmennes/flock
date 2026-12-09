//! Conversions between days since the Unix epoch and proleptic Gregorian dates.

/// Howard Hinnant's `days_from_civil`: counts days in 400-year eras of years that start in
/// March, so the leap day falls at the end of a year.
pub fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month_from_march = (month + 9) % 12;
    let day_of_year = (153 * month_from_march + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The inverse of [`days_from_civil`], returning `(year, month, day)`.
pub fn civil_from_days(days_since_epoch: i64) -> (i64, i64, i64) {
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
    fn dates_before_the_epoch_round_trip() {
        assert_eq!(
            civil_from_days(days_from_civil(1969, 12, 31)),
            (1969, 12, 31)
        );
    }
}
