use std::borrow::Cow;
use std::cmp::Reverse;
use std::path::{Path, PathBuf};

use nucleo_matcher::pattern::{Atom, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::model::{Session, Subagent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Name,
    Nickname,
    Title,
    /// Highlights index into [`display_cwd`], not the raw path.
    Cwd,
    GitBranch,
    CurrentTask,
    WaitingReason,
    FirstPrompt,
    LastPrompt,
    AgentType,
    AgentDescription,
}

impl Field {
    fn weight(self) -> u32 {
        match self {
            Field::Name | Field::Nickname | Field::Title | Field::Cwd | Field::GitBranch => 2,
            Field::CurrentTask
            | Field::WaitingReason
            | Field::FirstPrompt
            | Field::LastPrompt
            | Field::AgentType
            | Field::AgentDescription => 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldMatch {
    pub field: Field,
    /// Sorted, deduplicated char positions to highlight in the field's text.
    pub char_indices: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionMatch {
    /// Index into the slice passed to [`Searcher::search`].
    pub session_index: usize,
    pub score: u32,
    /// Empty when the session matched only through its subagents.
    pub field_matches: Vec<FieldMatch>,
    /// Empty without a query: then every subagent counts as matching.
    pub subagent_matches: Vec<SubagentMatch>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentMatch {
    /// Index into the session's `subagents`.
    pub subagent_index: usize,
    pub field_matches: Vec<FieldMatch>,
}

impl SessionMatch {
    pub fn highlights(&self, field: Field) -> &[u32] {
        highlights_of(&self.field_matches, field)
    }

    pub fn subagent_match(&self, subagent_index: usize) -> Option<&SubagentMatch> {
        self.subagent_matches
            .iter()
            .find(|subagent_match| subagent_match.subagent_index == subagent_index)
    }

    fn unranked(session_index: usize) -> Self {
        Self {
            session_index,
            score: 0,
            field_matches: Vec::new(),
            subagent_matches: Vec::new(),
        }
    }
}

impl SubagentMatch {
    pub fn highlights(&self, field: Field) -> &[u32] {
        highlights_of(&self.field_matches, field)
    }
}

fn highlights_of(field_matches: &[FieldMatch], field: Field) -> &[u32] {
    field_matches
        .iter()
        .find(|field_match| field_match.field == field)
        .map_or(&[], |field_match| &field_match.char_indices)
}

/// Fuzzy-matches sessions against a query. Keep one per search bar and reuse it on every
/// keystroke, since the underlying matcher allocates a large scratch buffer.
pub(crate) struct Searcher {
    pattern: Pattern,
    haystack_matcher: HaystackMatcher,
    home: Option<PathBuf>,
}

impl Searcher {
    /// `home` lets a query such as `~/git/flock` match the working directory.
    pub(crate) fn new(home: Option<PathBuf>) -> Self {
        Self {
            pattern: Pattern::default(),
            haystack_matcher: HaystackMatcher {
                matcher: Matcher::new(Config::DEFAULT),
                haystack_chars: Vec::new(),
            },
            home,
        }
    }

    /// Returns the sessions matching `query`, most relevant first. Every whitespace-separated
    /// word of the query must match some field; nucleo's `'exact`, `^prefix`, `suffix$` and
    /// `!negation` syntax applies per word. An empty query returns every session in its
    /// original order.
    ///
    /// A session scores, per query word, the best of its field scores with identity fields
    /// (name, title, directory, branch) counted double; the word scores are summed. Equal scores
    /// keep inbox sessions first, then the original order.
    ///
    /// A subagent matches on its type and description, with every word matching within that
    /// one subagent. A session none of whose own fields match is still returned when one of
    /// its subagents does, scored as its best subagent.
    pub(crate) fn search(&mut self, sessions: &[Session], query: &str) -> Vec<SessionMatch> {
        self.pattern
            .reparse(query, CaseMatching::Smart, Normalization::Smart);
        if self.pattern.atoms.is_empty() {
            return (0..sessions.len()).map(SessionMatch::unranked).collect();
        }
        let mut matches: Vec<SessionMatch> = sessions
            .iter()
            .enumerate()
            .filter_map(|(session_index, session)| self.match_session(session_index, session))
            .collect();
        matches.sort_by_key(|session_match| {
            let session = &sessions[session_match.session_index];
            (
                Reverse(session_match.score),
                !session.attention.is_inbox(),
                session_match.session_index,
            )
        });
        matches
    }

    fn match_session(&mut self, session_index: usize, session: &Session) -> Option<SessionMatch> {
        let haystacks = session_haystacks(session, self.home.as_deref());
        let own_match = self.match_haystacks(&haystacks);
        let subagent_scores: Vec<(u32, SubagentMatch)> = session
            .subagents
            .iter()
            .enumerate()
            .filter_map(|(subagent_index, subagent)| {
                let (score, field_matches) = self.match_haystacks(&subagent_haystacks(subagent))?;
                Some((
                    score,
                    SubagentMatch {
                        subagent_index,
                        field_matches,
                    },
                ))
            })
            .collect();
        let best_subagent_score = subagent_scores.iter().map(|(score, _)| *score).max();
        let subagent_matches = subagent_scores
            .into_iter()
            .map(|(_, subagent_match)| subagent_match)
            .collect();
        let (score, field_matches) = match own_match {
            Some(own_match) => own_match,
            None => (best_subagent_score?, Vec::new()),
        };
        Some(SessionMatch {
            session_index,
            score,
            field_matches,
            subagent_matches,
        })
    }

    /// Every positive word must match some haystack and no negated word may.
    fn match_haystacks(&mut self, haystacks: &[Haystack]) -> Option<(u32, Vec<FieldMatch>)> {
        let mut field_matches = Vec::new();
        let mut score = 0;
        for atom in &self.pattern.atoms {
            if atom.negative {
                if self.haystack_matcher.is_excluded_by(atom, haystacks) {
                    return None;
                }
                continue;
            }
            let atom_match = self.haystack_matcher.match_atom(atom, haystacks)?;
            score += atom_match.best_weighted_score;
            for hit in atom_match.best_hit_per_field {
                merge_highlights(&mut field_matches, hit);
            }
        }
        for field_match in &mut field_matches {
            field_match.char_indices.sort_unstable();
            field_match.char_indices.dedup();
        }
        Some((score, field_matches))
    }
}

struct Haystack<'a> {
    field: Field,
    text: Cow<'a, str>,
    /// Leading chars that the displayed form collapses into a single `~`.
    collapsed_home_chars: u32,
}

impl Haystack<'_> {
    fn to_display_index(&self, char_index: u32) -> u32 {
        if self.collapsed_home_chars == 0 {
            return char_index;
        }
        (char_index + 1).saturating_sub(self.collapsed_home_chars)
    }
}

struct FieldHit {
    field: Field,
    weighted_score: u32,
    display_indices: Vec<u32>,
}

struct AtomMatch {
    best_weighted_score: u32,
    best_hit_per_field: Vec<FieldHit>,
}

struct HaystackMatcher {
    matcher: Matcher,
    haystack_chars: Vec<char>,
}

impl HaystackMatcher {
    fn match_atom(&mut self, atom: &Atom, haystacks: &[Haystack]) -> Option<AtomMatch> {
        let mut best_hit_per_field: Vec<FieldHit> = Vec::new();
        for haystack in haystacks {
            let Some(hit) = self.match_haystack(atom, haystack) else {
                continue;
            };
            match best_hit_per_field
                .iter_mut()
                .find(|existing| existing.field == hit.field)
            {
                Some(existing) if existing.weighted_score >= hit.weighted_score => {}
                Some(existing) => *existing = hit,
                None => best_hit_per_field.push(hit),
            }
        }
        let best_weighted_score = best_hit_per_field
            .iter()
            .map(|hit| hit.weighted_score)
            .max()?;
        Some(AtomMatch {
            best_weighted_score,
            best_hit_per_field,
        })
    }

    fn match_haystack(&mut self, atom: &Atom, haystack: &Haystack) -> Option<FieldHit> {
        let mut char_indices = Vec::new();
        let utf32_haystack = to_utf32(&haystack.text, &mut self.haystack_chars);
        let score = atom.indices(utf32_haystack, &mut self.matcher, &mut char_indices)?;
        Some(FieldHit {
            field: haystack.field,
            weighted_score: u32::from(score) * haystack.field.weight(),
            display_indices: char_indices
                .into_iter()
                .map(|char_index| haystack.to_display_index(char_index))
                .collect(),
        })
    }

    fn is_excluded_by(&mut self, negative_atom: &Atom, haystacks: &[Haystack]) -> bool {
        haystacks.iter().any(|haystack| {
            let utf32_haystack = to_utf32(&haystack.text, &mut self.haystack_chars);
            negative_atom
                .score(utf32_haystack, &mut self.matcher)
                .is_none()
        })
    }
}

fn merge_highlights(field_matches: &mut Vec<FieldMatch>, hit: FieldHit) {
    match field_matches
        .iter_mut()
        .find(|field_match| field_match.field == hit.field)
    {
        Some(field_match) => field_match.char_indices.extend(hit.display_indices),
        None => field_matches.push(FieldMatch {
            field: hit.field,
            char_indices: hit.display_indices,
        }),
    }
}

/// Unlike `Utf32Str::new`, which indexes grapheme clusters, this indexes chars so highlight
/// positions line up with `str::chars`.
fn to_utf32<'a>(text: &'a str, chars: &'a mut Vec<char>) -> Utf32Str<'a> {
    if text.is_ascii() {
        return Utf32Str::Ascii(text.as_bytes());
    }
    chars.clear();
    chars.extend(text.chars());
    Utf32Str::Unicode(chars)
}

fn session_haystacks<'a>(session: &'a Session, home: Option<&Path>) -> Vec<Haystack<'a>> {
    let mut haystacks = vec![plain_haystack(Field::Name, &session.name)];
    haystacks.extend(cwd_haystacks(&session.cwd, home));
    let optional_fields = [
        (Field::Nickname, &session.nickname),
        (Field::Title, &session.title),
        (Field::GitBranch, &session.git_branch),
        (Field::CurrentTask, &session.current_task),
        (Field::WaitingReason, &session.waiting_reason),
        (Field::FirstPrompt, &session.first_prompt),
        (Field::LastPrompt, &session.last_prompt),
    ];
    haystacks.extend(
        optional_fields
            .into_iter()
            .filter_map(|(field, text)| Some(plain_haystack(field, text.as_deref()?))),
    );
    haystacks
}

fn subagent_haystacks(subagent: &Subagent) -> Vec<Haystack<'_>> {
    let mut haystacks = vec![plain_haystack(Field::AgentType, &subagent.agent_type)];
    if let Some(description) = &subagent.description {
        haystacks.push(plain_haystack(Field::AgentDescription, description));
    }
    haystacks
}

fn plain_haystack(field: Field, text: &str) -> Haystack<'_> {
    Haystack {
        field,
        text: Cow::Borrowed(text),
        collapsed_home_chars: 0,
    }
}

