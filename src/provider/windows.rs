//! The terminal windows an agent runs in, for agents whose sessions live in a shared server
//! rather than in the window's own process.

use std::path::PathBuf;

use anyhow::{Context, anyhow};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use super::liveness::ProcessStartTimes;
use super::locations::LocationCache;
use crate::jump::{LiveProcessTable, ProcessTable};
use crate::model::{Location, SessionProcess};

/// A running process of an agent and where to find it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AgentWindow {
    pub process: SessionProcess,
    /// The process's working directory.
    pub directory: PathBuf,
    /// The command line, program included.
    pub arguments: Vec<String>,
    pub location: Location,
}

pub(crate) trait WindowLister: Send {
    /// Every process of the current user running `program`, servers and one-shot commands
    /// included; the caller knows which command lines are windows.
    fn windows_of(&mut self, program: &str) -> anyhow::Result<Vec<AgentWindow>>;
}

pub(crate) struct RunningProcess {
    pid: u32,
    start_epoch: i64,
    directory: PathBuf,
    arguments: Vec<String>,
}

/// The view of this machine that listing windows needs, injectable for tests.
pub(crate) trait Machine: Send {
    type Table: ProcessTable;

    /// The current user's processes running `program`.
    fn running(&mut self, program: &str) -> anyhow::Result<Vec<RunningProcess>>;
    fn is_running(&mut self, pid: u32) -> bool;
    /// A table for one refresh, as it reads each process only once.
    fn process_table(&self) -> anyhow::Result<Self::Table>;
}

#[derive(Default)]
pub(crate) struct LiveWindowLister<M = LiveMachine> {
    machine: M,
    locations: LocationCache,
}

impl<M: Machine> WindowLister for LiveWindowLister<M> {
    fn windows_of(&mut self, program: &str) -> anyhow::Result<Vec<AgentWindow>> {
        let running = self.machine.running(program)?;
        let start_times = ProcessStartTimes::from_start_epochs(
            running.iter().map(|found| (found.pid, found.start_epoch)),
        );
        let mut table = self.machine.process_table()?;
        let mut windows = Vec::new();
        for found in running {
            let Some(process) = start_times.identify(found.pid, None) else {
                continue;
            };
            let location = match self.locations.locate(&process, &mut table) {
                Ok(location) => location,
                // Locating a process that has just ended fails, which is no problem to report.
                Err(_) if !self.machine.is_running(process.pid) => continue,
                Err(error) => {
                    return Err(error).with_context(|| {
                        format!("locating the window of {program} process {}", process.pid)
                    });
                }
            };
            windows.push(AgentWindow {
                process,
                directory: found.directory,
                arguments: found.arguments,
                location,
            });
        }
        let live_processes: Vec<&SessionProcess> =
            windows.iter().map(|window| &window.process).collect();
        self.locations.retain_only(&live_processes);
        Ok(windows)
    }
}

/// The running system. It is kept between refreshes so that command lines are read once.
#[derive(Default)]
pub(crate) struct LiveMachine {
    system: Option<System>,
}

impl LiveMachine {
    fn system(&mut self) -> anyhow::Result<&mut System> {
        let system = match self.system.take() {
            Some(system) => system,
            None => System::new().map_err(|error| anyhow!("opening the process table: {error}"))?,
        };
        Ok(self.system.insert(system))
    }
}

impl Machine for LiveMachine {
    type Table = LiveProcessTable;

