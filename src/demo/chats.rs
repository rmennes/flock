//! Fictional chat logs of the demo sessions and their subagents.

use super::chat;
use crate::model::{ChatEntry, ChatRole};

pub(super) fn webapp_chat() -> Vec<ChatEntry> {
    chat(&[
        (ChatRole::User, "The login form accepts empty passwords"),
        (
            ChatRole::Assistant,
            "I'll look at the form validation first.",
        ),
        (ChatRole::Tool, "Read src/components/LoginForm.tsx"),
        (ChatRole::Tool, "Grep validatePassword"),
        (
            ChatRole::Assistant,
            "The password check only runs on blur, so submitting skips it. I'll move \
             it into the submit handler and keep the blur check for early feedback.",
        ),
        (ChatRole::Tool, "Edit src/components/LoginForm.tsx"),
        (
            ChatRole::User,
            "Also validate the email field and show the error inline",
        ),
        (
            ChatRole::Assistant,
            "I added an email validator next to the password check.\n\n\
             The error now renders under the field instead of in a toast.",
        ),
        (ChatRole::Tool, "Bash npm test"),
    ])
}

pub(super) fn credential_forms_explorer_chat() -> Vec<ChatEntry> {
    chat(&[
        (
            ChatRole::User,
            "Find every form that posts credentials. List the file, the endpoint it posts to \
             and whether it validates the password client-side.",
        ),
        (ChatRole::Tool, "Grep type=\"password\""),
        (ChatRole::Tool, "Read src/components/LoginForm.tsx"),
        (ChatRole::Tool, "Read src/components/SignupForm.tsx"),
        (
            ChatRole::Assistant,
            "Two forms post credentials so far: LoginForm posts to /api/session and \
             SignupForm to /api/users. Checking the password reset flow next.",
        ),
        (ChatRole::Tool, "Grep resetPassword"),
    ])
}
