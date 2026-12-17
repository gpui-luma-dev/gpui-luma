//! Choice and composition presets.

pub mod checkbox;
pub mod control_group;
pub mod icon_group;
pub mod radio_button;
pub mod radio_group;
pub mod styled;
pub mod switch;
pub mod toggle;
pub mod toolbar;

use gpui::{Context, Entity, Role, div};
use crate::controls::button::{Button, ButtonBuilder, ButtonContentContext};
use crate::controls::button_family::ButtonFamilyRole;
use crate::infra::attachments::AttachmentTarget;
use crate::infra::label::Label;
use crate::infra::presenter::{ControlPresenter, HasPresenter};

/// A choice has a single content slot. A button's default id presenter must never fill it.
enum ChoiceContent<D> {
    Empty,
    Label(Box<Label>),
    Custom(ControlPresenter<ButtonContentContext<D>>),
}

impl<D: Clone + 'static> ChoiceContent<D> {
    fn spawn<M: 'static>(
        self,
        mut builder: ButtonBuilder<D>,
        role: Role,
        checked: bool,
        cx: &mut Context<M>,
    ) -> Entity<Button<D>> {
        let label = match self {
            Self::Empty => {
                builder = builder.role(ButtonFamilyRole::Icon).content(|_, _| div());
                None
            }
            Self::Label(label) => {
                builder = builder.content(|_, _| div());
                Some(label)
            }
            Self::Custom(presenter) => {
                builder.set_presenter(presenter);
                None
            }
        };
        let button = builder.spawn(cx);
        button.update(cx, |button, _| {
            button.label = label;
            let host = button.attachments_mut();
            host.set_accessible_role(role);
            host.set_checked(checked);
        });
        button
    }
}
