//! The terms of `docs/glossary.md`, compiled in so the help popup and the docs cannot drift.

const GLOSSARY: &str = include_str!("../../docs/glossary.md");

pub(super) struct Term {
    pub(super) name: &'static str,
    pub(super) definition: &'static str,
}

/// Each `##` heading of the glossary with the plain-text paragraph under it.
pub(super) fn terms() -> impl Iterator<Item = Term> {
    GLOSSARY.split("\n## ").skip(1).filter_map(|section| {
        let (name, definition) = section.split_once('\n')?;
        Some(Term {
            name: name.trim(),
            definition: definition.trim(),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_token_and_context_figure_lek_labels_is_defined() {
        let names: Vec<&str> = terms().map(|term| term.name).collect();

        for label in [
            "input", "output", "cache rd", "cache wr", "cache%", "ctx", "cmp", "cost",
        ] {
            assert!(names.contains(&label), "{label} is missing from {names:?}");
        }
    }

    #[test]
    fn definitions_are_single_plain_text_paragraphs() {
        for term in terms() {
            assert!(!term.definition.is_empty(), "{}", term.name);
            assert!(
                !term.definition.contains(['\n', '`', '*', '[', '|']),
                "{} has Markdown the help popup would show literally",
                term.name
            );
        }
    }
}