fn cwd_haystacks<'a>(cwd: &'a Path, home: Option<&Path>) -> Vec<Haystack<'a>> {
    let absolute = cwd.to_string_lossy();
    let displayed = display_cwd(cwd, home);
    if displayed == absolute {
        return vec![plain_haystack_owned(Field::Cwd, displayed)];
    }
    let collapsed_home_chars = (absolute.chars().count() + 1 - displayed.chars().count()) as u32;
    vec![
        plain_haystack_owned(Field::Cwd, displayed),
        Haystack {
            field: Field::Cwd,
            text: absolute,
            collapsed_home_chars,
        },
    ]
}

fn plain_haystack_owned(field: Field, text: String) -> Haystack<'static> {
    Haystack {
        field,
        text: Cow::Owned(text),
        collapsed_home_chars: 0,
    }
}

/// The working directory as the search highlights expect it: under `home`, shortened to `~`.
pub(crate) fn display_cwd(cwd: &Path, home: Option<&Path>) -> String {
    let Some(relative) = home.and_then(|home| cwd.strip_prefix(home).ok()) else {
        return cwd.display().to_string();
    };
    if relative.as_os_str().is_empty() {
        return "~".to_owned();
    }
    format!("~/{}", relative.display())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HighlightSpan<'a> {
    pub text: &'a str,
    pub is_match: bool,
}

