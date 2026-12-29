pub(crate) mod claude;
pub(crate) mod liveness;
mod locations;

use std::path::{Path, PathBuf};

use anyhow::Context;

use crate::model::{self, Agent, ChatLog, Session};

/// A source of live sessions for one kind of agent.
pub trait Provider: Send {
    fn name(&self) -> &'static str;

    /// Returns every session this provider currently sees. Called once per tick, so
    /// implementations may keep state between calls (file offsets, caches).
    fn collect(&mut self) -> anyhow::Result<Vec<Session>>;

    /// Directories whose changes should trigger an immediate refresh instead of waiting for
    /// the next tick.
    fn watch_paths(&self) -> anyhow::Result<Vec<PathBuf>> {
        Ok(Vec::new())
    }
}

pub fn default_providers() -> Vec<Box<dyn Provider>> {
    vec![Box::new(claude::ClaudeProvider::new())]
}

/// Reads the whole conversation of a session from its transcript, with the same parsing the
/// live tail uses.
pub(crate) fn read_full_chat(agent: Agent, path: &Path) -> anyhow::Result<ChatLog> {
    let chat = match agent {
        Agent::Claude => claude::full_chat::read_full_chat(path),
    };
    chat.with_context(|| format!("reading transcript {}", path.display()))
}

/// Collects from every provider, sorted with the sessions that need the user first.
pub fn collect_all(providers: &mut [Box<dyn Provider>]) -> anyhow::Result<Vec<Session>> {
    let mut sessions = Vec::new();
    for provider in providers.iter_mut() {
        let collected = provider
            .collect()
            .with_context(|| format!("collecting {} sessions", provider.name()))?;
        sessions.extend(collected);
    }
    model::sort_by_attention(&mut sessions);
    Ok(sessions)
}

/// Reports the same sessions on every tick.
#[cfg(any(test, feature = "demo-support"))]
pub(crate) struct FixedProvider(pub Vec<Session>);

#[cfg(any(test, feature = "demo-support"))]
impl Provider for FixedProvider {
    fn name(&self) -> &'static str {
        "fixed"
    }

    fn collect(&mut self) -> anyhow::Result<Vec<Session>> {
        Ok(self.0.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Attention;

    struct FailingProvider;

    impl Provider for FailingProvider {
        fn name(&self) -> &'static str {
            "failing"
        }

        fn collect(&mut self) -> anyhow::Result<Vec<Session>> {
            anyhow::bail!("session directory unreadable")
        }
    }

    fn session_with(attention: Attention) -> Session {
        Session {
            attention,
            ..Session::default()
        }
    }

    #[test]
    fn collect_all_merges_providers_and_sorts_inbox_first() {
        let mut providers: Vec<Box<dyn Provider>> = vec![
            Box::new(FixedProvider(vec![session_with(Attention::Working)])),
            Box::new(FixedProvider(vec![session_with(Attention::NeedsAnswer)])),
        ];

        let sessions = collect_all(&mut providers).expect("collect succeeds");

        let order: Vec<Attention> = sessions.iter().map(|session| session.attention).collect();
        assert_eq!(order, vec![Attention::NeedsAnswer, Attention::Working]);
    }

    #[test]
    fn collect_all_names_the_failing_provider() {
        let mut providers: Vec<Box<dyn Provider>> = vec![Box::new(FailingProvider)];

        let error = collect_all(&mut providers).expect_err("collect fails");

        assert_eq!(
            format!("{error:#}"),
            "collecting failing sessions: session directory unreadable"
        );
    }
}
