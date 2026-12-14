//! Reading Claude Code's plan dialog off a captured terminal screen. The number of an option
//! varies with the host, the version and the mode, so the digit to press is always found by
//! the option's wording and never assumed.

use std::fmt;

/// The ways a plan can be approved from the dashboard. Options that widen what the agent may
/// do, such as bypassing permissions or clearing context, are deliberately not here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanChoice {
    ManuallyApproveEdits,
    UseAutoMode,
}

impl PlanChoice {
    pub fn label(self) -> &'static str {
        match self {
            Self::ManuallyApproveEdits => "manually approve edits",
            Self::UseAutoMode => "use auto mode",
        }
    }

    fn option_prefix(self) -> &'static str {
        match self {
            Self::ManuallyApproveEdits => "yes, manually approve edits",
            Self::UseAutoMode => "yes, and use auto mode",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PlanDialogError {
    NotShowing,
    OptionMissing(PlanChoice),
    OptionAmbiguous(PlanChoice),
}

impl fmt::Display for PlanDialogError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotShowing => formatter.write_str("the plan dialog is not on screen"),
            Self::OptionMissing(choice) => {
                write!(formatter, "the dialog has no \"{}\" option", choice.label())
            }
            Self::OptionAmbiguous(choice) => write!(
                formatter,
                "more than one dialog option reads \"{}\"",
                choice.label()
            ),
        }
    }
}

impl std::error::Error for PlanDialogError {}

/// A dialog is the last numbered list near the bottom of the screen; older ones can still
/// sit in the scrollback.
const SCREEN_TAIL_LINES: usize = 40;

const PLAN_OPTION_PREFIXES: [&str; 4] = [
    "yes, manually approve edits",
    "yes, and use auto mode",
    "tell claude what to change",
    "no, keep planning",
];

/// The option labels that must never be picked, even when they also contain a wanted phrase.
const WIDENING_PHRASES: [&str; 2] = ["bypass", "clear context"];

#[derive(Debug, Clone, PartialEq, Eq)]
struct DialogOption {
    number: u8,
    label: String,
}

pub(crate) fn is_plan_dialog(screen: &str) -> bool {
    last_option_group(screen).iter().any(|option| {
        PLAN_OPTION_PREFIXES
            .iter()
            .any(|prefix| option.label.starts_with(prefix))
    })
}

/// The digit that selects `choice`, from the dialog on `screen`.
pub(crate) fn option_number(screen: &str, choice: PlanChoice) -> Result<u8, PlanDialogError> {
    if !is_plan_dialog(screen) {
        return Err(PlanDialogError::NotShowing);
    }
    let mut matching = last_option_group(screen).into_iter().filter(|option| {
        option.label.starts_with(choice.option_prefix())
            && !WIDENING_PHRASES
                .iter()
                .any(|phrase| option.label.contains(phrase))
    });
    match (matching.next(), matching.next()) {
        (Some(option), None) => Ok(option.number),
        (None, _) => Err(PlanDialogError::OptionMissing(choice)),
        (Some(_), Some(_)) => Err(PlanDialogError::OptionAmbiguous(choice)),
    }
}

fn last_option_group(screen: &str) -> Vec<DialogOption> {
    let lines: Vec<&str> = screen.lines().collect();
    let tail_start = lines.len().saturating_sub(SCREEN_TAIL_LINES);
    let mut group: Vec<DialogOption> = Vec::new();
    for option in lines[tail_start..]
        .iter()
        .filter_map(|line| parse_option(line))
    {
        if option.number == 1 {
            group.clear();
        }
        group.push(option);
    }
    group
}

