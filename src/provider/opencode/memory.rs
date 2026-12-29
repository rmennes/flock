//! Which windows could have shown each listed session, so that closing one neither leaves
//! another to be taken for the session's nor removes a row another could hold.

use std::collections::{HashMap, HashSet};

use crate::model::{EpochMillis, SessionProcess};

use super::server::ServerSession;

/// What one refresh shows about the windows of a session.
pub(super) struct Sighting {
    pub(super) able_to_show: Vec<SessionProcess>,
    /// The windows that name the session or are in its directory.
    pub(super) neighbours: Vec<SessionProcess>,
    /// The end of the latest turn of any session in its directory.
    pub(super) latest_turn_nearby: Option<EpochMillis>,
}

pub(super) struct Pairing {
    /// The end of the latest turn when the windows were noted.
    idle_at: Option<EpochMillis>,
    noted: Sighting,
}

impl Pairing {
    pub(super) fn was_able_to_show(&self, window: &SessionProcess) -> bool {
        self.noted.able_to_show.contains(window)
    }

    /// A window opened since to continue the last session shows it too. Launch times are
    /// too coarse to tell that, so it is told by the window not having been there.
    pub(super) fn could_hold(&self, window: &SessionProcess, is_continuing: bool) -> bool {
        self.was_able_to_show(window) || (is_continuing && !self.noted.neighbours.contains(window))
    }

    fn has_lost_a_neighbour(&self, open_windows: &[&SessionProcess]) -> bool {
        let neighbours = &self.noted.neighbours;
        neighbours
            .iter()
            .any(|window| !open_windows.contains(&window))
    }
}

#[derive(Default)]
pub(super) struct PairingMemory(HashMap<String, Pairing>);

impl PairingMemory {
    fn of(&self, session: &ServerSession) -> Option<&Pairing> {
        self.0
            .get(&session.id)
            .filter(|pairing| pairing.idle_at == session.idle_at)
    }

    /// The pairing of `session`, if a window that could have shown its latest turn has closed.
    pub(super) fn doubt_about(
        &self,
        session: &ServerSession,
        open_windows: &[&SessionProcess],
    ) -> Option<&Pairing> {
        self.of(session).filter(|pairing| {
            let able_to_show = &pairing.noted.able_to_show;
            able_to_show
                .iter()
                .any(|window| !open_windows.contains(&window))
        })
    }

    /// Whether to keep the row of a session that lost its claim when a window closed: claims
    /// move between windows then, so a window still open may well be showing it. A turn
    /// finished nearby since is a window moving on, as it would be without the close.
    pub(super) fn is_held(
        &self,
        session: &ServerSession,
        open_windows: &[&SessionProcess],
        latest_turn_nearby: Option<EpochMillis>,
    ) -> bool {
        self.of(session).is_some_and(|pairing| {
            pairing.noted.latest_turn_nearby == latest_turn_nearby
                && pairing.has_lost_a_neighbour(open_windows)
                && open_windows
                    .iter()
                    .any(|window| pairing.was_able_to_show(window))
        })
    }

    /// Notes the windows of `session`. Once one is gone they are kept until its next turn
    /// ends, as the others have not shown they run it.
    pub(super) fn note(
        &mut self,
        session: &ServerSession,
        sighting: Sighting,
        open_windows: &[&SessionProcess],
    ) {
        let is_settled = self
            .of(session)
            .is_some_and(|pairing| pairing.has_lost_a_neighbour(open_windows));
        if !is_settled {
            let pairing = Pairing {
                idle_at: session.idle_at,
                noted: sighting,
            };
            self.0.insert(session.id.clone(), pairing);
        }
    }

    pub(super) fn forget_all_but(&mut self, session_ids: &HashSet<&str>) {
        self.0.retain(|id, _| session_ids.contains(id.as_str()));
    }
}
