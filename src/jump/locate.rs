use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, anyhow};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use super::ghostty;
use super::kitty;
use super::vscode;
use super::wezterm;
use super::zellij;
use crate::command_line::CommandLine;
use crate::model::Location;

pub(super) const JETBRAINS_TERMINAL: &str = "JetBrains-JediTerm";
/// `TERM` values a terminal sets itself, so its `TERM_PROGRAM` was inherited.
pub(super) const TERMS_OF_OTHER_TERMINALS: [&str; 2] = ["xterm-kitty", "alacritty"];
const JETBRAINS_BUNDLE_PREFIX: &str = "com.jetbrains.";
const ITERM_TERM_PROGRAM: &str = "iTerm.app";
const GHOSTTY_TERM_PROGRAM: &str = "ghostty";
const MAX_ANCESTOR_DEPTH: usize = 64;
const BUNDLE_NAME_KEYS: [&str; 2] = ["CFBundleDisplayName", "CFBundleName"];

/// A process's environment variables. Empty values count as unset.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Environment(HashMap<String, String>);

impl Environment {
    /// Parses `KEY=VALUE` entries; values may contain spaces and further `=` signs.
    pub(crate) fn from_entries<I, S>(entries: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let variables = entries
            .into_iter()
            .filter_map(|entry| {
                let (key, value) = entry.as_ref().split_once('=')?;
                Some((key.to_string(), value.to_string()))
            })
            .collect();
        Self(variables)
    }

    pub(crate) fn get(&self, key: &str) -> Option<&str> {
        self.0
            .get(key)
            .map(String::as_str)
            .filter(|value| !value.is_empty())
    }
}

/// The view of running processes that [`locate_in`] needs, injectable for tests.
pub(crate) trait ProcessTable {
    /// The process's environment, or `None` when the process is gone.
    fn environment(&mut self, pid: u32) -> Option<Environment>;
    fn parent(&mut self, pid: u32) -> Option<u32>;
    /// The controlling terminal as a device path such as `/dev/ttys007`.
    fn controlling_tty(&mut self, pid: u32) -> anyhow::Result<Option<String>>;
    /// The display name of the installed app with this bundle id, `None` when unknown.
    fn application_name(&mut self, bundle_id: &str) -> Option<String>;
}

/// Works out where the window of the agent running as `pid` lives, from its environment
/// or, when that carries no marker, the nearest ancestor's.
pub(crate) fn locate_in(processes: &mut impl ProcessTable, pid: u32) -> anyhow::Result<Location> {
    let mut current = pid;
    for _ in 0..MAX_ANCESTOR_DEPTH {
        let Some(environment) = processes.environment(current) else {
            return Ok(Location::Unknown);
        };
        let location = classify(&environment, || processes.controlling_tty(current))?;
        if location != Location::Unknown {
            return Ok(with_application_name(processes, location));
        }
        match processes.parent(current) {
            Some(parent) if parent > 1 && parent != current => current = parent,
            _ => return Ok(Location::Unknown),
        }
    }
    Ok(Location::Unknown)
}

fn with_application_name(processes: &mut impl ProcessTable, location: Location) -> Location {
    match location {
        Location::App {
            bundle_id,
            name: None,
        } => {
            let name = processes.application_name(&bundle_id);
            Location::App { bundle_id, name }
        }
        other => other,
    }
}