/// Reads a line such as `❯ 1. Yes, and use auto mode`, with whatever selection marker or
/// border the host draws around it. The label comes back lowercased.
fn parse_option(line: &str) -> Option<DialogOption> {
    let content = line.trim_start_matches(|character: char| !character.is_ascii_alphanumeric());
    let (number, label) = content.split_once(". ")?;
    let number: u8 = number
        .parse()
        .ok()
        .filter(|number| (1..=9).contains(number))?;
    let label = label
        .trim_end_matches(|character: char| !character.is_ascii_alphanumeric() && character != ')')
        .to_lowercase();
    Some(DialogOption { number, label })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TERMINAL_DIALOG: &str = "\
 Ready to code?

 Here is Claude's plan:
╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌
 1. Add the limiter
╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌

 Would you like to proceed?

 ❯ 1. Yes, and use auto mode
   2. Yes, manually approve edits
   3. Tell Claude what to change
      shift+tab to approve with this feedback

 ctrl-g to edit in Vim · ~/.claude/plans/plan.md
";

    const AIR_DIALOG: &str = "\
Would you like to proceed?

  1. Yes, manually approve edits
  2. Yes, and use auto mode
  3. Yes, and bypass permissions
  4. No, keep planning
";

    #[test]
    fn the_terminal_layout_puts_manual_approval_second() {
        assert_eq!(
            option_number(TERMINAL_DIALOG, PlanChoice::ManuallyApproveEdits),
            Ok(2)
        );
        assert_eq!(
            option_number(TERMINAL_DIALOG, PlanChoice::UseAutoMode),
            Ok(1)
        );
    }

    #[test]
    fn the_air_layout_puts_manual_approval_first() {
        assert_eq!(
            option_number(AIR_DIALOG, PlanChoice::ManuallyApproveEdits),
            Ok(1)
        );
        assert_eq!(option_number(AIR_DIALOG, PlanChoice::UseAutoMode), Ok(2));
    }

    #[test]
    fn bypassing_permissions_is_never_picked() {
        let only_bypass = "1. Yes, and bypass permissions\n2. No, keep planning\n";

        assert_eq!(
            option_number(only_bypass, PlanChoice::UseAutoMode),
            Err(PlanDialogError::OptionMissing(PlanChoice::UseAutoMode))
        );
    }

    #[test]
    fn an_option_that_clears_context_is_never_picked() {
        let screen = "1. Yes, clear context and use auto mode\n2. Yes, manually approve edits\n";

        assert_eq!(
            option_number(screen, PlanChoice::UseAutoMode),
            Err(PlanDialogError::OptionMissing(PlanChoice::UseAutoMode))
        );
    }

    #[test]
    fn a_choice_the_dialog_does_not_offer_is_refused() {
        let without_auto_mode = "1. Yes, manually approve edits\n2. No, keep planning\n";

        assert_eq!(
            option_number(without_auto_mode, PlanChoice::UseAutoMode),
            Err(PlanDialogError::OptionMissing(PlanChoice::UseAutoMode))
        );
    }

    #[test]
    fn two_options_with_the_same_wording_are_refused() {
        let screen = "1. Yes, and use auto mode\n2. Yes, and use auto mode\n3. No, keep planning\n";

        assert_eq!(
            option_number(screen, PlanChoice::UseAutoMode),
            Err(PlanDialogError::OptionAmbiguous(PlanChoice::UseAutoMode))
        );
    }

    #[test]
    fn a_screen_without_a_plan_dialog_is_refused() {
        let tool_prompt = "Do you want to proceed?\n❯ 1. Yes\n  2. No\n";

        assert_eq!(
            option_number(tool_prompt, PlanChoice::UseAutoMode),
            Err(PlanDialogError::NotShowing)
        );
        assert!(!is_plan_dialog(tool_prompt));
    }

    #[test]
    fn an_older_dialog_in_the_scrollback_is_ignored() {
        let screen = format!(
            "{AIR_DIALOG}{}Do you want to proceed?\n❯ 1. Yes\n  2. No\n",
            "output\n".repeat(SCREEN_TAIL_LINES)
        );

        assert!(!is_plan_dialog(&screen));
    }

    #[test]
    fn only_the_last_dialog_on_screen_counts() {
        let screen = format!("{AIR_DIALOG}\n{TERMINAL_DIALOG}");

        assert_eq!(option_number(&screen, PlanChoice::UseAutoMode), Ok(1));
    }

    #[test]
    fn a_boxed_dialog_is_read_through_its_border() {
        let screen = "│ ❯ 1. Yes, and use auto mode │\n│   2. Yes, manually approve edits │\n";

        assert_eq!(
            option_number(screen, PlanChoice::ManuallyApproveEdits),
            Ok(2)
        );
    }

    #[test]
    fn a_hint_after_the_label_does_not_hide_the_option() {
        let screen = "1. Yes, manually approve edits (shift+tab)\n2. No, keep planning\n";

        assert_eq!(
            option_number(screen, PlanChoice::ManuallyApproveEdits),
            Ok(1)
        );
    }
}
