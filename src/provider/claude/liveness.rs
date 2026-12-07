use std::collections::HashMap;
use std::process::Command;

use anyhow::Context;

/// Start times of running processes, keyed by PID, as `ps -o lstart=` prints them in UTC.
#[derive(Debug, Default)]
pub struct ProcessStartTimes(HashMap<u32, String>);

impl ProcessStartTimes {
    /// Lists every running process with one `ps` call. Selecting PIDs with `ps -p` instead
    /// would make a single out-of-range PID in a stale session file fail the whole call.
    pub fn of_running_processes() -> anyhow::Result<Self> {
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

    fn parse(ps_output: &str) -> Self {
        let start_times = ps_output
            .lines()
            .filter_map(|line| {
                let (pid, start_time) = line.trim().split_once(char::is_whitespace)?;
                Some((pid.parse().ok()?, normalize_whitespace(start_time)))
            })
            .collect();
        Self(start_times)
    }

    /// True when `pid` is running and, if the session file recorded a start time, it is the
    /// same process that wrote it rather than a later process that reused the PID.
    pub fn is_same_process(&self, pid: u32, recorded_start: Option<&str>) -> bool {
        let Some(observed_start) = self.0.get(&pid) else {
            return false;
        };
        recorded_start.is_none_or(|recorded| normalize_whitespace(recorded) == *observed_start)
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

        assert!(start_times.is_same_process(19208, Some("Mon Dec  7 14:26:39 2026")));
    }

    #[test]
    fn reused_pid_with_a_different_start_time_is_rejected() {
        let start_times = ProcessStartTimes::parse(PS_OUTPUT);

        assert!(!start_times.is_same_process(19208, Some("Sun Dec  6 09:00:00 2026")));
    }

    #[test]
    fn pid_missing_from_ps_is_dead() {
        let start_times = ProcessStartTimes::parse(PS_OUTPUT);

        assert!(!start_times.is_same_process(5, None));
    }

    #[test]
    fn running_pid_without_recorded_start_time_is_accepted() {
        let start_times = ProcessStartTimes::parse(PS_OUTPUT);

        assert!(start_times.is_same_process(412, None));
    }

    #[test]
    fn start_time_comparison_ignores_padding_differences() {
        let start_times = ProcessStartTimes::parse(PS_OUTPUT);

        assert!(start_times.is_same_process(412, Some("Mon Dec 7 08:01:11 2026")));
    }

    #[test]
    fn running_processes_include_the_current_process() {
        let own_pid = std::process::id();

        let start_times = ProcessStartTimes::of_running_processes().expect("ps runs");

        assert!(start_times.is_same_process(own_pid, None));
    }
}
