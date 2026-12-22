//! What a sample hands the gallery.
use gpui::{AnyElement, App};
use crate::theme::Look;

use super::CardSize;
use crate::language::messages::*;
use xgpui_luma_l10n::Message;

/// How far a sample goes beyond the SDK's default control. The lowest rung that works.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Rung {
    Builder,
    Modifier,
    DomainTrack,
    Template,
    /// A look the app specializes, drawn by its `Look` helpers.
    Look,
}

impl Rung {
    pub(crate) fn label(self) -> fn() -> Message<'static> {
        match self {
            Self::Builder => msg_cc_rung_builder,
            Self::Modifier => msg_cc_rung_modifier,
            Self::DomainTrack => msg_cc_rung_domain_track,
            Self::Template => msg_cc_rung_template,
            Self::Look => msg_cc_rung_look,
        }
    }
}

/// What a card shows: built from the look on every render, so it follows the theme.
pub(crate) type Body = Box<dyn Fn(&Look, &App) -> AnyElement>;

/// One sample: its name, the rung it needed, the room it wants, and what it shows.
pub(crate) struct Sample {
    pub name: fn() -> Message<'static>,
    pub rung: Rung,
    pub size: CardSize,
    pub body: Body,
}