/// Splits `text` into runs of matched and unmatched chars, ready to become styled spans.
pub(crate) fn highlight_spans<'a>(text: &'a str, char_indices: &[u32]) -> Vec<HighlightSpan<'a>> {
    let mut spans: Vec<HighlightSpan> = Vec::new();
    let mut run_start = 0;
    let mut run_is_match = false;
    for (char_position, (byte_offset, _)) in text.char_indices().enumerate() {
        let is_match = char_indices.binary_search(&(char_position as u32)).is_ok();
        if is_match != run_is_match && byte_offset > run_start {
            spans.push(HighlightSpan {
                text: &text[run_start..byte_offset],
                is_match: run_is_match,
            });
            run_start = byte_offset;
        }
        run_is_match = is_match;
    }
    if run_start < text.len() {
        spans.push(HighlightSpan {
            text: &text[run_start..],
            is_match: run_is_match,
        });
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Attention;

    const HOME: &str = "/home/dev";

    fn searcher() -> Searcher {
        Searcher::new(Some(PathBuf::from(HOME)))
    }

    fn named(name: &str) -> Session {
        Session {
            name: name.into(),
            ..Session::default()
        }
    }

    fn matched_indices(matches: &[SessionMatch]) -> Vec<usize> {
        matches
            .iter()
            .map(|session_match| session_match.session_index)
            .collect()
    }

    #[test]
    fn empty_query_returns_all_sessions_in_original_order() {
        let sessions = vec![named("zeta"), named("alpha"), named("mid")];

        let matches = searcher().search(&sessions, "  ");

        assert_eq!(matched_indices(&matches), vec![0, 1, 2]);
        assert!(matches.iter().all(|m| m.field_matches.is_empty()));
    }

    #[test]
    fn partial_repo_name_narrows_to_that_session() {
        let sessions = vec![named("abtop"), named("flock"), named("ratatui")];

        let matches = searcher().search(&sessions, "floc");

        assert_eq!(matched_indices(&matches), vec![1]);
    }

    #[test]
    fn path_fragment_matches_cwd() {
        let sessions = vec![
            Session {
                cwd: PathBuf::from("/home/dev/git/rmennes/flock"),
                ..named("one")
            },
            Session {
                cwd: PathBuf::from("/home/dev/git/other/abtop"),
                ..named("two")
            },
        ];

        let matches = searcher().search(&sessions, "rmennes/fl");

        assert_eq!(matched_indices(&matches), vec![0]);
    }

    #[test]
    fn home_relative_query_matches_cwd_under_home() {
        let sessions = vec![
            Session {
                cwd: PathBuf::from("/opt/git/flock"),
                ..named("one")
            },
            Session {
                cwd: PathBuf::from("/home/dev/git/flock"),
                ..named("two")
            },
        ];

        let matches = searcher().search(&sessions, "^~/git");

        assert_eq!(matched_indices(&matches), vec![1]);
        assert_eq!(matches[0].highlights(Field::Cwd), &[0, 1, 2, 3, 4]);
    }

    #[test]
    fn absolute_path_query_highlights_the_home_shortened_cwd() {
        let sessions = vec![Session {
            cwd: PathBuf::from("/home/dev/git/flock"),
            ..named("one")
        }];

        let matches = searcher().search(&sessions, "'/home/dev/git");

        assert_eq!(matches[0].highlights(Field::Cwd), &[0, 1, 2, 3, 4]);
    }

    #[test]
    fn every_word_of_a_multi_word_query_must_match_some_field() {
        let sessions = vec![
            Session {
                git_branch: Some("feature/search".into()),
                ..named("flock")
            },
            Session {
                git_branch: Some("main".into()),
                ..named("flock")
            },
            Session {
                git_branch: Some("main".into()),
                ..named("abtop")
            },
        ];

        let matches = searcher().search(&sessions, "flock main");

        assert_eq!(matched_indices(&matches), vec![1]);
    }

    #[test]
    fn negated_word_excludes_sessions_where_any_field_matches() {
        let sessions = vec![
            Session {
                git_branch: Some("main".into()),
                ..named("flock")
            },
            named("flock"),
        ];

        let matches = searcher().search(&sessions, "flock !main");

        assert_eq!(matched_indices(&matches), vec![1]);
    }

    #[test]
    fn lowercase_query_ignores_case() {
        let sessions = vec![named("Flock")];

        let matches = searcher().search(&sessions, "flock");

        assert_eq!(matched_indices(&matches), vec![0]);
    }

    #[test]
    fn query_with_uppercase_respects_case() {
        let sessions = vec![named("flock"), named("Flock")];

        let matches = searcher().search(&sessions, "Flock");

        assert_eq!(matched_indices(&matches), vec![1]);
    }

    #[test]
    fn plain_ascii_query_matches_accented_text() {
        let sessions = vec![named("café-app")];

        let matches = searcher().search(&sessions, "cafe");

        assert_eq!(matched_indices(&matches), vec![0]);
        assert_eq!(matches[0].highlights(Field::Name), &[0, 1, 2, 3]);
    }

    #[test]
    fn prompt_only_match_ranks_below_name_match() {
        let sessions = vec![
            Session {
                last_prompt: Some("add search to flock".into()),
                ..named("abtop")
            },
            named("flock"),
        ];

        let matches = searcher().search(&sessions, "flock");

        assert_eq!(matched_indices(&matches), vec![1, 0]);
        assert_eq!(
            matches[1].highlights(Field::LastPrompt),
            &[14, 15, 16, 17, 18]
        );
        assert!(matches[1].highlights(Field::Name).is_empty());
    }

    #[test]
    fn title_match_ranks_with_name_matches_above_prompt_matches() {
        let sessions = vec![
            Session {
                last_prompt: Some("fix the login form".into()),
                ..named("abtop")
            },
            Session {
                title: Some("Fix login form validation".into()),
                ..named("webapp-d0")
            },
        ];

        let matches = searcher().search(&sessions, "login");

        assert_eq!(matched_indices(&matches), vec![1, 0]);
        assert_eq!(matches[0].highlights(Field::Title), &[4, 5, 6, 7, 8]);
    }

    #[test]
    fn highlights_cover_matched_chars_of_every_matching_field() {
        let sessions = vec![Session {
            current_task: Some("Reading flock.rs".into()),
            ..named("my-flock")
        }];

        let matches = searcher().search(&sessions, "flock");

        assert_eq!(matches[0].highlights(Field::Name), &[3, 4, 5, 6, 7]);
        assert_eq!(
            matches[0].highlights(Field::CurrentTask),
            &[8, 9, 10, 11, 12]
        );
    }

    #[test]
    fn equal_scores_put_inbox_sessions_first() {
        let sessions = vec![
            Session {
                attention: Attention::Working,
                ..named("flock")
            },
            Session {
                attention: Attention::Idle,
                ..named("flock")
            },
            Session {
                attention: Attention::NeedsAnswer,
                ..named("flock")
            },
        ];

        let matches = searcher().search(&sessions, "flock");

        assert_eq!(matched_indices(&matches), vec![2, 0, 1]);
    }

    fn with_subagent(name: &str, agent_type: &str, description: &str) -> Session {
        Session {
            subagents: vec![Subagent {
                agent_type: agent_type.into(),
                description: Some(description.into()),
                ..Subagent::default()
            }],
            ..named(name)
        }
    }

    #[test]
    fn a_session_matches_through_its_subagent_description() {
        let sessions = vec![
            named("other"),
            with_subagent("busy", "Explore", "find the auth handlers"),
        ];

        let matches = searcher().search(&sessions, "auth");

        assert_eq!(matched_indices(&matches), vec![1]);
        assert!(matches[0].field_matches.is_empty());
        let subagent_match = matches[0].subagent_match(0).expect("subagent matched");
        assert_eq!(
            subagent_match.highlights(Field::AgentDescription),
            &[9, 10, 11, 12]
        );
    }

    #[test]
    fn every_word_must_match_within_the_same_subagent() {
        let sessions = vec![Session {
            subagents: vec![
                Subagent {
                    agent_type: "Explore".into(),
                    ..Subagent::default()
                },
                Subagent {
                    agent_type: "reviewer".into(),
                    ..Subagent::default()
                },
            ],
            ..named("busy")
        }];

        let matches = searcher().search(&sessions, "Explore reviewer");

        assert!(matches.is_empty());
    }

    #[test]
    fn a_session_match_ranks_above_a_subagent_only_match() {
        let sessions = vec![
            with_subagent("busy", "flock-helper", "help"),
            named("flock"),
        ];

        let matches = searcher().search(&sessions, "flock");

        assert_eq!(matched_indices(&matches), vec![1, 0]);
    }

    #[test]
    fn display_cwd_shortens_home_to_tilde() {
        let home = Path::new(HOME);

        assert_eq!(display_cwd(Path::new("/home/dev/git"), Some(home)), "~/git");
        assert_eq!(display_cwd(Path::new("/home/dev"), Some(home)), "~");
        assert_eq!(display_cwd(Path::new("/opt/git"), Some(home)), "/opt/git");
        assert_eq!(
            display_cwd(Path::new("/home/dev/git"), None),
            "/home/dev/git"
        );
    }

    #[test]
    fn highlight_spans_split_text_into_matched_runs() {
        let spans = highlight_spans("my-flöck", &[3, 4, 5]);

        assert_eq!(
            spans,
            vec![
                HighlightSpan {
                    text: "my-",
                    is_match: false
                },
                HighlightSpan {
                    text: "flö",
                    is_match: true
                },
                HighlightSpan {
                    text: "ck",
                    is_match: false
                },
            ]
        );
    }

    #[test]
    fn highlight_spans_without_indices_is_one_plain_span() {
        let spans = highlight_spans("flock", &[]);

        assert_eq!(
            spans,
            vec![HighlightSpan {
                text: "flock",
                is_match: false
            }]
        );
    }
}
