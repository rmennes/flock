pub(crate) mod claude;
pub(crate) mod liveness;
mod locations;
pub(crate) mod opencode;
mod windows;

use std::collections::HashSet;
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
    vec![
        Box::new(claude::ClaudeProvider::new()),
        Box::new(opencode::default_provider()),
    ]
}

/// Reads the whole conversation of a session from its transcript, with the same parsing the
/// live tail uses.
pub(crate) fn read_full_chat(agent: Agent, path: &Path) -> anyhow::Result<ChatLog> {
    let chat = match agent {
        Agent::Claude => claude::full_chat::read_full_chat(path).map_err(anyhow::Error::from),
        Agent::OpenCode => Err(anyhow::anyhow!(
            "the chat of an OpenCode session cannot be read yet"
        )),
    };
    chat.with_context(|| format!("reading transcript {}", path.display()))
}

/// What one round of collecting from every provider produced.
pub struct Collection {
    /// The sessions of the providers that answered, those needing the user first.
    pub sessions: Vec<Session>,
    pub answered: Vec<ProviderListing>,
    pub failures: Vec<ProviderFailure>,
}

pub struct ProviderListing {
    pub provider: &'static str,
    pub session_ids: HashSet<String>,
}

pub struct ProviderFailure {
    pub provider: &'static str,
    pub error: anyhow::Error,
}

impl Collection {
    /// True when no provider answered, so `sessions` says nothing about what is running.
    pub fn is_total_failure(&self) -> bool {
        self.answered.is_empty() && !self.failures.is_empty()
    }

    /// Every failure on one line.
    pub fn failure_summary(&self) -> Option<String> {
        let messages: Vec<String> = self
            .failures
            .iter()
            .map(|failure| format!("{:#}", failure.error))
            .collect();
        (!messages.is_empty()).then(|| messages.join("; "))
    }
}

/// Collects from every provider; one failing does not stop the others.
pub fn collect_all(providers: &mut [Box<dyn Provider>]) -> Collection {
    merge_collected(
        providers
            .iter_mut()
            .map(|provider| (provider.name(), provider.collect())),
    )
}

/// Merges what each named provider returned from [`Provider::collect`].
pub(crate) fn merge_collected(
    results: impl IntoIterator<Item = (&'static str, anyhow::Result<Vec<Session>>)>,
) -> Collection {
    let mut collection = Collection {
        sessions: Vec::new(),
        answered: Vec::new(),
        failures: Vec::new(),
    };
    for (name, result) in results {
        match result {
            Ok(sessions) => {
                collection.answered.push(ProviderListing {
                    provider: name,
                    session_ids: sessions
                        .iter()
                        .map(|session| session.session_id.clone())
                        .collect(),
                });
                collection.sessions.extend(sessions);
            }
            Err(error) => collection.failures.push(ProviderFailure {
                provider: name,
                error: error.context(format!("collecting {name} sessions")),
            }),
        }
    }
    model::sort_by_attention(&mut collection.sessions);
    collection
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

        let sessions = collect_all(&mut providers).sessions;

        let order: Vec<Attention> = sessions.iter().map(|session| session.attention).collect();
        assert_eq!(order, vec![Attention::NeedsAnswer, Attention::Working]);
    }

    #[test]
    fn collect_all_names_the_failing_provider_and_keeps_the_others() {
        let mut providers: Vec<Box<dyn Provider>> = vec![
            Box::new(FailingProvider),
            Box::new(FixedProvider(vec![session_with(Attention::Working)])),
        ];

        let collection = collect_all(&mut providers);

        assert_eq!(collection.sessions.len(), 1);
        assert!(!collection.is_total_failure());
        assert_eq!(
            collection.failure_summary().as_deref(),
            Some("collecting failing sessions: session directory unreadable")
        );
    }

    #[test]
    fn collect_all_is_a_total_failure_when_no_provider_answers() {
        let mut providers: Vec<Box<dyn Provider>> = vec![Box::new(FailingProvider)];

        let collection = collect_all(&mut providers);

        assert!(collection.is_total_failure());
    }
}
