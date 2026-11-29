use super::*;
use std::collections::VecDeque;
use tokio::time::Instant;

#[derive(Clone)]
enum State {
    Ground,
    Esc(Instant),
    Utf8(Vec<u8>, bool),
    Csi(Vec<u8>),
    Paste(Vec<u8>),
    DiscardPaste(usize),
    DiscardCsi,
    StringEscape(Vec<u8>),
    DiscardString(bool),
}
pub(super) struct Decoder {
    state: State,
    pub pending_reports: std::collections::HashSet<u16>,
    pub replies: std::collections::HashMap<u16, u8>,
    pub queue: VecDeque<Result<V, HostError>>,
    options: Options,
}
impl Decoder {
    pub fn new(options: Options) -> Self {
        Self {
            state: State::Ground,
            queue: VecDeque::new(),
            pending_reports: Default::default(),
            replies: Default::default(),
            options,
        }
    }
    // Inspect retained bytes during capability negotiation without advancing the
    // application's parser or copying its event queue.
    pub fn probe_cursor(&self) -> Self {
        Self {
            state: self.state.clone(),
            pending_reports: self.pending_reports.clone(),
            ..Self::new(self.options.clone())
        }
    }
    pub fn inspect_replies(&mut self, bytes: &[u8], live: &mut Self) {
        for byte in bytes {
            self.feed(std::slice::from_ref(byte));
            self.queue.clear();
        }
        for (id, reply) in self.replies.drain() {
            live.pending_reports.remove(&id);
            live.replies.insert(id, reply);
        }
    }
    pub fn escape_deadline(&self) -> Option<Instant> {
        if let State::Esc(start) = self.state {
            start.checked_add(self.options.escape)
        } else {
            None
        }
    }
    pub fn expire(&mut self, now: Instant) {
        if self.escape_deadline().is_some_and(|t| t <= now) {
            self.state = State::Ground;
            self.push(Ok(key(unit_tag("Escape"), 0, "Press", None)));
        }
    }
    pub fn push(&mut self, event: Result<V, HostError>) {
        if let (Some(Ok(prev)), Ok(next)) = (self.queue.back_mut(), &event)
            && coalescible(prev).is_some()
            && coalescible(prev) == coalescible(next)
        {
            *prev = next.clone();
            return;
        }
        if self.queue.len() >= self.options.queue_cap {
            if self.queue.back().is_some_and(Result::is_ok) {
                self.queue.push_back(Err(error("QueueFull")));
            }
        } else {
            self.queue.push_back(event);
        }
    }
    pub fn has_room(&self) -> bool {
        self.queue.len() < self.options.queue_cap
    }
    // Each input byte produces at most one event. Stop at capacity and leave
    // the unread suffix in the session's buffer for the next delivery.
    pub fn feed_available(&mut self, input: &[u8]) -> usize {
        let mut consumed = 0;
        while consumed < input.len() && self.has_room() {
            let count = (input.len() - consumed).min(self.options.queue_cap - self.queue.len());
            self.feed(&input[consumed..consumed + count]);
            consumed += count;
        }
        consumed
    }
    // Every byte is consumed once. Paste delimiter lookbehind has fixed size.
    pub fn feed(&mut self, input: &[u8]) {
        for &byte in input {
            let old = std::mem::replace(&mut self.state, State::Ground);
            match old {
                State::Ground if byte == 27 => self.state = State::Esc(Instant::now()),
                State::Esc(_) if matches!(byte, b'[' | b'O') => {
                    self.state = State::Csi(vec![27, byte])
                }
                State::Esc(_) if matches!(byte, b']' | b'P' | b'^' | b'_') => {
                    self.state = State::StringEscape(vec![27, byte])
                }
                State::StringEscape(mut bytes) => {
                    bytes.push(byte);
                    let end = bytes.ends_with(b"\x1b\\") || byte == 7;
                    if bytes.len() > self.options.event_cap {
                        self.push(Err(error("EventTooLarge")));
                        if !end {
                            self.state = State::DiscardString(byte == 27);
                        }
                    } else if end {
                        self.push(Ok(tag("Unknown", vec![V::Bytes(bytes)])));
                    } else {
                        self.state = State::StringEscape(bytes);
                    }
                }
                State::DiscardString(esc) => {
                    if !(esc && byte == b'\\' || byte == 7) {
                        self.state = State::DiscardString(byte == 27);
                    }
                }
                State::DiscardCsi => {
                    if !(0x40..=0x7e).contains(&byte) {
                        self.state = State::DiscardCsi;
                    }
                }
                State::DiscardPaste(matched) => {
                    let end = b"\x1b[201~";
                    let n = if byte == end[matched] {
                        matched + 1
                    } else {
                        usize::from(byte == 27)
                    };
                    if n != end.len() {
                        self.state = State::DiscardPaste(n);
                    }
                }
                State::Esc(_) => self.scalar(vec![byte], true),
                State::Ground => self.scalar(vec![byte], false),
                State::Utf8(mut bytes, alt) => {
                    bytes.push(byte);
                    self.scalar(bytes, alt);
                }
                State::Csi(mut bytes) => {
                    bytes.push(byte);
                    if bytes.len() > self.options.event_cap {
                        self.push(Err(error("EventTooLarge")));
                        if !(0x40..=0x7e).contains(&byte) {
                            self.state = State::DiscardCsi;
                        }
                    } else if (0x40..=0x7e).contains(&byte) {
                        if bytes == b"\x1b[200~" {
                            self.state = State::Paste(Vec::new());
                        } else if query_reply(&bytes) {
                            if let Some(seq) = bytes.strip_prefix(b"\x1b[?") {
                                if let Some(s) = seq
                                    .strip_suffix(b"$y")
                                    .and_then(|s| std::str::from_utf8(s).ok())
                                    && let Some((mode, state)) = s.split_once(';')
                                    && let (Ok(n), Ok(v)) = (mode.parse(), state.parse())
                                    && v <= 4
                                    && self.pending_reports.remove(&n)
                                {
                                    self.replies.insert(n, v);
                                }
                                if seq.ends_with(b"u") && self.pending_reports.remove(&0) {
                                    self.replies.insert(0, 1);
                                }
                            }
                        } else {
                            self.push(Ok(report(bytes)));
                        }
                    } else {
                        self.state = State::Csi(bytes);
                    }
                }
                State::Paste(mut bytes) => {
                    bytes.push(byte);
                    const END: &[u8] = b"\x1b[201~";
                    if bytes.ends_with(END) {
                        bytes.truncate(bytes.len() - END.len());
                        let event = if bytes.len() > self.options.paste_cap {
                            Err(error("EventTooLarge"))
                        } else {
                            String::from_utf8(bytes)
                                .map(|s| tag("Paste", vec![V::String(s)]))
                                .map_err(|_| error("InvalidUtf8"))
                        };
                        self.push(event);
                    } else if bytes.len().saturating_sub(self.options.paste_cap) > 0
                        && !(1..END.len()).any(|n| {
                            bytes.len() - self.options.paste_cap <= n && bytes.ends_with(&END[..n])
                        })
                    {
                        self.push(Err(error("EventTooLarge")));
                        let prefix = (1..END.len())
                            .rev()
                            .find(|n| bytes.ends_with(&END[..*n]))
                            .unwrap_or(0);
                        self.state = State::DiscardPaste(prefix);
                    } else {
                        self.state = State::Paste(bytes);
                    }
                }
            }
        }
    }
    fn scalar(&mut self, bytes: Vec<u8>, alt: bool) {
        if bytes.len() + usize::from(alt) > self.options.event_cap {
            self.push(Err(error("EventTooLarge")));
            return;
        }
        let s = match std::str::from_utf8(&bytes) {
            Ok(s) => s,
            Err(e) if e.error_len().is_none() => {
                self.state = State::Utf8(bytes, alt);
                return;
            }
            Err(_) => {
                self.push(Err(error("InvalidUtf8")));
                return;
            }
        };
        let c = s.chars().next().expect("one input scalar");
        let mods = if alt { 2 } else { 0 };
        let event = match c {
            '\r' | '\n' => key(unit_tag("Enter"), mods, "Press", None),
            '\t' => key(unit_tag("Tab"), mods, "Press", None),
            '\x7f' | '\x08' => key(unit_tag("Backspace"), mods, "Press", None),
            '\x1b' => key(unit_tag("Escape"), mods, "Press", None),
            '\0'..='\x1f' => key(
                tag(
                    "Char",
                    vec![V::String(((u32::from(c) as u8 + 96) as char).to_string())],
                ),
                mods | 4,
                "Press",
                None,
            ),
            _ => key(
                tag("Char", vec![V::String(s.into())]),
                mods,
                "Press",
                Some(s.to_owned()),
            ),
        };
        self.push(Ok(event));
    }
}
fn modifiers(bits: u16) -> V {
    set([
        "Shift", "Alt", "Ctrl", "Super", "Hyper", "Meta", "CapsLock", "NumLock",
    ]
    .into_iter()
    .enumerate()
    .filter_map(|(i, s)| (bits & (1 << i) != 0).then_some(s)))
}
fn key(code: V, bits: u16, kind: &str, text: Option<String>) -> V {
    tag(
        "Key",
        vec![record([
            ("code", code),
            ("kind", unit_tag(kind)),
            ("modifiers", modifiers(bits)),
            ("text", opt(text.map(V::String))),
        ])],
    )
}
fn coalescible(value: &V) -> Option<&'static str> {
    let V::Variant { name, fields } = value else {
        return None;
    };
    if name == "Resize" {
        return Some("Resize");
    }
    if name == "Mouse"
        && let [V::Record(mouse)] = fields.as_slice()
        && mouse
            .iter()
            .any(|(k, v)| k == "kind" && matches!(v,V::Variant{name,..} if name=="Move"))
    {
        return Some("Move");
    }
    None
}
fn query_reply(s: &[u8]) -> bool {
    s.starts_with(b"\x1b[?") && (s.ends_with(b"$y") || s.ends_with(b"u") || s.ends_with(b"c"))
        || s.starts_with(b"\x1b[>") && s.ends_with(b"c")
}
fn report(bytes: Vec<u8>) -> V {
    let unknown = || tag("Unknown", vec![V::Bytes(bytes.clone())]);
    let last = *bytes.last().unwrap();
    let Ok(body) = std::str::from_utf8(&bytes[2..bytes.len() - 1]) else {
        return unknown();
    };
    if let Some(data) = body.strip_prefix('<')
        && matches!(last, b'm' | b'M')
    {
        let mut p = data.split(';').map(str::parse::<u32>);
        if let (Some(Ok(b)), Some(Ok(x)), Some(Ok(y)), None) =
            (p.next(), p.next(), p.next(), p.next())
            && x > 0
            && y > 0
        {
            let low = b & 3;
            let button = if low == 3 || b & 64 != 0 {
                None
            } else if b & 128 != 0 {
                Some(tag("Other", vec![V::UInt((8 + low).into())]))
            } else {
                Some(unit_tag(["Left", "Middle", "Right"][low as usize]))
            };
            let kind = if b & 64 != 0 {
                let (dx, dy) = [(0, -1), (0, 1), (-1, 0), (1, 0)][low as usize];
                tag("Scroll", vec![V::Int(dx), V::Int(dy)])
            } else if b & 32 != 0 {
                unit_tag(if button.is_none() { "Move" } else { "Drag" })
            } else {
                unit_tag(if last == b'm' { "Up" } else { "Down" })
            };
            return tag(
                "Mouse",
                vec![record([
                    ("kind", kind),
                    ("button", opt(button)),
                    ("modifiers", modifiers((b >> 2) as u16 & 7)),
                    ("column", V::UInt((x - 1).into())),
                    ("row", V::UInt((y - 1).into())),
                ])],
            );
        }
        return unknown();
    }
    if body.is_empty() && matches!(last, b'I' | b'O') && bytes[1] == b'[' {
        return tag("Focus", vec![V::Bool(last == b'I')]);
    }
    let mut params = body.split(';');
    let number = params.next().unwrap_or("");
    let mut modparts = params.next().unwrap_or("1").split(':');
    let Some(mods) = modparts
        .next()
        .and_then(|s| s.parse::<u16>().ok())
        .and_then(|n| n.checked_sub(1))
    else {
        return unknown();
    };
    let kind = match modparts.next() {
        None | Some("1") => "Press",
        Some("2") => "Repeat",
        Some("3") => "Release",
        _ => return unknown(),
    };
    let code = match last {
        b'A' => unit_tag("Up"),
        b'B' => unit_tag("Down"),
        b'C' => unit_tag("Right"),
        b'D' => unit_tag("Left"),
        b'H' => unit_tag("Home"),
        b'F' => unit_tag("End"),
        b'P'..=b'S' if bytes[1] == b'O' => tag("Function", vec![V::UInt((last - b'P' + 1).into())]),
        b'~' => match number {
            "1" | "7" => unit_tag("Home"),
            "2" => unit_tag("Insert"),
            "3" => unit_tag("Delete"),
            "4" | "8" => unit_tag("End"),
            "5" => unit_tag("PageUp"),
            "6" => unit_tag("PageDown"),
            s => {
                let Some(i) = [
                    "11", "12", "13", "14", "15", "17", "18", "19", "20", "21", "23", "24",
                ]
                .iter()
                .position(|n| *n == s) else {
                    return unknown();
                };
                tag("Function", vec![V::UInt(i as u128 + 1)])
            }
        },
        b'u' => {
            let Some(c) = number
                .split(':')
                .next()
                .and_then(|s| s.parse().ok())
                .and_then(char::from_u32)
            else {
                return unknown();
            };
            let text = params.next().and_then(|s| {
                s.split(':')
                    .map(|n| n.parse().ok().and_then(char::from_u32))
                    .collect::<Option<String>>()
            });
            let code = match c {
                '\r' => unit_tag("Enter"),
                '\t' => unit_tag("Tab"),
                '\x1b' => unit_tag("Escape"),
                '\x7f' => unit_tag("Backspace"),
                '\u{e000}'..='\u{f8ff}' => unit_tag("Unknown"),
                _ => tag("Char", vec![V::String(c.to_string())]),
            };
            return key(code, mods, kind, text);
        }
        _ => return unknown(),
    };
    key(code, mods, kind, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(queue_cap: usize) -> Options {
        Options {
            controlling: false,
            modes: Modes {
                raw: true,
                cursor_visible: false,
                alternate_screen: Request::Off,
                mouse: Request::Off,
                mouse_mode: 0,
                paste: Request::Prefer,
                focus: Request::Prefer,
                keyboard: Request::Off,
            },
            escape: Duration::from_millis(25),
            event_cap: 64,
            paste_cap: 64,
            queue_cap,
        }
    }

    #[test]
    fn wheel_burst_preserves_every_event_and_the_following_click_and_key() {
        let mut decoder = Decoder::new(options(256));
        let mut burst = Vec::new();
        let mut expected = Vec::new();
        for n in 1..=400 {
            let wheel = format!("\x1b[<65;{n};20M").into_bytes();
            expected.push(report(wheel.clone()));
            burst.extend(wheel);
        }
        let click = b"\x1b[<0;49;20M";
        burst.extend(click);
        burst.push(b'x');
        expected.push(report(click.to_vec()));
        expected.push(key(
            tag("Char", vec![V::String("x".into())]),
            0,
            "Press",
            Some("x".into()),
        ));

        let mut events = Vec::new();
        for batch in burst.chunks(4096) {
            let mut unread = batch;
            while !unread.is_empty() {
                let consumed = decoder.feed_available(unread);
                assert!(consumed > 0);
                assert!(decoder.queue.len() <= 256);
                events.extend(decoder.queue.drain(..).map(Result::unwrap));
                unread = &unread[consumed..];
            }
        }
        assert_eq!(events, expected);
    }

    #[test]
    fn fragmented_input_preserves_protocol_and_text_boundaries() {
        let mut decoder = Decoder::new(options(8));
        decoder.pending_reports.insert(25);
        let bytes = "中\x1b[200~é\x1b[201~\x1b[<0;7;4M\x1b[I\x1b[?25;1$y\x1b[99~";
        for byte in bytes.bytes() {
            decoder.feed(&[byte]);
        }
        let events: Vec<_> = decoder.queue.into_iter().map(Result::unwrap).collect();
        let names: Vec<_> = events
            .iter()
            .map(|v| match v {
                V::Variant { name, .. } => name.as_str(),
                _ => panic!(),
            })
            .collect();
        assert_eq!(names, ["Key", "Paste", "Mouse", "Focus", "Unknown"]);
        assert_eq!(events[1], tag("Paste", vec![V::String("é".into())]));
        assert_eq!(decoder.replies.get(&25), Some(&1));
    }
}