/// Picks the most specific location the environment's markers support.
pub(super) fn classify(
    environment: &Environment,
    controlling_tty: impl FnOnce() -> anyhow::Result<Option<String>>,
) -> anyhow::Result<Location> {
    // An editor started with `code` from a multiplexer passes its pane variables on, and keys
    // sent there would reach the wrong pane. tmux, Rex and cmux replace TERM_PROGRAM when
    // they run inside the editor's terminal. Zellij does not, so it resolves to the editor.
    if let Some(editor_bundle_id) = vscode::terminal_bundle_id(environment) {
        // Without a terminal the markers were inherited from an app started in the editor.
        if controlling_tty()?.is_some() {
            return Ok(Location::VsCode {
                bundle_id: editor_bundle_id.to_string(),
            });
        }
        return hosting_app_location(environment, || Ok(None));
    }
    // A pane started from an IDE terminal or iTerm2 carries that host's markers too,
    // so the multiplexers win.
    if let Some(location) = multiplexer_location(environment) {
        // Apps started from a pane inherit its markers, but the agents they host
        // themselves have no terminal.
        return match controlling_tty()? {
            Some(_) => Ok(location),
            None => hosting_app_location(environment, || Ok(None)),
        };
    }
    hosting_app_location(environment, controlling_tty)
}

fn hosting_app_location(
    environment: &Environment,
    controlling_tty: impl FnOnce() -> anyhow::Result<Option<String>>,
) -> anyhow::Result<Location> {
    let bundle_id = environment.get("__CFBundleIdentifier");
    if environment.get("TERMINAL_EMULATOR") == Some(JETBRAINS_TERMINAL)
        && let Some(bundle_id) = bundle_id
        && !is_inside_another_terminal(environment, bundle_id)
    {
        return Ok(Location::JetBrains {
            bundle_id: bundle_id.to_string(),
        });
    }
    if let Some(marker) = terminal_marker(environment, bundle_id)
        && let Some(tty) = controlling_tty()?
        && let Some(location) = marker.into_location(tty)
    {
        return Ok(location);
    }
    Ok(bundle_id.map_or(Location::Unknown, app_location))
}

/// A terminal or editor started from a JetBrains terminal keeps its TERMINAL_EMULATOR.
fn is_inside_another_terminal(environment: &Environment, bundle_id: &str) -> bool {
    kitty::location(environment).is_some()
        || [ghostty::BUNDLE_ID, wezterm::BUNDLE_ID].contains(&bundle_id)
        || vscode::is_editor(bundle_id)
}

/// A terminal the markers name, which only counts once the process has a controlling TTY.
enum TerminalMarker<'a> {
    Kitty(Location),
    ITerm,
    Ghostty,
    WezTerm(&'a Environment),
}

impl TerminalMarker<'_> {
    /// `None` when the other markers show the terminal's variables were only inherited.
    fn into_location(self, tty: String) -> Option<Location> {
        match self {
            Self::WezTerm(environment) => wezterm::location(environment, tty),
            Self::Kitty(location) => Some(location),
            Self::ITerm => Some(Location::ITerm { tty }),
            Self::Ghostty => Some(Location::Ghostty { tty }),
        }
    }
}

fn terminal_marker<'a>(
    environment: &'a Environment,
    bundle_id: Option<&str>,
) -> Option<TerminalMarker<'a>> {
    // A kitty started from another terminal inherits its TERM_PROGRAM, so kitty goes first.
    if let Some(location) = kitty::location(environment) {
        return Some(TerminalMarker::Kitty(location));
    }
    match environment.get("TERM_PROGRAM")? {
        ITERM_TERM_PROGRAM => Some(TerminalMarker::ITerm),
        // Apps started from a Ghostty shell inherit TERM_PROGRAM, so the bundle has to
        // be Ghostty's too.
        GHOSTTY_TERM_PROGRAM if bundle_id == Some(ghostty::BUNDLE_ID) => {
            Some(TerminalMarker::Ghostty)
        }
        wezterm::TERM_PROGRAM => Some(TerminalMarker::WezTerm(environment)),
        _ => None,
    }
}

fn multiplexer_location(environment: &Environment) -> Option<Location> {
    if let Some(block_id) = environment.get("REX_BLOCK") {
        return Some(Location::Rex {
            block_id: block_id.to_string(),
        });
    }
    if let Some(workspace_id) = environment.get("CMUX_WORKSPACE_ID") {
        return Some(Location::Cmux {
            workspace_id: workspace_id.to_string(),
        });
    }
    if let Some(pane) = environment
        .get("TMUX_PANE")
        .filter(|_| environment.get("TMUX").is_some())
    {
        return Some(Location::Tmux {
            pane: pane.to_string(),
        });
    }
    zellij::location(environment)
}

