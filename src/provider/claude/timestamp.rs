use crate::civil_date::checked_days_from_civil;
use crate::model::EpochMillis;

const SECONDS_PER_DAY: i64 = 86_400;

/// Parses the UTC timestamps Claude Code writes on transcript lines, such as
/// `2026-12-07T14:48:13.568Z`.
pub(crate) fn parse_utc_timestamp(text: &str) -> Option<EpochMillis> {
    let (date, time) = text.strip_suffix('Z')?.split_once('T')?;
    let days = parse_days_since_epoch(date)?;
    let (clock, fraction) = time.split_once('.').unwrap_or((time, ""));
    let seconds_of_day = parse_seconds_of_day(clock)?;
    let seconds = u64::try_from(days * SECONDS_PER_DAY + seconds_of_day).ok()?;
    Some(EpochMillis(seconds * 1_000 + parse_millis(fraction)?))
}

fn parse_days_since_epoch(date: &str) -> Option<i64> {
    let mut parts = date.splitn(3, '-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    checked_days_from_civil(year, month, day)
}

fn parse_seconds_of_day(clock: &str) -> Option<i64> {
    let mut parts = clock.splitn(3, ':');
    let hour: i64 = parts.next()?.parse().ok()?;
    let minute: i64 = parts.next()?.parse().ok()?;
    let second: i64 = parts.next()?.parse().ok()?;
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    Some(hour * 3_600 + minute * 60 + second)
}

fn parse_millis(fraction: &str) -> Option<u64> {
    if !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let millis_digits: String = fraction
        .chars()
        .chain(std::iter::repeat('0'))
        .take(3)
        .collect();
    millis_digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_transcript_timestamp() {
        assert_eq!(
            parse_utc_timestamp("2026-12-07T14:48:13.568Z"),
            Some(EpochMillis(1_796_654_893_568))
        );
    }

    #[test]
    fn handles_the_epoch_a_leap_day_and_short_or_missing_fractions() {
        assert_eq!(
            parse_utc_timestamp("1970-01-01T00:00:00Z"),
            Some(EpochMillis(0))
        );
        assert_eq!(
            parse_utc_timestamp("2000-02-29T23:59:59.5Z"),
            Some(EpochMillis(951_868_799_500))
        );
        assert_eq!(
            parse_utc_timestamp("2000-02-29T23:59:59.500999Z"),
            Some(EpochMillis(951_868_799_500))
        );
    }

    #[test]
    fn rejects_malformed_and_non_utc_timestamps() {
        for text in [
            "",
            "2026-12-07",
            "2026-12-07T14:48:13.568",
            "2026-12-07T14:48:13+01:00",
            "2026-13-07T14:48:13Z",
            "2026-02-31T14:48:13Z",
            "2026-02-29T14:48:13Z",
            "2026-04-31T14:48:13Z",
            "2026-12-07T25:48:13Z",
            "2026-12-07T14:48:13.5xZ",
            "1969-12-31T23:59:59Z",
        ] {
            assert_eq!(parse_utc_timestamp(text), None, "{text}");
        }
    }
}
