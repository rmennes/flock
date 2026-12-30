use std::collections::HashMap;

use anyhow::anyhow;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

use crate::model::{EpochMillis, SessionProcess};

const WEEKDAY_NAMES: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTH_NAMES: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const SECONDS_PER_DAY: i64 = 86_400;

/// Start times of running processes in epoch seconds, keyed by PID.
#[derive(Debug, Default)]
pub(crate) struct ProcessStartTimes(HashMap<u32, i64>);

impl ProcessStartTimes {
    /// Looks up only `pids`, which is far cheaper than listing every process on the machine.
    pub(crate) fn of_processes(pids: &[u32]) -> anyhow::Result<Self> {
        let sysinfo_pids: Vec<Pid> = pids.iter().copied().map(Pid::from_u32).collect();
        let mut system = System::new().map_err(|error| {
            anyhow!("opening the process table to check which agent processes are alive: {error}")
        })?;
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&sysinfo_pids),
            true,
            ProcessRefreshKind::nothing(),
        );
        Ok(Self::from_start_epochs(pids.iter().filter_map(|&pid| {
            let start_epoch = system.process(Pid::from_u32(pid))?.start_time();
            Some((pid, i64::try_from(start_epoch).ok()?))
        })))
    }

    pub(crate) fn from_start_epochs(start_epochs: impl IntoIterator<Item = (u32, i64)>) -> Self {
        Self(start_epochs.into_iter().collect())
    }

    /// Identifies the running process `pid`, or `None` when it is gone or, if the session
    /// file recorded a start time, a later process reused the PID.
    pub(crate) fn identify(
        &self,
        pid: u32,
        recorded_start: Option<&str>,
    ) -> Option<SessionProcess> {
        let observed_epoch = *self.0.get(&pid)?;
        if recorded_start.is_some_and(|recorded| parse_start_time(recorded) != Some(observed_epoch))
        {
            return None;
        }
        Some(SessionProcess {
            pid,
            start_time: format_start_time(observed_epoch),
        })
    }
}

/// When `process` started, to the second; `None` if its start time cannot be parsed.
pub(super) fn started_at(process: &SessionProcess) -> Option<EpochMillis> {
    let epoch_seconds = u64::try_from(parse_start_time(&process.start_time)?).ok()?;
    Some(EpochMillis(epoch_seconds * 1000))
}

/// Parses `Mon Dec  7 14:26:39 2026`, in UTC with the C locale's names, into epoch seconds.
fn parse_start_time(text: &str) -> Option<i64> {
    let [_weekday, month, day, time, year] = text.split_whitespace().collect::<Vec<_>>()[..] else {
        return None;
    };
    let month = MONTH_NAMES.iter().position(|name| *name == month)? as i64 + 1;
    let mut clock = time.splitn(3, ':').map(|part| part.parse::<i64>());
    let (hour, minute, second) = (
        clock.next()?.ok()?,
        clock.next()?.ok()?,
        clock.next()?.ok()?,
    );
    let days = days_from_civil(year.parse().ok()?, month, day.parse().ok()?);
    Some(days * SECONDS_PER_DAY + hour * 3600 + minute * 60 + second)
}

fn format_start_time(epoch_seconds: i64) -> String {
    let days = epoch_seconds.div_euclid(SECONDS_PER_DAY);
    let seconds_of_day = epoch_seconds.rem_euclid(SECONDS_PER_DAY);
    let (year, month, day) = civil_from_days(days);
    let weekday = WEEKDAY_NAMES[(days + 4).rem_euclid(7) as usize];
    format!(
        "{weekday} {} {day:>2} {:02}:{:02}:{:02} {year}",
        MONTH_NAMES[month as usize - 1],
        seconds_of_day / 3600,
        seconds_of_day % 3600 / 60,
        seconds_of_day % 60,
    )
}

/// Howard Hinnant's `days_from_civil`: days since 1970-01-01 of a proleptic Gregorian date.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Howard Hinnant's `civil_from_days`, the inverse of [`days_from_civil`].
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    const START_TEXT: &str = "Mon Dec  7 14:26:39 2026";
    const START_EPOCH: i64 = 1_796_653_599;

    fn start_times() -> ProcessStartTimes {
        ProcessStartTimes::from_start_epochs([(412, 1_796_634_071), (19208, START_EPOCH)])
    }

    #[test]
    fn running_pid_with_matching_start_time_is_the_same_process() {
        assert!(start_times().identify(19208, Some(START_TEXT)).is_some());
    }

    #[test]
    fn reused_pid_with_a_different_start_time_is_rejected() {
        assert!(
            start_times()
                .identify(19208, Some("Sun Dec  6 09:00:00 2026"))
                .is_none()
        );
    }

    #[test]
    fn unparsable_recorded_start_time_is_rejected() {
        assert!(start_times().identify(19208, Some("yesterday")).is_none());
    }

    #[test]
    fn pid_that_is_not_running_is_dead() {
        assert!(start_times().identify(5, None).is_none());
    }

    #[test]
    fn running_pid_without_recorded_start_time_is_accepted() {
        assert!(start_times().identify(412, None).is_some());
    }

    #[test]
    fn start_time_comparison_ignores_padding_differences() {
        assert!(
            start_times()
                .identify(19208, Some("Mon Dec 7 14:26:39 2026"))
                .is_some()
        );
    }

    #[test]
    fn identity_start_time_is_formatted_like_ps_lstart() {
        let identity = start_times().identify(19208, None).expect("running");

        assert_eq!(identity.start_time, START_TEXT);
    }

    #[test]
    fn start_time_text_round_trips_through_epoch_seconds() {
        for text in [
            "Thu Jan  1 00:00:00 1970",
            "Tue Feb 29 23:59:59 2028",
            "Sun Dec 31 12:00:00 2023",
        ] {
            let epoch = parse_start_time(text).expect("parses");

            assert_eq!(format_start_time(epoch), text);
        }
    }

    #[test]
    fn start_time_text_parses_to_the_known_epoch() {
        assert_eq!(parse_start_time(START_TEXT), Some(START_EPOCH));
    }

    #[test]
    fn running_processes_include_the_current_process() {
        let own_pid = std::process::id();

        let start_times =
            ProcessStartTimes::of_processes(&[own_pid, u32::MAX - 1]).expect("process table opens");

        assert!(start_times.identify(own_pid, None).is_some());
        assert!(start_times.identify(u32::MAX - 1, None).is_none());
    }
}
