use std::collections::HashMap;

use crate::jump::{self, ProcessTable};
use crate::model::Location;

use super::liveness::ProcessIdentity;

/// Where each live agent process's window is. A process never moves to another window,
/// so each one is located once instead of walking its ancestors on every refresh.
#[derive(Debug, Default)]
pub(super) struct LocationCache(HashMap<ProcessIdentity, Location>);

impl LocationCache {
    /// Failed lookups are not cached, so the next refresh retries them.
    pub(super) fn locate(
        &mut self,
        process: &ProcessIdentity,
        processes: &mut impl ProcessTable,
    ) -> anyhow::Result<Location> {
        if let Some(location) = self.0.get(process) {
            return Ok(location.clone());
        }
        let location = jump::locate_in(processes, process.pid)?;
        self.0.insert(process.clone(), location.clone());
        Ok(location)
    }

    pub(super) fn retain_only(&mut self, live_processes: &[&ProcessIdentity]) {
        self.0
            .retain(|process, _| live_processes.contains(&process));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jump::Environment;

    #[derive(Default)]
    struct CountingProcessTable {
        environment_reads: usize,
    }

    impl ProcessTable for CountingProcessTable {
        fn environment(&mut self, _pid: u32) -> Option<Environment> {
            self.environment_reads += 1;
            Some(Environment::from_entries([
                "TMUX=/tmp/tmux",
                "TMUX_PANE=%1",
            ]))
        }

        fn parent(&mut self, _pid: u32) -> Option<u32> {
            None
        }

        fn controlling_tty(&mut self, _pid: u32) -> anyhow::Result<Option<String>> {
            Ok(Some("/dev/ttys001".into()))
        }

        fn application_name(&mut self, _bundle_id: &str) -> Option<String> {
            None
        }
    }

    fn process(pid: u32, start_time: &str) -> ProcessIdentity {
        ProcessIdentity {
            pid,
            start_time: start_time.into(),
        }
    }

    #[test]
    fn a_known_process_is_not_located_again() {
        let mut cache = LocationCache::default();
        let mut processes = CountingProcessTable::default();
        let agent = process(7, "Mon Dec 7 08:00:00 2026");

        cache.locate(&agent, &mut processes).expect("first lookup");
        let location = cache.locate(&agent, &mut processes).expect("second lookup");

        assert_eq!(location, Location::Tmux { pane: "%1".into() });
        assert_eq!(processes.environment_reads, 1);
    }

    #[test]
    fn a_reused_pid_is_located_afresh() {
        let mut cache = LocationCache::default();
        let mut processes = CountingProcessTable::default();
        cache
            .locate(&process(7, "Mon Dec 7 08:00:00 2026"), &mut processes)
            .expect("first lookup");

        cache
            .locate(&process(7, "Mon Dec 7 09:30:00 2026"), &mut processes)
            .expect("second lookup");

        assert_eq!(processes.environment_reads, 2);
    }

    #[test]
    fn ended_processes_are_forgotten() {
        let mut cache = LocationCache::default();
        let mut processes = CountingProcessTable::default();
        let ended = process(7, "Mon Dec 7 08:00:00 2026");
        cache.locate(&ended, &mut processes).expect("lookup");

        cache.retain_only(&[]);
        cache.locate(&ended, &mut processes).expect("lookup");

        assert_eq!(processes.environment_reads, 2);
    }
}
