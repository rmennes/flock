use ratatui::style::Color;

use crate::model::{Attention, AttentionSource, Session};

pub(super) fn state_label(session: &Session) -> String {
    let mut label = attention_label(session.attention).to_owned();
    if session.attention_source == AttentionSource::Inferred
        && !matches!(
            session.attention,
            Attention::Background | Attention::Errored
        )
    {
        label.push('?');
    }
    if session.attention == Attention::Unread && session.ends_with_question() {
        label.push_str(" ?");
    }
    label
}

fn attention_label(attention: Attention) -> &'static str {
    match attention {
        Attention::Working => "working",
        Attention::NeedsPermission => "permission",
        Attention::NeedsPlan => "plan",
        Attention::NeedsAnswer => "question",
        Attention::Unread => "unread",
        Attention::Background => "background",
        Attention::Idle => "idle",
        Attention::Errored => "error",
    }
}

pub(super) fn attention_colour(attention: Attention) -> Color {
    match attention {
        Attention::NeedsPermission => Color::Red,
        Attention::NeedsPlan => Color::Indexed(208),
        Attention::NeedsAnswer => Color::Yellow,
        Attention::Unread => Color::Cyan,
        Attention::Background => Color::Magenta,
        Attention::Idle => Color::Blue,
        Attention::Working => Color::Green,
        Attention::Errored => Color::LightRed,
    }
}
