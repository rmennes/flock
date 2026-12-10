//! The cost flock has observed, kept per UTC day in `observed_cost.json` next to the seen
//! file under `$XDG_STATE_HOME/flock/` or `~/.local/state/flock/`. Session costs are
//! cumulative, so the file also keeps how much of each session's cost is already counted.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;
use std::{fs, io};

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};

use crate::civil_date::{checked_days_from_civil, civil_from_days};
use crate::model::{EpochMillis, Session};
use crate::seen;
use crate::state_file::write_atomically;

const FORMAT_VERSION: u32 = 1;
const FILE_NAME: &str = "observed_cost.json";
const MILLIS_PER_DAY: u64 = 86_400_000;
pub(crate) const WINDOW_DAYS: i64 = 30;
const MONTH_NAMES: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// A UTC calendar day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Day(i64);

impl Day {
    pub fn today() -> Self {
        Self((EpochMillis::now().0 / MILLIS_PER_DAY) as i64)
    }

    #[cfg(test)]
    pub fn from_ymd(year: i64, month: i64, day: i64) -> Self {
        Self(crate::civil_date::days_from_civil(year, month, day))
    }

    pub fn days_before(self, days: i64) -> Self {
        Self(self.0 - days)
    }

    fn days_until(self, later: Day) -> i64 {
        later.0 - self.0
    }

    /// For example `Dec 9`.
    pub fn short_label(self) -> String {
        let (_, month, day) = civil_from_days(self.0);
        format!("{} {day}", MONTH_NAMES[(month - 1) as usize])
    }
}

impl fmt::Display for Day {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (year, month, day) = civil_from_days(self.0);
        write!(formatter, "{year:04}-{month:02}-{day:02}")
    }
}

impl FromStr for Day {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> anyhow::Result<Self> {
        let mut parts = text.splitn(3, '-');
        let mut next_number = || -> anyhow::Result<i64> {
            parts
                .next()
                .and_then(|part| part.parse().ok())
                .with_context(|| format!("invalid date {text:?}"))
        };
        let (year, month, day) = (next_number()?, next_number()?, next_number()?);
        let days = checked_days_from_civil(year, month, day)
            .with_context(|| format!("invalid date {text:?}"))?;
        Ok(Self(days))
    }
}

impl Serialize for Day {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Day {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DayCost {
    cost_usd: f64,
    has_unpriced_usage: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Watermark {
    counted_cost_usd: f64,
    last_seen: Day,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LedgerFile {
    version: u32,
    since: Day,
    days: BTreeMap<Day, DayCost>,
    watermarks: BTreeMap<String, Watermark>,
}

/// What the header shows: the observed cost of the last [`WINDOW_DAYS`] days.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CostSummary {
    pub total_usd: f64,
    pub has_unpriced_usage: bool,
    /// Set only while tracking is younger than the window, since the total is then partial
    /// for a reason the reader cannot see.
    pub tracking_since: Option<Day>,
}

#[derive(Debug)]
pub(crate) struct CostLedger {
    path: Option<PathBuf>,
    since: Day,
    days: BTreeMap<Day, DayCost>,
    watermarks: BTreeMap<String, Watermark>,
    has_unsaved_changes: bool,
}

impl CostLedger {
    /// A missing file starts an empty ledger today; an unreadable or invalid one is an
    /// error, so a damaged file is never overwritten unnoticed.
    pub(crate) fn load(path: PathBuf, today: Day) -> anyhow::Result<Self> {
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Self {
                    path: Some(path),
                    since: today,
                    days: BTreeMap::new(),
                    watermarks: BTreeMap::new(),
                    has_unsaved_changes: false,
                });
            }
            Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
        };
        let file = parse(&text)
            .with_context(|| format!("invalid observed cost file {}", path.display()))?;
        Ok(Self {
            path: Some(path),
            since: file.since,
            days: file.days,
            watermarks: file.watermarks,
            has_unsaved_changes: false,
        })
    }

    #[cfg(any(test, feature = "demo-support"))]
    /// A ledger that is never written, holding the given costs.
    pub(crate) fn in_memory(since: Day, daily_costs: &[(Day, f64)]) -> Self {
        let days = daily_costs
            .iter()
            .map(|&(day, cost_usd)| {
                (
                    day,
                    DayCost {
                        cost_usd,
                        has_unpriced_usage: false,
                    },
                )
            })
            .collect();
        Self {
            path: None,
            since,
            days,
            watermarks: BTreeMap::new(),
            has_unsaved_changes: false,
        }
    }

