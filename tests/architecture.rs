//! Source-text rules that clippy cannot express. They only read the production part of each
//! file under `src/`: everything before its first `#[cfg(test)]`, and never a `tests.rs`.

use std::fs;
use std::path::{Path, PathBuf};

const MAX_PRODUCTION_LINES: usize = 400;

/// Files that are over the limit today, with the most lines each may have. A cap may only be
/// lowered, and an entry goes once its file fits the limit.
const OVERSIZED_FILES: &[(&str, usize)] = &[
    ("src/app.rs", 1437),
    ("src/demo.rs", 518),
    ("src/provider/claude/mod.rs", 440),
    ("src/provider/claude/transcript.rs", 533),
    ("src/search/matching.rs", 422),
    ("src/ui/session_table.rs", 864),
];

/// `(module, modules it must not import)`, naming top-level modules of the crate.
const FORBIDDEN_IMPORTS: &[(&str, &[&str])] = &[
    ("cost_ledger", &["app", "ui", "tui"]),
    ("notify", &["app", "ui", "tui"]),
    ("provider", &["app", "ui", "tui"]),
    ("model", &["app", "ui", "provider"]),
    ("search", &["app", "ui", "provider"]),
    ("jump", &["app", "ui", "provider"]),
    ("seen", &["app", "ui", "provider"]),
];

struct SourceFile {
    path: String,
    production_lines: Vec<String>,
}

impl SourceFile {
    fn top_level_module(&self) -> &str {
        let relative = self.path.strip_prefix("src/").unwrap_or(&self.path);
        let first_component = relative.split('/').next().unwrap_or(relative);
        first_component.trim_end_matches(".rs")
    }
}

fn production_sources() -> Vec<SourceFile> {
    let mut paths = Vec::new();
    collect_rust_files(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut paths,
    );
    paths.sort();
    paths
        .into_iter()
        .filter(|path| path.file_name().is_some_and(|name| name != "tests.rs"))
        .map(|path| read_production_part(&path))
        .collect()
}

