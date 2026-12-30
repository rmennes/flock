//! Stopping an agent session by signalling its process.

use anyhow::bail;

use crate::command_line::CommandLine;
use crate::model::{Agent, SessionProcess};

use crate::provider::liveness::ProcessStartTimes;

pub(crate) fn kill_session(agent: Agent, process: &SessionProcess) -> anyhow::Result<()> {
    match agent {
        Agent::Claude => terminate(process.pid, &process.start_time),
        Agent::OpenCode => bail!("stopping an OpenCode session is not supported yet"),
    }
}

/// Sends SIGTERM, on which Claude Code shuts down cleanly, to `pid`, but only while it is
/// still the process that started at `process_start_time`.
fn terminate(pid: u32, process_start_time: &str) -> anyhow::Result<()> {
    let start_times = ProcessStartTimes::of_processes(&[pid])?;
    ensure_same_process(&start_times, pid, process_start_time)?;
    send_sigterm(pid)
}

fn ensure_same_process(
    start_times: &ProcessStartTimes,
    pid: u32,
    process_start_time: &str,
) -> anyhow::Result<()> {
    if start_times
        .identify(pid, Some(process_start_time))
        .is_none()
    {
        bail!("process {pid} has exited or its PID now belongs to another process");
    }
    Ok(())
}

fn send_sigterm(pid: u32) -> anyhow::Result<()> {
    CommandLine::new("kill", ["-TERM", &pid.to_string()]).run_and_wait()
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::ExitStatusExt;
    use std::process::Command;

    use super::*;

    const START_EPOCH: i64 = 1_796_653_599;

    fn start_times() -> ProcessStartTimes {
        ProcessStartTimes::from_start_epochs([(19208, START_EPOCH)])
    }

    #[test]
    fn a_pid_with_its_recorded_start_time_is_the_same_process() {
        let start_times = start_times();

        let result = ensure_same_process(&start_times, 19208, "Mon Dec  7 14:26:39 2026");

        assert!(result.is_ok(), "{result:?}");
    }

    #[test]
    fn a_reused_pid_is_refused() {
        let start_times = start_times();

        let error = ensure_same_process(&start_times, 19208, "Sun Dec  6 09:00:00 2026")
            .expect_err("a different start time is another process");

        assert_eq!(
            error.to_string(),
            "process 19208 has exited or its PID now belongs to another process"
        );
    }

    #[test]
    fn an_exited_pid_is_refused() {
        let start_times = start_times();

        let result = ensure_same_process(&start_times, 5, "Mon Dec  7 14:26:39 2026");

        assert!(result.is_err());
    }

    const SIGTERM: i32 = 15;

    fn spawn_sleeper() -> std::process::Child {
        Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("sleep starts")
    }

    #[test]
    fn terminate_leaves_a_process_alone_when_its_start_time_changed() {
        let mut sleeper = spawn_sleeper();

        let result = terminate(sleeper.id(), "Thu Jan  1 00:00:00 1970");

        let is_still_running = sleeper.try_wait().expect("polling the sleeper").is_none();
        sleeper.kill().expect("cleaning up the sleeper");
        assert!(result.is_err());
        assert!(is_still_running);
    }

    #[test]
    fn terminate_sends_sigterm_to_the_recorded_process() {
        let mut sleeper = spawn_sleeper();
        let start_times =
            ProcessStartTimes::of_processes(&[sleeper.id()]).expect("process table opens");
        let sleeper_process = start_times
            .identify(sleeper.id(), None)
            .expect("the sleeper is running");

        terminate(sleeper.id(), &sleeper_process.start_time).expect("terminate succeeds");

        let exit_status = sleeper.wait().expect("the sleeper exits");
        assert_eq!(exit_status.signal(), Some(SIGTERM));
    }

    #[test]
    fn sigterm_stops_the_given_process() {
        let mut sleeper = spawn_sleeper();

        send_sigterm(sleeper.id()).expect("kill succeeds");

        let exit_status = sleeper.wait().expect("the sleeper exits");
        assert_eq!(exit_status.signal(), Some(SIGTERM));
    }

    #[test]
    fn sigterm_to_a_process_that_already_exited_reports_the_failure() {
        let mut finished = Command::new("true").spawn().expect("true starts");
        let pid = finished.id();
        finished.wait().expect("true exits");

        let error = send_sigterm(pid).expect_err("no such process");

        assert!(error.to_string().starts_with("kill failed ("), "{error:#}");
    }
}