    /// Adds to `today` what each session has cost since it was last seen. A session seen
    /// for the first time only sets its starting point, so cost from before flock watched
    /// it is not counted.
    pub(crate) fn record(&mut self, sessions: &[Session], today: Day) {
        for session in sessions {
            let has_changed = match session.estimated_cost_usd {
                Some(cost_usd) => self.record_priced(&session.session_id, cost_usd, today),
                None => self.record_unpriced(session, today),
            };
            self.has_unsaved_changes |= has_changed;
        }
    }

    pub(crate) fn has_unsaved_changes(&self) -> bool {
        self.has_unsaved_changes
    }

    fn record_priced(&mut self, session_id: &str, cost_usd: f64, today: Day) -> bool {
        let Some(watermark) = self.watermarks.get_mut(session_id) else {
            self.watermarks.insert(
                session_id.to_owned(),
                Watermark {
                    counted_cost_usd: cost_usd,
                    last_seen: today,
                },
            );
            return true;
        };
        let increase = cost_usd - watermark.counted_cost_usd;
        let has_changed = increase != 0.0 || watermark.last_seen != today;
        watermark.counted_cost_usd = cost_usd;
        watermark.last_seen = today;
        if increase > 0.0 {
            self.days.entry(today).or_default().cost_usd += increase;
        }
        has_changed
    }

    fn record_unpriced(&mut self, session: &Session, today: Day) -> bool {
        if session.known_total_tokens().is_none() {
            return false;
        }
        let day = self.days.entry(today).or_default();
        let has_changed = !day.has_unpriced_usage;
        day.has_unpriced_usage = true;
        has_changed
    }

    pub(crate) fn summary(&self, today: Day) -> CostSummary {
        let window_days = self.days.range(window_start(today)..=today);
        let total_usd = window_days.clone().map(|(_, day)| day.cost_usd).sum();
        let has_unpriced_usage = window_days
            .into_iter()
            .any(|(_, day)| day.has_unpriced_usage);
        let is_younger_than_window = self.since.days_until(today) < WINDOW_DAYS;
        CostSummary {
            total_usd,
            has_unpriced_usage,
            tracking_since: is_younger_than_window.then_some(self.since),
        }
    }

    /// Drops what has left the window, then writes the file atomically.
    pub(crate) fn save(&mut self, today: Day) -> anyhow::Result<()> {
        let start = window_start(today);
        self.days.retain(|&day, _| day >= start);
        self.watermarks
            .retain(|_, watermark| watermark.last_seen >= start);
        let Some(path) = self.path.as_ref() else {
            self.has_unsaved_changes = false;
            return Ok(());
        };
        let file = LedgerFile {
            version: FORMAT_VERSION,
            since: self.since,
            days: self.days.clone(),
            watermarks: self.watermarks.clone(),
        };
        write_atomically(path, &file).with_context(|| format!("writing {}", path.display()))?;
        self.has_unsaved_changes = false;
        Ok(())
    }
}

fn window_start(today: Day) -> Day {
    today.days_before(WINDOW_DAYS - 1)
}

fn parse(text: &str) -> anyhow::Result<LedgerFile> {
    let file: LedgerFile = serde_json::from_str(text)?;
    if file.version != FORMAT_VERSION {
        bail!(
            "unsupported version {}, expected {FORMAT_VERSION}",
            file.version
        );
    }
    Ok(file)
}