    fn running(&mut self, program: &str) -> anyhow::Result<Vec<RunningProcess>> {
        let system = self.system()?;
        let names_and_owners = ProcessRefreshKind::nothing()
            .without_tasks()
            .with_user(UpdateKind::OnlyIfNotSet);
        system.refresh_processes_specifics(ProcessesToUpdate::All, true, names_and_owners);
        let own_user = system
            .process(Pid::from_u32(std::process::id()))
            .and_then(|own_process| own_process.user_id())
            .cloned()
            .context("finding the current user in the process table")?;
        let matching: Vec<Pid> = system
            .processes()
            .iter()
            .filter(|(_, process)| {
                process.name() == program && process.user_id() == Some(&own_user)
            })
            .map(|(&pid, _)| pid)
            .collect();
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&matching),
            true,
            ProcessRefreshKind::nothing()
                .without_tasks()
                .with_cwd(UpdateKind::Always)
                .with_cmd(UpdateKind::OnlyIfNotSet),
        );
        // A process that has ended since the first refresh has no working directory left.
        Ok(matching
            .iter()
            .filter_map(|&pid| {
                let process = system.process(pid)?;
                Some(RunningProcess {
                    pid: pid.as_u32(),
                    start_epoch: i64::try_from(process.start_time()).ok()?,
                    directory: process.cwd()?.to_path_buf(),
                    arguments: process
                        .cmd()
                        .iter()
                        .map(|argument| argument.to_string_lossy().into_owned())
                        .collect(),
                })
            })
            .collect())
    }

    fn is_running(&mut self, pid: u32) -> bool {
        let Some(system) = self.system.as_mut() else {
            return false;
        };
        let sysinfo_pid = Pid::from_u32(pid);
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[sysinfo_pid]),
            true,
            ProcessRefreshKind::nothing().without_tasks(),
        );
        system.process(sysinfo_pid).is_some()
    }

    fn process_table(&self) -> anyhow::Result<LiveProcessTable> {
        LiveProcessTable::new()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::jump::Environment;

    const START_EPOCH: i64 = 1_796_653_599;

    #[derive(Default)]
    struct FakeState {
        running: Vec<u32>,
        ends_while_being_located: bool,
        terminal_unreadable: bool,
        environment_reads: usize,
    }

    #[derive(Clone, Default)]
    struct FakeMachine(Arc<Mutex<FakeState>>);

    impl FakeMachine {
        fn state(&self) -> std::sync::MutexGuard<'_, FakeState> {
            self.0
                .lock()
                .expect("no test panics while holding the lock")
        }
    }

    impl Machine for FakeMachine {
        type Table = FakeMachine;

        fn running(&mut self, program: &str) -> anyhow::Result<Vec<RunningProcess>> {
            assert_eq!(program, "opencode");
            Ok(self
                .state()
                .running
                .iter()
                .map(|&pid| RunningProcess {
                    pid,
                    start_epoch: START_EPOCH,
                    directory: "/work/project".into(),
                    arguments: vec!["opencode".into(), "--continue".into()],
                })
                .collect())
        }

        fn is_running(&mut self, _pid: u32) -> bool {
            !self.state().ends_while_being_located
        }

        fn process_table(&self) -> anyhow::Result<FakeMachine> {
            Ok(self.clone())
        }
    }

    impl ProcessTable for FakeMachine {
        fn environment(&mut self, _pid: u32) -> Option<Environment> {
            self.state().environment_reads += 1;
            Some(Environment::from_entries([
                "TMUX=/tmp/tmux",
                "TMUX_PANE=%1",
            ]))
        }

        fn parent(&mut self, _pid: u32) -> Option<u32> {
            None
        }

        fn controlling_tty(&mut self, _pid: u32) -> anyhow::Result<Option<String>> {
            anyhow::ensure!(!self.state().terminal_unreadable, "ps failed");
            Ok(Some("/dev/ttys001".into()))
        }

        fn application_name(&mut self, _bundle_id: &str) -> Option<String> {
            None
        }
    }

    fn lister_of(machine: &FakeMachine) -> LiveWindowLister<FakeMachine> {
        LiveWindowLister {
            machine: machine.clone(),
            locations: LocationCache::default(),
        }
    }

    fn machine_running(pids: &[u32]) -> FakeMachine {
        let machine = FakeMachine::default();
        machine.state().running = pids.to_vec();
        machine
    }

    #[test]
    fn a_running_process_is_listed_with_where_it_is() {
        let machine = machine_running(&[7]);

        let windows = lister_of(&machine)
            .windows_of("opencode")
            .expect("listing succeeds");

        assert_eq!(
            windows,
            vec![AgentWindow {
                process: SessionProcess {
                    pid: 7,
                    start_time: "Mon Dec  7 14:26:39 2026".into(),
                },
                directory: "/work/project".into(),
                arguments: vec!["opencode".into(), "--continue".into()],
                location: Location::Tmux { pane: "%1".into() },
            }]
        );
    }

    #[test]
    fn a_window_is_located_once_across_refreshes() {
        let machine = machine_running(&[7]);
        let mut lister = lister_of(&machine);

        lister.windows_of("opencode").expect("first listing");
        lister.windows_of("opencode").expect("second listing");

        assert_eq!(machine.state().environment_reads, 1);
    }

    #[test]
    fn a_process_that_ends_while_being_located_is_left_out() {
        let machine = machine_running(&[7]);
        machine.state().terminal_unreadable = true;
        machine.state().ends_while_being_located = true;

        let windows = lister_of(&machine)
            .windows_of("opencode")
            .expect("an ended process is no failure");

        assert!(windows.is_empty());
    }

    #[test]
    fn failing_to_locate_a_running_process_is_reported() {
        let machine = machine_running(&[7]);
        machine.state().terminal_unreadable = true;

        let error = lister_of(&machine)
            .windows_of("opencode")
            .expect_err("the failure is not hidden");

        assert_eq!(
            format!("{error:#}"),
            "locating the window of opencode process 7: ps failed"
        );
    }
}
