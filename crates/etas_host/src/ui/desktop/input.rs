use super::*;
use winit::event::{Ime, MouseScrollDelta, TouchPhase};
use wire::{EventKind as E, Property};

fn modifiers(bits: u32) -> V {
    V::List(
        ["Shift", "Ctrl", "Alt", "Super"]
            .iter()
            .enumerate()
            .filter(|(i, _)| bits & (1 << i) != 0)
            .map(|(_, name)| empty(name))
            .collect(),
    )
}
fn range(start: u32, end: u32) -> V {
    record([
        ("start", V::UInt(start.into())),
        ("end", V::UInt(end.into())),
        ("include_start", V::Bool(true)),
        ("include_end", V::Bool(false)),
    ])
}
impl View {
    pub(super) fn set_ime(&mut self, opts: &V) -> Result<(), Error> {
        let enabled = opts.field("enabled")?.boolean()?;
        let secure = opts.field("secure")?.boolean()?;
        let [x, y, width, height] = platform::bounds(opts.field("caret")?)?;
        let mut snapshot = wire::Surrounding {
            revision: id(),
            text: String::new(),
            selection: 0..0,
        };
        if enabled && !secure {
            if let Some(value) = opts.field("surrounding")?.option()? {
                let text = value.text()?;
                if text.len() > 1 << 20 {
                    return Err(LimitExceeded);
                }
                snapshot.text = text.to_owned();
            }
            if let Some(v) = opts.field("selection")?.option()? {
                let start = v
                    .field("start")?
                    .uint()?
                    .checked_add(u64::from(!v.field("include_start")?.boolean()?))
                    .ok_or(InvalidInput)?;
                let end = v
                    .field("end")?
                    .uint()?
                    .checked_add(u64::from(v.field("include_end")?.boolean()?))
                    .ok_or(InvalidInput)?;
                if start > end
                    || !snapshot.text.is_char_boundary(start as usize)
                    || !snapshot.text.is_char_boundary(end as usize)
                {
                    return Err(InvalidInput);
                }
                snapshot.selection = start as u32..end as u32;
            }
        }
        self.secure = secure;
        if !enabled {
            self.cancel_composition();
            self.input.ime.reset();
        }
        self.window.set_ime_purpose(if secure {
            winit::window::ImePurpose::Password
        } else {
            winit::window::ImePurpose::Normal
        });
        self.input.configure(
            &self.window,
            vec![
                Property::Surrounding(snapshot),
                Property::Caret(wire::Rect {
                    x,
                    y,
                    width,
                    height,
                }),
                Property::Ime(enabled),
            ],
        );
        Ok(())
    }
    fn cancel_composition(&mut self) {
        if std::mem::take(&mut self.composing) {
            self.emit("Composition", Some(empty("Cancel")))
        }
    }
    fn emit(&self, name: &'static str, value: Option<V>) {
        let _ = self.mailbox.send(Some(self.key), name, value);
    }
    fn pointer(
        &mut self,
        key: u64,
        phase: &str,
        at: (f32, f32),
        button: Option<V>,
        pressure: Option<f32>,
        bits: u32,
    ) {
        if phase == "Down" {
            self.pressed.insert(key);
        }
        if phase == "Up" || phase == "Cancel" {
            self.pressed.remove(&key);
            if self.captured == Some(key) {
                self.captured = None;
                let _ = self.window.set_cursor_grab(CursorGrabMode::None);
            }
        }
        let device = if key >= 1 << 63 { "Touch" } else { "Mouse" };
        if device == "Mouse" {
            self.cursor = at;
        }
        self.emit(
            "Pointer",
            Some(record([
                ("id", V::UInt(key.into())),
                ("device", empty(device)),
                ("phase", empty(phase)),
                ("at", point(at.0, at.1)),
                ("button", option(button)),
                (
                    "pressure",
                    option(pressure.map(|p| V::Float(p.clamp(0., 1.).into()))),
                ),
                ("modifiers", modifiers(bits)),
            ])),
        )
    }
    fn translate(&mut self, event: E, native: &WindowEvent) {
        match event {
            E::Key {
                physical,
                logical,
                down,
                repeat,
                modifiers: bits,
            } => self.emit(
                "Key",
                Some(record([
                    (
                        "physical",
                        option((physical != u32::MAX).then_some(V::UInt(physical.into()))),
                    ),
                    ("logical", V::String(logical)),
                    ("modifiers", modifiers(bits)),
                    (
                        "kind",
                        empty(if !down {
                            "Release"
                        } else if repeat {
                            "Repeat"
                        } else {
                            "Press"
                        }),
                    ),
                ])),
            ),
            E::PointerMove {
                pointer,
                x,
                y,
                modifiers,
                ..
            } => self.pointer(pointer, "Move", (x, y), None, None, modifiers),
            E::Button {
                pointer,
                x,
                y,
                button,
                down,
                modifiers,
            } => {
                let button = match button {
                    1 => empty("Left"),
                    2 => empty("Right"),
                    3 => empty("Middle"),
                    n => variant("Other", vec![V::UInt(n.saturating_sub(6).into())]),
                };
                self.pointer(
                    pointer,
                    if down { "Down" } else { "Up" },
                    (x, y),
                    Some(button),
                    None,
                    modifiers,
                );
            }
            E::Scroll {
                x,
                y,
                dx,
                dy,
                modifiers: bits,
                ..
            } => {
                let (unit, delta) = match native {
                    WindowEvent::MouseWheel {
                        delta: MouseScrollDelta::LineDelta(a, b),
                        ..
                    } => ("Lines", point(*a, *b)),
                    _ => ("Pixels", point(dx, dy)),
                };
                self.emit(
                    "Scroll",
                    Some(record([
                        ("at", point(x, y)),
                        ("delta", delta),
                        ("unit", empty(unit)),
                        ("modifiers", modifiers(bits)),
                    ])),
                )
            }
            E::Composition(edit) => {
                if edit.text.is_empty() {
                    self.cancel_composition();
                    return;
                }
                if !self.composing {
                    self.emit("Composition", Some(empty("Start")));
                    self.composing = true;
                }
                let selection = match native {
                    WindowEvent::Ime(Ime::Preedit(_, None)) => None,
                    _ => Some(range(edit.selection.start, edit.selection.end)),
                };
                self.emit(
                    "Composition",
                    Some(variant(
                        "Preedit",
                        vec![V::String(edit.text), option(selection)],
                    )),
                );
            }
            E::TextCommit(edit) => {
                self.composing = false;
                // Native key text and an IME commit have distinct delivery paths.
                // Logical key names are never converted to characters.
                if matches!(native, WindowEvent::Ime(Ime::Commit(_))) {
                    self.emit(
                        "Composition",
                        Some(variant("Commit", vec![V::String(edit.text)])),
                    );
                } else {
                    self.emit("TextInput", Some(V::String(edit.text)))
                }
                if self.secure {
                    self.input.ime.snapshot = Some(wire::Surrounding {
                        revision: id(),
                        text: String::new(),
                        selection: 0..0,
                    });
                }
            }
            E::Reset { .. } => {
                self.cancel_composition();
                self.mailbox.overflow();
            }
            _ => {}
        }
    }
    pub(super) fn event(&mut self, event: &WindowEvent) {
        self.access.process(&self.window, event);
        let scale = self.window.scale_factor();
        match event {
            WindowEvent::CloseRequested => self.emit("CloseRequested", None),
            WindowEvent::ThemeChanged(t) => {
                let _ = self
                    .mailbox
                    .send(None, "AppearanceChanged", Some(theme(Some(*t))));
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                let _ = self.mailbox.resize(self.key, metrics(&self.window));
            }
            WindowEvent::RedrawRequested => {
                let _ = self.mailbox.frame(self.key, std::time::Duration::ZERO);
            }
            WindowEvent::Focused(focus) => {
                self.focused = *focus;
                if !focus {
                    for pointer in std::mem::take(&mut self.pressed) {
                        self.pointer(pointer, "Cancel", self.cursor, None, None, 0);
                    }
                    self.input.blur(|_| {});
                    self.cancel_composition();
                }
                self.emit("Focus", Some(V::Bool(*focus)));
            }
            WindowEvent::Touch(t) => {
                let at = t.location.to_logical::<f32>(scale);
                let phase = match t.phase {
                    TouchPhase::Started => "Down",
                    TouchPhase::Ended => "Up",
                    TouchPhase::Cancelled => "Cancel",
                    TouchPhase::Moved => "Move",
                };
                self.pointer(
                    t.id | (1 << 63),
                    phase,
                    (at.x, at.y),
                    None,
                    t.force.map(|f| f.normalized() as f32),
                    0,
                );
            }
            WindowEvent::CursorEntered { .. } => {
                self.pointer(1, "Enter", self.cursor, None, None, 0)
            }
            WindowEvent::CursorLeft { .. } => self.pointer(1, "Leave", self.cursor, None, None, 0),
            WindowEvent::DroppedFile(path) => {
                let name = path.as_os_str().as_encoded_bytes().to_vec();
                self.emit(
                    "Drop",
                    Some(record([
                        ("at", point(self.cursor.0, self.cursor.1)),
                        (
                            "data",
                            V::Map(vec![(
                                V::String("application/x-file-path".into()),
                                V::Bytes(name),
                            )]),
                        ),
                    ])),
                );
            }
            WindowEvent::KeyboardInput { event, .. } if self.handle_menu(event) => {}
            _ => {
                let mut output = vec![];
                self.input.translate(
                    event,
                    scale as f32,
                    self.focused,
                    &abc_ui_platform::desktop_config().limits,
                    |e| output.push(e),
                );
                for item in output {
                    self.translate(item, event);
                }
            }
        }
    }
}