pub fn state_path() -> Option<PathBuf> {
    seen::state_path().map(|path| path.with_file_name(FILE_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TokenUsage;

    fn day(day_of_month: i64) -> Day {
        Day::from_ymd(2026, 12, day_of_month)
    }

    fn priced(session_id: &str, cost_usd: f64) -> Session {
        Session {
            session_id: session_id.into(),
            estimated_cost_usd: Some(cost_usd),
            ..Session::default()
        }
    }

    fn unpriced_with_tokens(session_id: &str) -> Session {
        Session {
            session_id: session_id.into(),
            tokens: TokenUsage {
                output: 10,
                ..TokenUsage::default()
            },
            ..Session::default()
        }
    }

    #[cfg(unix)]
    fn make_read_only(directory: &std::path::Path) {
        use std::os::unix::fs::PermissionsExt;
        fs::create_dir_all(directory).expect("create directory");
        fs::set_permissions(directory, fs::Permissions::from_mode(0o555)).expect("set mode");
    }

    fn ledger_path(directory: &tempfile::TempDir) -> PathBuf {
        directory.path().join("flock").join(FILE_NAME)
    }

    fn fresh_ledger(directory: &tempfile::TempDir, today: Day) -> CostLedger {
        CostLedger::load(ledger_path(directory), today).expect("ledger loads")
    }

    fn changed_by(ledger: &mut CostLedger, sessions: &[Session], today: Day) -> bool {
        ledger.save(today).expect("ledger saves");
        ledger.record(sessions, today);
        ledger.has_unsaved_changes()
    }

    fn total(ledger: &CostLedger, today: Day) -> f64 {
        ledger.summary(today).total_usd
    }

    #[test]
    fn a_session_first_seen_with_cost_adds_nothing() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut ledger = fresh_ledger(&directory, day(1));

        ledger.record(&[priced("a", 5.0)], day(1));

        assert_eq!(total(&ledger, day(1)), 0.0);
    }

    #[test]
    fn a_cost_increase_is_added_once_however_often_it_is_observed() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut ledger = fresh_ledger(&directory, day(1));
        ledger.record(&[priced("a", 5.0)], day(1));

        ledger.record(&[priced("a", 7.0)], day(1));
        ledger.record(&[priced("a", 7.0)], day(1));

        assert_eq!(total(&ledger, day(1)), 2.0);
    }

    #[test]
    fn an_unchanged_observation_reports_no_change() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut ledger = fresh_ledger(&directory, day(1));
        ledger.record(&[priced("a", 5.0)], day(1));

        ledger.record(&[priced("a", 5.0)], day(1));
        assert!(!changed_by(&mut ledger, &[priced("a", 5.0)], day(1)));
        assert!(changed_by(&mut ledger, &[priced("a", 5.5)], day(1)));
    }

    #[test]
    fn an_increase_lands_on_the_day_it_was_observed() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut ledger = fresh_ledger(&directory, day(1));
        ledger.record(&[priced("a", 5.0)], day(1));

        ledger.record(&[priced("a", 6.0)], day(1));
        ledger.record(&[priced("a", 9.0)], day(2));

        assert_eq!(total(&ledger, day(1)), 1.0);
        assert_eq!(total(&ledger, day(2)), 4.0);
    }

    #[test]
    fn a_restart_does_not_recount_a_running_session() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut before_restart = fresh_ledger(&directory, day(1));
        before_restart.record(&[priced("a", 5.0)], day(1));
        before_restart.record(&[priced("a", 6.0)], day(1));
        before_restart.save(day(1)).expect("ledger saves");

        let mut after_restart = fresh_ledger(&directory, day(1));
        after_restart.record(&[priced("a", 6.5)], day(1));

        assert_eq!(total(&after_restart, day(1)), 1.5);
    }

    #[test]
    fn a_cost_decrease_does_not_subtract_from_past_days() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut ledger = fresh_ledger(&directory, day(1));
        ledger.record(&[priced("a", 5.0)], day(1));
        ledger.record(&[priced("a", 8.0)], day(1));

        ledger.record(&[priced("a", 7.0)], day(2));

        assert_eq!(total(&ledger, day(2)), 3.0);
    }

    #[test]
    fn spend_after_a_cost_decrease_counts_from_the_lower_cost() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut ledger = fresh_ledger(&directory, day(1));
        ledger.record(&[priced("a", 8.0)], day(1));
        ledger.record(&[priced("a", 7.0)], day(1));

        ledger.record(&[priced("a", 7.5)], day(1));

        assert_eq!(total(&ledger, day(1)), 0.5);
    }

    #[test]
    fn a_session_that_gets_a_price_later_starts_from_that_price() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut ledger = fresh_ledger(&directory, day(1));
        ledger.record(&[unpriced_with_tokens("a")], day(1));

        ledger.record(&[priced("a", 4.0)], day(1));

        assert_eq!(total(&ledger, day(1)), 0.0);
    }

    #[test]
    fn unpriced_usage_marks_the_total_as_a_lower_bound() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut ledger = fresh_ledger(&directory, day(1));

        ledger.record(&[unpriced_with_tokens("a")], day(1));

        assert!(ledger.summary(day(1)).has_unpriced_usage);
    }

    #[test]
    fn a_session_without_tokens_or_price_is_not_unpriced_usage() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut ledger = fresh_ledger(&directory, day(1));

        ledger.record(&[Session::default()], day(1));

        assert!(!ledger.summary(day(1)).has_unpriced_usage);
    }

    #[test]
    fn the_unpriced_mark_leaves_the_total_with_its_day() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut ledger = fresh_ledger(&directory, day(1));
        ledger.record(&[unpriced_with_tokens("a")], day(1));

        assert!(
            !ledger
                .summary(day(1).days_before(-WINDOW_DAYS))
                .has_unpriced_usage
        );
    }

    #[test]
    fn the_window_includes_the_twenty_ninth_day_back_and_excludes_the_thirtieth() {
        let today = Day::from_ymd(2026, 12, 30);
        let ledger = CostLedger::in_memory(
            day(1).days_before(100),
            &[
                (today.days_before(30), 100.0),
                (today.days_before(29), 10.0),
                (today, 1.0),
            ],
        );

        assert_eq!(total(&ledger, today), 11.0);
    }

    #[test]
    fn saving_forgets_days_and_sessions_outside_the_window() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut old_ledger = fresh_ledger(&directory, day(1));
        old_ledger.record(&[priced("gone", 1.0)], day(1));
        old_ledger.record(&[priced("gone", 2.0)], day(1));
        old_ledger.save(day(1)).expect("ledger saves");

        let mut later_ledger = fresh_ledger(&directory, day(1));
        let much_later = day(1).days_before(-WINDOW_DAYS);
        later_ledger.record(&[priced("kept", 1.0)], much_later);
        later_ledger.save(much_later).expect("ledger saves");
        let reloaded = fresh_ledger(&directory, much_later);

        assert!(reloaded.days.is_empty());
        assert_eq!(reloaded.watermarks.keys().collect::<Vec<_>>(), vec!["kept"]);
    }

    #[test]
    fn tracking_since_is_shown_until_the_window_is_full() {
        let ledger = CostLedger::in_memory(day(1), &[]);

        assert_eq!(ledger.summary(day(1)).tracking_since, Some(day(1)));
        assert_eq!(
            ledger
                .summary(day(1).days_before(-(WINDOW_DAYS - 1)))
                .tracking_since,
            Some(day(1))
        );
        assert_eq!(
            ledger
                .summary(day(1).days_before(-WINDOW_DAYS))
                .tracking_since,
            None
        );
    }

    #[test]
    fn a_missing_file_starts_a_ledger_today() {
        let directory = tempfile::tempdir().expect("temp dir");

        let ledger = fresh_ledger(&directory, day(9));

        assert_eq!(ledger.summary(day(9)).tracking_since, Some(day(9)));
        assert_eq!(total(&ledger, day(9)), 0.0);
    }

    #[test]
    fn a_corrupted_file_is_an_error_naming_the_path() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = ledger_path(&directory);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(&path, "{not json").expect("write file");

        let error = CostLedger::load(path.clone(), day(1)).expect_err("file is rejected");

        assert!(format!("{error:#}").contains(&path.display().to_string()));
    }

    #[test]
    fn a_file_of_another_version_is_rejected() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = ledger_path(&directory);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(
            &path,
            r#"{"version":2,"since":"2026-12-01","days":{},"watermarks":{}}"#,
        )
        .expect("write file");

        let error = CostLedger::load(path, day(1)).expect_err("file is rejected");

        assert!(format!("{error:#}").contains("unsupported version 2"));
    }

    #[test]
    fn a_file_with_an_invalid_date_is_rejected() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = ledger_path(&directory);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(
            &path,
            r#"{"version":1,"since":"yesterday","days":{},"watermarks":{}}"#,
        )
        .expect("write file");

        assert!(CostLedger::load(path, day(1)).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn saving_into_an_unwritable_directory_is_an_error() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut ledger = fresh_ledger(&directory, day(1));
        make_read_only(&directory.path().join("flock"));

        let error = ledger.save(day(1)).expect_err("save fails");

        assert!(format!("{error:#}").contains("observed_cost.json"));
    }

    #[test]
    fn an_in_memory_ledger_saves_nothing() {
        let mut ledger = CostLedger::in_memory(day(1), &[]);

        assert!(ledger.save(day(1)).is_ok());
    }

    #[test]
    fn a_day_formats_and_parses_as_an_iso_date() {
        assert_eq!(day(9).to_string(), "2026-12-09");
        assert_eq!("2026-12-09".parse::<Day>().expect("valid date"), day(9));
        assert_eq!(day(9).short_label(), "Dec 9");
    }

    #[test]
    fn a_date_that_does_not_exist_does_not_parse() {
        for text in ["2026-02-31", "2026-02-29", "2026-04-31", "2026-13-01"] {
            assert!(text.parse::<Day>().is_err(), "{text}");
        }
        assert!("2028-02-29".parse::<Day>().is_ok());
    }

    #[test]
    fn saving_replaces_the_previous_file_and_leaves_no_temporary_file() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut ledger = fresh_ledger(&directory, day(1));
        ledger.record(&[priced("a", 1.0)], day(1));
        ledger.save(day(1)).expect("first save");
        ledger.record(&[priced("a", 3.0)], day(1));

        ledger.save(day(1)).expect("second save");

        let reloaded = fresh_ledger(&directory, day(1));
        assert_eq!(total(&reloaded, day(1)), 2.0);
        let file_names: Vec<_> = fs::read_dir(directory.path().join("flock"))
            .expect("state dir")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(file_names, [FILE_NAME]);
    }

    #[test]
    fn saving_creates_missing_state_directories() {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory
            .path()
            .join("nested")
            .join("state")
            .join(FILE_NAME);
        let mut ledger = CostLedger::load(path.clone(), day(1)).expect("ledger loads");

        ledger.save(day(1)).expect("ledger saves");

        assert!(path.is_file());
    }

    #[test]
    fn a_cost_seen_on_a_later_day_reports_a_change_even_when_it_is_the_same() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut ledger = fresh_ledger(&directory, day(1));
        ledger.record(&[priced("a", 5.0)], day(1));

        assert!(changed_by(&mut ledger, &[priced("a", 5.0)], day(2)));
    }

    #[test]
    fn a_failed_replace_leaves_no_temporary_file_behind() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut ledger = fresh_ledger(&directory, day(1));
        let path = ledger_path(&directory);
        fs::create_dir_all(&path).expect("directory in the way");

        let error = ledger
            .save(day(1))
            .expect_err("rename onto a directory fails");

        assert!(format!("{error:#}").contains(&path.display().to_string()));
        let leftovers = fs::read_dir(path.parent().expect("parent"))
            .expect("read state directory")
            .filter(|entry| {
                entry.as_ref().expect("entry").path().extension() == Some("tmp".as_ref())
            })
            .count();
        assert_eq!(leftovers, 0);
    }

    #[test]
    fn a_new_priced_session_reports_a_change_so_its_starting_point_is_saved() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut ledger = fresh_ledger(&directory, day(1));

        assert!(changed_by(&mut ledger, &[priced("a", 5.0)], day(1)));
    }

    #[test]
    fn unpriced_usage_reports_a_change_only_the_first_time_that_day() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut ledger = fresh_ledger(&directory, day(1));

        assert!(changed_by(
            &mut ledger,
            &[unpriced_with_tokens("a")],
            day(1)
        ));
        assert!(!changed_by(
            &mut ledger,
            &[unpriced_with_tokens("a")],
            day(1)
        ));
        assert!(changed_by(
            &mut ledger,
            &[unpriced_with_tokens("a")],
            day(2)
        ));
    }

    #[test]
    fn a_session_without_tokens_or_price_reports_no_change() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut ledger = fresh_ledger(&directory, day(1));

        assert!(!changed_by(&mut ledger, &[Session::default()], day(1)));
    }

    #[test]
    fn the_ledger_file_sits_next_to_the_seen_file() {
        let seen_path = seen::state_path().expect("a home directory exists");

        let ledger_path = state_path().expect("a home directory exists");

        assert_eq!(ledger_path, seen_path.with_file_name(FILE_NAME));
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_save_leaves_the_changes_unsaved() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut ledger = fresh_ledger(&directory, day(1));
        make_read_only(&directory.path().join("flock"));
        ledger.record(&[priced("a", 5.0)], day(1));

        ledger.save(day(1)).expect_err("directory is read-only");

        assert!(ledger.has_unsaved_changes());
    }
}