fn collect_rust_files(directory: &Path, found: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("reading {}: {error}", directory.display()));
    for entry in entries {
        let path = entry
            .unwrap_or_else(|error| panic!("listing {}: {error}", directory.display()))
            .path();
        if path.is_dir() {
            collect_rust_files(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

fn read_production_part(path: &Path) -> SourceFile {
    let text = fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()));
    let production_lines = text
        .lines()
        .take_while(|line| line.trim() != "#[cfg(test)]")
        .map(str::to_owned)
        .collect();
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let relative = path.strip_prefix(manifest_dir).unwrap_or(path);
    SourceFile {
        path: relative.to_string_lossy().replace('\\', "/"),
        production_lines,
    }
}

fn violations_in_lines(check: impl Fn(&str) -> bool) -> Vec<String> {
    let mut violations = Vec::new();
    for file in production_sources() {
        for (index, line) in file.production_lines.iter().enumerate() {
            if check(line) {
                violations.push(format!("{}:{}: {}", file.path, index + 1, line.trim()));
            }
        }
    }
    violations
}

fn assert_no_violations(rule: &str, violations: &[String]) {
    assert!(violations.is_empty(), "{rule}:\n{}", violations.join("\n"));
}

fn is_line_comment(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("//") && !trimmed.starts_with("///") && !trimmed.starts_with("//!")
}

fn is_section_banner(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("// ===") || trimmed.starts_with("// ---")
}

fn is_closing_brace_comment(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with('}') && trimmed.contains("// ")
}

const CODE_LINE_STARTS: &[&str] = &[
    "let ", "fn ", "pub fn ", "use ", "impl ", "match ", "for ", "while ", "if ", "return ",
    "self.", "assert", "println!",
];

fn is_commented_out_code(line: &str) -> bool {
    if !is_line_comment(line) {
        return false;
    }
    let content = line.trim_start().trim_start_matches('/').trim();
    let ends_like_code = content.ends_with([';', '{', '}']);
    let starts_like_code = CODE_LINE_STARTS
        .iter()
        .any(|start| content.starts_with(start));
    ends_like_code || (starts_like_code && content.ends_with(['(', ')', ',']))
}

fn has_unreferenced_todo(line: &str) -> bool {
    if !line.contains("//") {
        return false;
    }
    ["TODO", "FIXME"].iter().any(|marker| {
        line.match_indices(marker)
            .any(|(start, _)| !has_issue_reference(&line[start + marker.len()..]))
    })
}

fn has_issue_reference(text_after_marker: &str) -> bool {
    let Some(rest) = text_after_marker.strip_prefix("(#") else {
        return false;
    };
    let digit_count = rest.chars().take_while(char::is_ascii_digit).count();
    digit_count > 0 && rest[digit_count..].starts_with(')')
}

fn suppresses_dead_code_warnings(line: &str) -> bool {
    let attribute = line
        .trim_start()
        .trim_start_matches("#!")
        .trim_start_matches('#');
    attribute.starts_with("[allow(")
        || (attribute.starts_with("[expect(") && attribute.contains("dead_code"))
}

#[test]
fn production_code_does_not_silence_dead_code() {
    assert_no_violations(
        "delete unused code instead of silencing the warning",
        &violations_in_lines(suppresses_dead_code_warnings),
    );
}

#[test]
fn production_code_has_no_section_banners() {
    assert_no_violations(
        "section banners say what file structure already says",
        &violations_in_lines(is_section_banner),
    );
}

#[test]
fn production_code_has_no_closing_brace_comments() {
    assert_no_violations(
        "closing-brace comments mean the block is too long to read",
        &violations_in_lines(is_closing_brace_comment),
    );
}

#[test]
fn production_code_has_no_commented_out_code() {
    assert_no_violations(
        "delete commented-out code, version control remembers it",
        &violations_in_lines(is_commented_out_code),
    );
}

#[test]
fn production_code_todos_reference_an_issue() {
    assert_no_violations(
        "write TODO(#123) or FIXME(#123), or do the work",
        &violations_in_lines(has_unreferenced_todo),
    );
}

#[test]
fn production_files_stay_within_the_size_limit() {
    let mut problems = Vec::new();
    for file in production_sources() {
        let line_count = file.production_lines.len();
        let recorded_cap = OVERSIZED_FILES
            .iter()
            .find(|(path, _)| *path == file.path)
            .map(|&(_, cap)| cap);
        match recorded_cap {
            None if line_count > MAX_PRODUCTION_LINES => problems.push(format!(
                "{} has {line_count} production lines, over the limit of {MAX_PRODUCTION_LINES}; \
                 split it",
                file.path
            )),
            Some(cap) if line_count > cap => problems.push(format!(
                "{} grew to {line_count} production lines, over its recorded cap of {cap}",
                file.path
            )),
            Some(_) if line_count <= MAX_PRODUCTION_LINES => problems.push(format!(
                "{} is down to {line_count} production lines; remove it from OVERSIZED_FILES",
                file.path
            )),
            _ => {}
        }
    }
    for (path, _) in OVERSIZED_FILES {
        let still_exists = production_sources().iter().any(|file| file.path == *path);
        if !still_exists {
            problems.push(format!(
                "{path} no longer exists; remove it from OVERSIZED_FILES"
            ));
        }
    }
    assert_no_violations("production file sizes", &problems);
}

/// Every `crate::` path in `text`, as the top-level module it starts in and its byte offset.
fn imported_modules(text: &str) -> Vec<(String, usize)> {
    let mut modules = Vec::new();
    for (position, _) in text.match_indices("crate::") {
        let path_start = position + "crate::".len();
        let path = &text[path_start..];
        match path.strip_prefix('{') {
            Some(group) => modules.extend(
                top_level_segments(group)
                    .into_iter()
                    .map(|segment| (leading_identifier(segment), position)),
            ),
            None => modules.push((leading_identifier(path), position)),
        }
    }
    modules
}

/// The comma-separated entries of a brace group, up to its closing brace.
fn top_level_segments(group: &str) -> Vec<&str> {
    let mut segments = Vec::new();
    let mut depth = 0;
    let mut segment_start = 0;
    for (offset, character) in group.char_indices() {
        match character {
            '{' => depth += 1,
            '}' if depth == 0 => {
                segments.push(&group[segment_start..offset]);
                return segments;
            }
            '}' => depth -= 1,
            ',' if depth == 0 => {
                segments.push(&group[segment_start..offset]);
                segment_start = offset + 1;
            }
            _ => {}
        }
    }
    segments.push(&group[segment_start..]);
    segments
}

fn leading_identifier(text: &str) -> String {
    text.trim_start()
        .chars()
        .take_while(|character| character.is_alphanumeric() || *character == '_')
        .collect()
}

#[test]
fn modules_only_import_from_the_layers_below_them() {
    let mut violations = Vec::new();
    for file in production_sources() {
        let Some((_, forbidden)) = FORBIDDEN_IMPORTS
            .iter()
            .find(|(module, _)| *module == file.top_level_module())
        else {
            continue;
        };
        let code: String = file
            .production_lines
            .iter()
            .map(|line| {
                if is_line_comment(line) {
                    ""
                } else {
                    line.as_str()
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        for (module, position) in imported_modules(&code) {
            if forbidden.contains(&module.as_str()) {
                let line_number = code[..position].matches('\n').count() + 1;
                violations.push(format!(
                    "{}:{line_number}: {} must not import crate::{module}",
                    file.path,
                    file.top_level_module()
                ));
            }
        }
    }
    assert_no_violations("forbidden imports", &violations);
}
