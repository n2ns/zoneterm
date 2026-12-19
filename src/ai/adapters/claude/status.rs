use crate::ai::status::{Clear, StatusSpec, Turn};
pub(crate) use crate::ai::status::{
    NoOwner as Owner, common_footer as footer, default_display_title as display_title,
    no_native_status as native_status,
};

pub(crate) const STATUS: StatusSpec = StatusSpec {
    source: crate::ai::status::Source::Extension,
    title_events: false,
    turn: Turn::IdleCompletes,
    clear: Clear::Reset,
    ids: crate::ai::status::Ids::Turn,
    submit: crate::ai::status::Submit::Event,
};
