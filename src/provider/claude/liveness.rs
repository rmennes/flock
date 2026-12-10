use std::collections::HashMap;
use std::process::Command;

use anyhow::Context;

/// Start times of running processes, keyed by PID, as `ps -o lstart=` prints them in UTC.
#[derive(Debug, Default)]
pub(crate) struct ProcessStartTimes(HashMap<u32, String>);

/// A running process told apart from later processes that reuse its PID.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ProcessIdentity {
    pub pid: u32,
    pub start_time: String,
}

impl ProcessStartTimes {
    /// Lists every running process with one `ps` call. Selecting PIDs with `ps -p` instead
    /// would make a single out-of-range PID in a stale session file fail the whole call.
    pub(crate) fn of_running_processes() -> anyhow::Result<Self> {
        // Claude Code records procStart in UTC with the C locale's day and month names.
        let output = Command::new("ps")
            .args(["-A", "-o", "pid=,lstart="])
            .env("TZ", "UTC")
            .env("LC_ALL", "C")
            .output()
            .context("running ps to check which Claude processes are alive")?;
        if !output.status.success() {
            anyhow::bail!(
                "ps failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        let stdout = String::from_utf8(output.stdout).context("reading ps output as UTF-8")?;
        Ok(Self::parse(&stdout))
    }

    pub(crate) fn parse(ps_output: &str) -> Self {
        let start_times = ps_output
            .lines()
            .filter_map(|line| {
                let (pid, start_time) = line.trim().split_once(char::is_whitespace)?;
                Some((pid.parse().ok()?, normalize_whitespace(start_time)))
            })
            .collect();
        Self(start_times)
    }

    /// Identifies the running process `pid`, or `None` when it is gone or, if the session
    /// file recorded a start time, a later process reused the PID.
    pub(crate) fn identify(
        &self,
        pid: u32,
        recorded_start: Option<&str>,
    ) -> Option<ProcessIdentity> {
        let observed_start = self.0.get(&pid)?;
        if recorded_start.is_some_and(|recorded| normalize_whitespace(recorded) != *observed_start)
        {
            return None;
        }
        Some(ProcessIdentity {
            pid,
            start_time: observed_start.clone(),
        })
    }
}

fn normalize_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const PS_OUTPUT: &str = "  412 Mon Dec  7 08:01:11 2026    \n19208 Mon Dec  7 14:26:39 2026\n";

    #[test]
    fn running_pid_with_matching_start_time_is_the_same_process() {
        let start_times = ProcessStartTimes::parse(PS_OUTPUT);

        assert!(
            start_times
                .identify(19208, Some("Mon Dec  7 14:26:39 2026"))
                .is_some()
        );
    }

    #[test]
    fn reused_pid_with_a_different_start_time_is_rejected() {
        let start_times = ProcessStartTimes::parse(PS_OUTPUT);

        assert!(
            start_times
                .identify(19208, Some("Sun Dec  6 09:00:00 2026"))
                .is_none()
        );
    }

    #[test]
    fn pid_missing_from_ps_is_dead() {
        let start_times = ProcessStartTimes::parse(PS_OUTPUT);

        assert!(start_times.identify(5, None).is_none());
    }

    #[test]
    fn running_pid_without_recorded_start_time_is_accepted() {
        let start_times = ProcessStartTimes::parse(PS_OUTPUT);

        assert!(start_times.identify(412, None).is_some());
    }

    #[test]
    fn start_time_comparison_ignores_padding_differences() {
        let start_times = ProcessStartTimes::parse(PS_OUTPUT);

        assert!(
            start_times
                .identify(412, Some("Mon Dec 7 08:01:11 2026"))
                .is_some()
        );
    }

    #[test]
    fn running_processes_include_the_current_process() {
        let own_pid = std::process::id();

        let start_times = ProcessStartTimes::of_running_processes().expect("ps runs");

        assert!(start_times.identify(own_pid, None).is_some());
    }
}
