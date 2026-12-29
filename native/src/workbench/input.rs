use nsh_core::{
    element::{after_render, on_key_with},
    prelude::*,
};
use prompthub_native::routes::{Location, modal_keys};

use super::{Navigation, Surface, commands, preferences};
use crate::return_point::Invoker;

// The editor installs this only when its own layer, IME and write guards permit it.
pub(crate) fn bind_editor_commands() {
    if let Some(nav) = use_context::<Navigation>() {
        on_key_with("mod+k", modal_keys(), move |_| {
            let Some(live) = nav.session.get_untracked() else {
                return;
            };
            if live.panel.host.active() && live.editor.active() {
                batch(|| {
                    nav.commands.pending.set(true);
                    live.editor.request_close();
                });
            }
        });
    }
}

impl Navigation {
    pub(super) fn busy_input(self) -> bool {
        self.divider.dragging.get()
            || self.password_composing.get()
            || self.finder.composing.get()
            || self.finder.data_composing.get().is_some()
            || self.commands.composing.get()
            || self.commands.binding_composing.get()
            || self.commands.binding.get()
    }

    pub(super) fn accepts_commands(self) -> bool {
        self.session.get_untracked().is_some_and(|live| {
            live.panel.host.active()
                && !live.composing()
                && !live.modal_active()
                && !self.divider.dragging.get_untracked()
                && !self.password_composing.get_untracked()
                && !self.finder.composing.get_untracked()
                && self.finder.data_composing.get_untracked().is_none()
                && !self.commands.composing.get_untracked()
                && !self.commands.binding_composing.get_untracked()
        })
    }

    pub(super) fn bind_inputs(self, surface: Surface) {
        effect(move || {
            if !surface.host.active() {
                return;
            }
            let Some(live) = self.session.get() else {
                return;
            };
            if live.modal_active() {
                return;
            }
            if self.divider.dragging.get() {
                on_key_with("escape", modal_keys(), move |_| self.divider.cancel());
                return;
            }
            if self.password_composing.get()
                || self.finder.composing.get()
                || self.finder.data_composing.get().is_some()
                || self.commands.composing.get()
                || self.commands.binding_composing.get()
                || live.composing()
            {
                return;
            }
            let route = self.current.get();
            let library = route.location == Location::Library;
            if library {
                let search = live.search_field;
                on_key_with("mod+f", modal_keys(), move |_| search.focus());
            } else if route.settings_section.is_some() {
                self.finder.bind(self);
            } else {
                on_key_with("escape", modal_keys(), move |_| self.return_to_library());
            }
            on_key_with("mod+k", modal_keys(), move |_| {
                self.open(commands::destination())
            });
            if self.commands.binding.get() {
                return;
            }
            let session = live.clone();
            on_key_with("mod+n", modal_keys(), move |_| {
                if library {
                    let target = self
                        .focus
                        .0
                        .get()
                        .map_or(Invoker::Control(session.new_button), Invoker::Mounted);
                    session.create_from(target);
                } else {
                    self.new_prompt();
                }
            });
            on_key_with("mod+shift+l", modal_keys(), move |_| {
                preferences::toggle_mode(&live.panel, self.commands.theme_error)
            });
        });
        effect(move || {
            if !self.commands.pending.get() {
                return;
            }
            let Some(live) = self.session.get() else {
                return;
            };
            if live.editor.deciding_close() {
                return;
            }
            // Consume the request even on Keep, validation failure, a failed
            // write or newer edits. A subsequent ordinary close must not replay it.
            self.commands.pending.set(false);
            if !live.editor.active() && surface.host.active() {
                live.panel.owner.run(|| {
                    after_render(move || self.open(commands::destination()));
                });
            }
        });
    }

    pub(super) fn new_prompt(self) {
        if let Some(live) = self.session.get_untracked() {
            self.return_to_library();
            after_render(move || live.create());
        }
    }
}