/// Agents hosted inside an IDE, such as its Claude plugin or extension, belong to a
/// project window just like the IDE's terminal does.
fn app_location(bundle_id: &str) -> Location {
    if bundle_id.starts_with(JETBRAINS_BUNDLE_PREFIX) {
        return Location::JetBrains {
            bundle_id: bundle_id.to_string(),
        };
    }
    if vscode::is_editor(bundle_id) {
        return Location::VsCode {
            bundle_id: bundle_id.to_string(),
        };
    }
    Location::App {
        bundle_id: bundle_id.to_string(),
        name: None,
    }
}

/// Turns `ps -o tty=` output into a device path. Without a controlling terminal macOS
/// prints `??` and Linux `?`.
pub(super) fn parse_tty(ps_output: &str) -> Option<String> {
    let tty = ps_output.trim();
    if tty.is_empty() || tty == "??" || tty == "?" {
        return None;
    }
    Some(format!("/dev/{tty}"))
}

fn is_plain_bundle_id(bundle_id: &str) -> bool {
    !bundle_id.is_empty()
        && bundle_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-')
}

fn first_app_bundle(mdfind_output: &str) -> Option<&Path> {
    mdfind_output
        .lines()
        .map(Path::new)
        .find(|path| path.extension().is_some_and(|extension| extension == "app"))
}

fn read_bundle_name(app_bundle: &Path) -> Option<String> {
    let info_plist = app_bundle.join("Contents/Info.plist");
    let plist_name = BUNDLE_NAME_KEYS.iter().find_map(|key| {
        let output = CommandLine::new(
            "plutil",
            [
                "-extract",
                key,
                "raw",
                "-o",
                "-",
                &info_plist.to_string_lossy(),
            ],
        )
        .run_for_stdout()
        // Bundles lack some of these keys, and plutil exits non-zero for a missing one.
        .ok()?;
        let name = output.trim();
        (!name.is_empty()).then(|| name.to_owned())
    });
    plist_name.or_else(|| {
        app_bundle
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
    })
}

/// Reads the running system. macOS exposes the environment of the user's own
/// processes, which covers every agent flock shows. Each process is read at most once
/// per table, so share one table across the sessions of a refresh: agents launched
/// from the same IDE or terminal share their ancestors.
pub(crate) struct LiveProcessTable {
    system: System,
    refreshed_pids: HashSet<u32>,
}

impl LiveProcessTable {
    pub(crate) fn new() -> anyhow::Result<Self> {
        let system =
            System::new().map_err(|error| anyhow!("opening the process table: {error}"))?;
        Ok(Self {
            system,
            refreshed_pids: HashSet::new(),
        })
    }

    fn refreshed_process(&mut self, pid: u32) -> Option<&sysinfo::Process> {
        let sysinfo_pid = Pid::from_u32(pid);
        if self.refreshed_pids.insert(pid) {
            self.system.refresh_processes_specifics(
                ProcessesToUpdate::Some(&[sysinfo_pid]),
                true,
                ProcessRefreshKind::nothing().with_environ(UpdateKind::Always),
            );
        }
        self.system.process(sysinfo_pid)
    }
}

impl ProcessTable for LiveProcessTable {
    fn environment(&mut self, pid: u32) -> Option<Environment> {
        let process = self.refreshed_process(pid)?;
        Some(Environment::from_entries(
            process
                .environ()
                .iter()
                .map(|entry| entry.to_string_lossy()),
        ))
    }

    fn parent(&mut self, pid: u32) -> Option<u32> {
        self.refreshed_process(pid)?.parent().map(Pid::as_u32)
    }

