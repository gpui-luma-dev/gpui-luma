//! Owner-bound callbacks on the control entity, as the SDK text field's `TextFieldEventExt`.
use gpui::{Context, Entity};

use super::{ParleyTextField, ParleyTextFieldEvent};
use crate::infra::callbacks::EventCallbacks;

/// Semantic event callbacks for a spawned control. Subscriptions live until the control is released; owners are held
/// weakly. The builder has the same methods for registering them before `spawn`.
pub trait ParleyTextFieldEventExt: Sized {
    /// Append an owner-bound handler for every semantic event.
    /// Registrations append in order; released owners are skipped.
    fn on_event<M: 'static>(
        self,
        cx: &mut Context<M>,
        callback: impl Fn(&mut M, &ParleyTextFieldEvent, &mut Context<M>) + 'static,
    ) -> Self;

    /// Handle `ParleyTextFieldEvent::ValueChanged`.
    fn on_value_changed<M: 'static>(
        self,
        cx: &mut Context<M>,
        callback: impl Fn(&mut M, &String, &mut Context<M>) + 'static,
    ) -> Self {
        self.on_event(cx, move |owner, event, cx| {
            if let ParleyTextFieldEvent::ValueChanged { value } = event {
                callback(owner, value, cx);
            }
        })
    }

    /// Handle `ParleyTextFieldEvent::Submit`.
    fn on_submit<M: 'static>(
        self,
        cx: &mut Context<M>,
        callback: impl Fn(&mut M, &String, &mut Context<M>) + 'static,
    ) -> Self {
        self.on_event(cx, move |owner, event, cx| {
            if let ParleyTextFieldEvent::Submit { value } = event {
                callback(owner, value, cx);
            }
        })
    }

    /// Handle focus leaving after the user changed the value.
    fn on_commit<M: 'static>(
        self,
        cx: &mut Context<M>,
        callback: impl Fn(&mut M, &String, &mut Context<M>) + 'static,
    ) -> Self {
        self.on_event(cx, move |owner, event, cx| {
            if let ParleyTextFieldEvent::Commit { value } = event {
                callback(owner, value, cx);
            }
        })
    }

    /// Handle the pointer moving onto or off the control.
    fn on_hover_changed<M: 'static>(
        self,
        cx: &mut Context<M>,
        callback: impl Fn(&mut M, bool, &mut Context<M>) + 'static,
    ) -> Self {
        self.on_event(cx, move |owner, event, cx| {
            if let ParleyTextFieldEvent::HoverChanged { hovered } = event {
                callback(owner, *hovered, cx);
            }
        })
    }

    /// Handle `ParleyTextFieldEvent::FocusChanged`.
    fn on_focus_changed<M: 'static>(
        self,
        cx: &mut Context<M>,
        callback: impl Fn(&mut M, bool, &mut Context<M>) + 'static,
    ) -> Self {
        self.on_event(cx, move |owner, event, cx| {
            if let ParleyTextFieldEvent::FocusChanged { focused } = event {
                callback(owner, *focused, cx);
            }
        })
    }
}

impl ParleyTextFieldEventExt for Entity<ParleyTextField> {
    fn on_event<M: 'static>(
        self,
        cx: &mut Context<M>,
        callback: impl Fn(&mut M, &ParleyTextFieldEvent, &mut Context<M>) + 'static,
    ) -> Self {
        EventCallbacks::default().on_event(cx, callback).bind(&self, cx);
        self
    }
}
