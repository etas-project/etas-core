//! Publish a checked, immutable tree and route requests back as events.
//! Native menus use title-bar navigation without intercepting application
//! shortcuts until the user invokes the menu key or F10.
use super::*;
use winit::keyboard::{Key, NamedKey};
use wire::{action, role};

impl View {
    pub(super) fn handle_menu(&mut self, event: &winit::event::KeyEvent) -> bool {
        if self.menu.is_empty() || !event.state.is_pressed() {
            return false;
        }
        let Key::Named(key) = event.logical_key else {
            return false;
        };
        let n = self.menu.len();
        self.active_menu = match (key, self.active_menu) {
            (NamedKey::F10 | NamedKey::ContextMenu, None) => Some(0),
            (NamedKey::Escape | NamedKey::F10 | NamedKey::ContextMenu, Some(_)) => None,
            (NamedKey::ArrowRight | NamedKey::ArrowDown, Some(index)) => Some((index + 1) % n),
            (NamedKey::ArrowLeft | NamedKey::ArrowUp, Some(index)) => Some((index + n - 1) % n),
            (NamedKey::Enter, Some(index)) => {
                let (key, _, enabled) = &self.menu[index];
                if !enabled {
                    return true;
                }
                let _ = self
                    .mailbox
                    .send(Some(self.key), "Menu", Some(V::UInt((*key).into())));
                None
            }
            _ => return false,
        };
        if let Some(index) = self.active_menu {
            let (_, label, enabled) = &self.menu[index];
            let state = if *enabled { "" } else { " (disabled)" };
            self.window.set_title(&format!(
                "{} — ‹ {label}{state} ›  {}/{}",
                self.title,
                index + 1,
                n
            ));
        } else {
            self.window.set_title(&self.title)
        }
        true
    }
    pub(super) fn publish_accessibility(&mut self, delta: &V) -> Result<(), Error> {
        let checked = self.tree.update(delta)?;
        let mut nodes = Vec::with_capacity(checked.nodes.len());
        // The protocol reserves zero for the absence of parent/focus.
        let native = |id: u64| id.checked_add(1).ok_or(InvalidInput);
        let mut work = vec![(checked.root, 0)];
        while let Some((key, parent)) = work.pop() {
            let node = &checked.nodes[&key];
            let role = match node.role.as_str() {
                "window" => role::WINDOW,
                "group" => role::GROUP,
                "label" | "text" => role::LABEL,
                "button" => role::BUTTON,
                "textinput" | "text_input" | "textbox" | "password" | "passwordinput"
                | "password_input" | "secret" | "secure" => role::TEXT_INPUT,
                "image" => role::IMAGE,
                "checkbox" => role::CHECKBOX,
                "link" => role::LINK,
                _ => return Err(Unsupported),
            };
            let mut actions = 0;
            for a in &node.actions {
                actions |= match a.as_str() {
                    "focus" => action::FOCUS,
                    "click" => action::CLICK,
                    "increment" => action::INCREMENT,
                    "decrement" => action::DECREMENT,
                    _ => return Err(Unsupported),
                };
            }
            let [x, y, width, height] = node.bounds;
            let id = native(key)?;
            nodes.push(wire::Node {
                id,
                parent,
                role,
                actions,
                bounds: wire::Rect {
                    x,
                    y,
                    width,
                    height,
                },
                label: node.label.clone(),
                value: node.value.clone().unwrap_or_default(),
            });
            work.extend(node.children.iter().rev().map(|&child| (child, id)));
        }
        let next = wire::Semantics {
            revision: id(),
            previous: 0,
            focus: checked.focus.map(native).transpose()?.unwrap_or(0),
            nodes,
        };
        let validated = wire::Semantics::default()
            .apply(next)
            .map_err(|_| InvalidInput)?;
        self.access
            .publish(Arc::new(validated), self.window.scale_factor() as f32);
        self.tree = checked;
        Ok(())
    }
    pub(super) fn accessibility_events(&mut self) {
        self.access.dispatch(|e| {
            let wire::EventKind::Accessibility { node, action, .. } = e else {
                self.mailbox.overflow();
                return;
            };
            let name = match action {
                action::FOCUS => "focus",
                action::CLICK => "click",
                action::INCREMENT => "increment",
                action::DECREMENT => "decrement",
                _ => return,
            };
            let Some(id) = node.checked_sub(1) else {
                return;
            };
            let _ = self.mailbox.send(
                Some(self.key),
                "Accessibility",
                Some(record([
                    ("id", V::UInt(id.into())),
                    ("action", V::String(name.into())),
                    ("value", option(None)),
                ])),
            );
        });
    }
}