    fn controlling_tty(&mut self, pid: u32) -> anyhow::Result<Option<String>> {
        let output = CommandLine::new("ps", ["-o", "tty=", "-p", &pid.to_string()])
            .run_for_stdout()
            .with_context(|| format!("reading the terminal of process {pid}"))?;
        Ok(parse_tty(&output))
    }

    fn application_name(&mut self, bundle_id: &str) -> Option<String> {
        if !is_plain_bundle_id(bundle_id) {
            return None;
        }
        let query = format!("kMDItemCFBundleIdentifier == '{bundle_id}'");
        // The name only labels the location, so a failed lookup shows the bundle id instead.
        let found = CommandLine::new("mdfind", [query]).run_for_stdout().ok()?;
        read_bundle_name(first_app_bundle(&found)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn environment(entries: &[&str]) -> Environment {
        Environment::from_entries(entries)
    }

    fn no_tty() -> anyhow::Result<Option<String>> {
        Ok(None)
    }

    fn tty(device: &str) -> impl FnOnce() -> anyhow::Result<Option<String>> {
        move || Ok(Some(device.to_string()))
    }

    fn classify_markers(
        markers: &[&str],
        controlling_tty: impl FnOnce() -> anyhow::Result<Option<String>>,
    ) -> Location {
        classify(&environment(markers), controlling_tty).expect("classify succeeds")
    }

    #[test]
    fn environment_keeps_spaces_and_equals_signs_in_values() {
        let parsed = environment(&["PROMPT=a b = c", "EMPTY=", "MALFORMED"]);

        assert_eq!(parsed.get("PROMPT"), Some("a b = c"));
        assert_eq!(parsed.get("EMPTY"), None);
        assert_eq!(parsed.get("MALFORMED"), None);
    }

    #[test]
    fn classify_reads_the_rex_block() {
        let location = classify_markers(
            &[
                "TERM_PROGRAM=rex",
                "REX_BLOCK=block:01a2",
                "REX_SESSION=session:01a1",
            ],
            tty("/dev/ttys001"),
        );

        assert_eq!(
            location,
            Location::Rex {
                block_id: "block:01a2".into()
            }
        );
    }

    #[test]
    fn classify_prefers_rex_over_the_ide_that_launched_it() {
        let location = classify_markers(
            &[
                "REX_BLOCK=block:01a2",
                "TERMINAL_EMULATOR=JetBrains-JediTerm",
                "__CFBundleIdentifier=com.jetbrains.goland",
            ],
            tty("/dev/ttys001"),
        );

        assert!(matches!(location, Location::Rex { .. }));
    }

    #[test]
    fn classify_prefers_cmux_over_tmux() {
        let location = classify_markers(
            &[
                "CMUX_WORKSPACE_ID=ws-1",
                "TMUX=/tmp/tmux-501/default,1,0",
                "TMUX_PANE=%3",
            ],
            tty("/dev/ttys001"),
        );

        assert_eq!(
            location,
            Location::Cmux {
                workspace_id: "ws-1".into()
            }
        );
    }

    #[test]
    fn classify_prefers_the_tmux_pane_over_the_hosting_terminal() {
        let location = classify_markers(
            &[
                "TMUX=/tmp/tmux-501/default,1,0",
                "TMUX_PANE=%3",
                "TERM_PROGRAM=iTerm.app",
            ],
            tty("/dev/ttys001"),
        );

        assert_eq!(location, Location::Tmux { pane: "%3".into() });
    }

    #[test]
    fn classify_ignores_a_tmux_pane_without_a_tmux_server() {
        assert_eq!(
            classify_markers(&["TMUX_PANE=%3"], no_tty),
            Location::Unknown
        );
    }

    const ZELLIJ_MARKERS: [&str; 3] = ["ZELLIJ=0", "ZELLIJ_SESSION_NAME=work", "ZELLIJ_PANE_ID=3"];

    #[test]
    fn classify_prefers_the_zellij_pane_over_the_hosting_terminal() {
        let markers = [&ZELLIJ_MARKERS[..], &["TERM_PROGRAM=iTerm.app"]].concat();

        let location = classify_markers(&markers, tty("/dev/ttys001"));

        assert!(matches!(location, Location::Zellij { .. }));
    }

    #[test]
    fn classify_prefers_the_zellij_pane_over_inherited_kitty_markers() {
        let markers = [
            &ZELLIJ_MARKERS[..],
            &["TERM=xterm-kitty", "KITTY_WINDOW_ID=1"],
        ]
        .concat();

        let location = classify_markers(&markers, tty("/dev/ttys001"));

        assert!(matches!(location, Location::Zellij { .. }));
    }

    #[test]
    fn classify_prefers_tmux_over_zellij() {
        let markers = [
            &ZELLIJ_MARKERS[..],
            &["TMUX=/tmp/tmux-501/default,1,0", "TMUX_PANE=%3"],
        ]
        .concat();

        let location = classify_markers(&markers, tty("/dev/ttys001"));

        assert_eq!(location, Location::Tmux { pane: "%3".into() });
    }

    #[test]
    fn classify_ignores_zellij_markers_leaked_into_an_app_hosted_agent() {
        let markers = [
            &ZELLIJ_MARKERS[..],
            &["__CFBundleIdentifier=com.anthropic.claudefordesktop"],
        ]
        .concat();

        let location = classify_markers(&markers, no_tty);

        assert_eq!(
            location,
            Location::App {
                bundle_id: "com.anthropic.claudefordesktop".into(),
                name: None
            }
        );
    }

    #[test]
    fn classify_reads_the_jetbrains_terminal() {
        let location = classify_markers(
            &[
                "TERMINAL_EMULATOR=JetBrains-JediTerm",
                "__CFBundleIdentifier=com.jetbrains.goland",
            ],
            no_tty,
        );

        assert_eq!(
            location,
            Location::JetBrains {
                bundle_id: "com.jetbrains.goland".into()
            }
        );
    }

    #[test]
    fn classify_places_ide_hosted_agents_in_the_ide_window() {
        let location = classify_markers(&["__CFBundleIdentifier=com.jetbrains.intellij"], no_tty);

        assert_eq!(
            location,
            Location::JetBrains {
                bundle_id: "com.jetbrains.intellij".into()
            }
        );
    }

    #[test]
    fn classify_reads_the_iterm_tty() {
        let location = classify_markers(
            &[
                "TERM_PROGRAM=iTerm.app",
                "__CFBundleIdentifier=com.googlecode.iterm2",
            ],
            tty("/dev/ttys007"),
        );

        assert_eq!(
            location,
            Location::ITerm {
                tty: "/dev/ttys007".into()
            }
        );
    }

    const WEZTERM_MARKERS: [&str; 3] = [
        "TERM_PROGRAM=WezTerm",
        "WEZTERM_PANE=3",
        "__CFBundleIdentifier=com.github.wez.wezterm",
    ];

    #[test]
    fn classify_reads_the_wezterm_pane() {
        let location = classify_markers(&WEZTERM_MARKERS, tty("/dev/ttys004"));

        assert!(matches!(
            location,
            Location::WezTerm { pane_id: 3, tty, .. } if tty == "/dev/ttys004"
        ));
    }

    #[test]
    fn classify_does_not_give_wezterm_a_session_without_a_terminal() {
        let location = classify_markers(
            &[
                "TERM_PROGRAM=WezTerm",
                "WEZTERM_PANE=3",
                "__CFBundleIdentifier=com.anthropic.claudefordesktop",
            ],
            no_tty,
        );

        assert!(matches!(location, Location::App { .. }));
    }

    #[test]
    fn classify_ignores_a_wezterm_pane_leaked_into_another_terminal() {
        let location = classify_markers(
            &["TERM_PROGRAM=vscode", "WEZTERM_PANE=3"],
            tty("/dev/ttys004"),
        );

        assert_eq!(location, Location::Unknown);
    }

    #[test]
    fn classify_prefers_the_tmux_pane_over_wezterm() {
        let location = classify_markers(
            &[
                "TMUX=/tmp/tmux-501/default,1,0",
                "TMUX_PANE=%3",
                "TERM_PROGRAM=WezTerm",
                "WEZTERM_PANE=3",
            ],
            tty("/dev/ttys004"),
        );

        assert_eq!(location, Location::Tmux { pane: "%3".into() });
    }

    #[test]
    fn classify_falls_back_to_the_app_when_iterm_has_no_tty() {
        let location = classify_markers(
            &[
                "TERM_PROGRAM=iTerm.app",
                "__CFBundleIdentifier=com.googlecode.iterm2",
            ],
            no_tty,
        );

        assert_eq!(
            location,
            Location::App {
                bundle_id: "com.googlecode.iterm2".into(),
                name: None
            }
        );
    }

    const GHOSTTY_MARKERS: [&str; 2] = [
        "TERM_PROGRAM=ghostty",
        "__CFBundleIdentifier=com.mitchellh.ghostty",
    ];

    #[test]
    fn classify_reads_the_ghostty_tty() {
        let location = classify_markers(&GHOSTTY_MARKERS, tty("/dev/ttys007"));

        assert_eq!(
            location,
            Location::Ghostty {
                tty: "/dev/ttys007".into()
            }
        );
    }

    #[test]
    fn classify_falls_back_to_the_app_when_ghostty_has_no_tty() {
        let location = classify_markers(&GHOSTTY_MARKERS, no_tty);

        assert_eq!(
            location,
            Location::App {
                bundle_id: "com.mitchellh.ghostty".into(),
                name: None
            }
        );
    }

    #[test]
    fn classify_ignores_a_ghostty_marker_leaked_into_another_app() {
        let location = classify_markers(
            &[
                "TERM_PROGRAM=ghostty",
                "__CFBundleIdentifier=com.example.editor",
            ],
            tty("/dev/ttys007"),
        );

        assert_eq!(
            location,
            Location::App {
                bundle_id: "com.example.editor".into(),
                name: None
            }
        );
    }

    #[test]
    fn classify_does_not_treat_a_forwarded_ghostty_marker_as_ghostty() {
        let location = classify_markers(&["TERM_PROGRAM=ghostty"], tty("/dev/ttys007"));

        assert_eq!(location, Location::Unknown);
    }

    #[test]
    fn classify_prefers_tmux_over_the_hosting_ghostty() {
        let location = classify_markers(
            &[
                "TMUX=/tmp/tmux-501/default,1,0",
                "TMUX_PANE=%3",
                "TERM_PROGRAM=ghostty",
                "__CFBundleIdentifier=com.mitchellh.ghostty",
            ],
            tty("/dev/ttys001"),
        );

        assert_eq!(location, Location::Tmux { pane: "%3".into() });
    }

    #[test]
    fn classify_does_not_give_a_multiplexer_a_session_without_a_terminal() {
        let location = classify_markers(
            &[
                "TMUX=/tmp/tmux-501/default,1,0",
                "TMUX_PANE=%3",
                "__CFBundleIdentifier=com.microsoft.VSCode",
            ],
            no_tty,
        );

        assert_eq!(
            location,
            Location::VsCode {
                bundle_id: "com.microsoft.VSCode".into()
            }
        );
    }

    #[test]
    fn classify_reads_kitty_launched_from_an_editor_terminal() {
        let location = classify_markers(
            &[
                "TERM_PROGRAM=vscode",
                "__CFBundleIdentifier=com.microsoft.VSCode",
                "TERM=xterm-kitty",
                "KITTY_WINDOW_ID=2",
            ],
            tty("/dev/ttys003"),
        );

        assert!(matches!(location, Location::Kitty { .. }), "{location:?}");
    }

    #[test]
    fn classify_reads_kitty_launched_from_a_jetbrains_terminal() {
        let location = classify_markers(
            &[
                "TERMINAL_EMULATOR=JetBrains-JediTerm",
                "__CFBundleIdentifier=com.jetbrains.goland",
                "TERM=xterm-kitty",
                "KITTY_WINDOW_ID=2",
            ],
            tty("/dev/ttys003"),
        );

        assert!(matches!(location, Location::Kitty { .. }), "{location:?}");
    }

    #[test]
    fn classify_reads_ghostty_launched_from_a_jetbrains_terminal() {
        let location = classify_markers(
            &[
                "TERMINAL_EMULATOR=JetBrains-JediTerm",
                "TERM_PROGRAM=ghostty",
                "__CFBundleIdentifier=com.mitchellh.ghostty",
            ],
            tty("/dev/ttys003"),
        );

        assert!(matches!(location, Location::Ghostty { .. }), "{location:?}");
    }

    #[test]
    fn classify_reports_a_failed_tty_lookup() {
        let result = classify(&environment(&["TERM_PROGRAM=iTerm.app"]), || {
            Err(anyhow!("ps not found"))
        });

        assert!(result.is_err());
    }

    #[test]
    fn classify_reads_the_kitty_window() {
        let location = classify_markers(
            &["TERM=xterm-kitty", "KITTY_WINDOW_ID=7"],
            tty("/dev/pts/3"),
        );

        assert!(matches!(location, Location::Kitty { .. }));
    }

    #[test]
    fn classify_prefers_kitty_over_the_iterm_that_launched_it() {
        let location = classify_markers(
            &[
                "TERM=xterm-kitty",
                "KITTY_WINDOW_ID=7",
                "TERM_PROGRAM=iTerm.app",
            ],
            tty("/dev/ttys007"),
        );

        assert!(matches!(location, Location::Kitty { .. }));
    }

    #[test]
    fn classify_does_not_give_an_app_launched_from_kitty_to_kitty() {
        let location = classify_markers(
            &[
                "TERM=xterm-kitty",
                "KITTY_WINDOW_ID=7",
                "__CFBundleIdentifier=com.anthropic.claudefordesktop",
            ],
            no_tty,
        );

        assert!(matches!(location, Location::App { .. }));
    }

    #[test]
    fn classify_reads_the_desktop_app() {
        let location = classify_markers(
            &["__CFBundleIdentifier=com.anthropic.claudefordesktop"],
            no_tty,
        );

        assert_eq!(
            location,
            Location::App {
                bundle_id: "com.anthropic.claudefordesktop".into(),
                name: None
            }
        );
    }

    #[test]
    fn classify_without_markers_is_unknown() {
        assert_eq!(
            classify_markers(&["HOME=/Users/me"], no_tty),
            Location::Unknown
        );
    }

    #[test]
    fn parse_tty_prefixes_the_device_directory() {
        assert_eq!(parse_tty("ttys009\n").as_deref(), Some("/dev/ttys009"));
    }

    #[test]
    fn parse_tty_without_a_controlling_terminal_is_none() {
        assert_eq!(parse_tty("??\n"), None);
        assert_eq!(parse_tty("?\n"), None);
        assert_eq!(parse_tty(""), None);
    }

    #[test]
    fn parse_tty_treats_the_linux_placeholder_as_no_terminal() {
        assert_eq!(parse_tty("?\n"), None);
    }

    #[derive(Default)]
    struct FakeProcessTable {
        environments: HashMap<u32, Environment>,
        parents: HashMap<u32, u32>,
        application_names: HashMap<String, String>,
    }

    impl FakeProcessTable {
        fn with_process(mut self, pid: u32, parent: u32, entries: &[&str]) -> Self {
            self.environments.insert(pid, environment(entries));
            self.parents.insert(pid, parent);
            self
        }

        fn with_application_name(mut self, bundle_id: &str, name: &str) -> Self {
            self.application_names.insert(bundle_id.into(), name.into());
            self
        }
    }

    impl ProcessTable for FakeProcessTable {
        fn environment(&mut self, pid: u32) -> Option<Environment> {
            self.environments.get(&pid).cloned()
        }

        fn parent(&mut self, pid: u32) -> Option<u32> {
            self.parents.get(&pid).copied()
        }

        fn controlling_tty(&mut self, _pid: u32) -> anyhow::Result<Option<String>> {
            Ok(Some("/dev/ttys001".into()))
        }

        fn application_name(&mut self, bundle_id: &str) -> Option<String> {
            self.application_names.get(bundle_id).cloned()
        }
    }

    fn locate_pid_100(processes: &mut FakeProcessTable) -> Location {
        locate_in(processes, 100).expect("locate succeeds")
    }

    #[test]
    fn locate_uses_the_agents_own_markers_first() {
        let mut processes = FakeProcessTable::default()
            .with_process(100, 50, &["REX_BLOCK=block:own"])
            .with_process(50, 1, &["REX_BLOCK=block:parent"]);

        assert_eq!(
            locate_pid_100(&mut processes),
            Location::Rex {
                block_id: "block:own".into()
            }
        );
    }

    #[test]
    fn locate_walks_up_to_the_nearest_ancestor_with_markers() {
        let mut processes = FakeProcessTable::default()
            .with_process(100, 50, &["HOME=/Users/me"])
            .with_process(50, 40, &[])
            .with_process(
                40,
                1,
                &["__CFBundleIdentifier=com.anthropic.claudefordesktop"],
            );

        assert_eq!(
            locate_pid_100(&mut processes),
            Location::App {
                bundle_id: "com.anthropic.claudefordesktop".into(),
                name: None
            }
        );
    }

    #[test]
    fn locate_names_the_hosting_app() {
        let mut processes = FakeProcessTable::default()
            .with_process(100, 1, &["__CFBundleIdentifier=com.example.ocra"])
            .with_application_name("com.example.ocra", "Ocra");

        assert_eq!(
            locate_pid_100(&mut processes),
            Location::App {
                bundle_id: "com.example.ocra".into(),
                name: Some("Ocra".into())
            }
        );
    }

    #[test]
    fn locate_keeps_the_app_when_its_name_cannot_be_resolved() {
        let mut processes = FakeProcessTable::default().with_process(
            100,
            1,
            &["__CFBundleIdentifier=com.example.ocra"],
        );

        assert_eq!(
            locate_pid_100(&mut processes),
            Location::App {
                bundle_id: "com.example.ocra".into(),
                name: None
            }
        );
    }

    #[test]
    fn bundle_ids_with_query_syntax_are_rejected() {
        assert!(is_plain_bundle_id("com.example.my-app2"));
        assert!(!is_plain_bundle_id("x' || 'a' == 'a"));
        assert!(!is_plain_bundle_id(""));
    }

    #[test]
    fn first_app_bundle_skips_paths_that_are_not_apps() {
        let output = "/Users/me/src/ocra\n/Applications/Ocra.app\n/Applications/Other.app\n";

        assert_eq!(
            first_app_bundle(output),
            Some(Path::new("/Applications/Ocra.app"))
        );
        assert_eq!(first_app_bundle(""), None);
    }

    #[test]
    fn locate_stops_before_launchd() {
        let mut processes = FakeProcessTable::default()
            .with_process(100, 1, &[])
            .with_process(1, 0, &["__CFBundleIdentifier=com.apple.launchd"]);

        assert_eq!(locate_pid_100(&mut processes), Location::Unknown);
    }

    #[test]
    fn locate_survives_a_parent_cycle() {
        let mut processes = FakeProcessTable::default()
            .with_process(100, 50, &[])
            .with_process(50, 100, &[]);

        assert_eq!(locate_pid_100(&mut processes), Location::Unknown);
    }

    #[test]
    fn locate_of_a_vanished_process_is_unknown() {
        assert_eq!(
            locate_pid_100(&mut FakeProcessTable::default()),
            Location::Unknown
        );
    }
}
