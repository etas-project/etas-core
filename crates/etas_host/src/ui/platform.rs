//! Validation shared by real and deterministic platforms. In particular,
//! neither a path returned by a chooser nor a transfer grants filesystem access.
use super::*;
use Error::{InvalidInput, LimitExceeded};
use std::collections::{HashMap, HashSet};

pub(super) fn capabilities(native: bool, drag: bool, dialogs: bool) -> V {
    record([
        ("ime", V::Bool(true)),
        ("pointer_capture", V::Bool(true)),
        ("touch", V::Bool(true)),
        ("pen", V::Bool(!native)),
        ("drag_drop", V::Bool(drag)),
        ("menus", V::Bool(true)),
        ("dialogs", V::Bool(dialogs)),
        ("accessibility", V::Bool(true)),
    ])
}

pub(super) fn menu(items: &V) -> Result<Vec<(u64, String, bool)>, Error> {
    let mut stack: Vec<_> = items
        .list()?
        .iter()
        .rev()
        .map(|v| (v, true, String::new()))
        .collect();
    let mut ids = HashSet::new();
    let mut out = Vec::new();
    while let Some((item, parent, path)) = stack.pop() {
        let key = item.field("id")?.uint()?;
        if !ids.insert(key) {
            return Err(InvalidInput);
        }
        let label = item.field("label")?.text()?;
        if ids.len() > 1024 || path.len() + label.len() > 4096 {
            return Err(LimitExceeded);
        }
        let enabled = parent && item.field("enabled")?.boolean()?;
        let children = item.field("children")?.list()?;
        if children.is_empty() {
            out.push((key, format!("{path}{label}"), enabled))
        } else {
            stack.extend(
                children
                    .iter()
                    .rev()
                    .map(|child| (child, enabled, format!("{path}{label} / "))),
            );
        }
    }
    Ok(out)
}
pub(super) fn transfer(data: &V) -> Result<(), Error> {
    let V::Map(entries) = data else {
        return Err(InvalidInput);
    };
    if entries.is_empty() {
        return Err(InvalidInput);
    }
    let mut total = 0usize;
    for (k, v) in entries {
        let mime = k.text()?;
        let V::Bytes(bytes) = v else {
            return Err(InvalidInput);
        };
        if mime.is_empty() || mime.len() > 255 || mime.contains(['\0', '\r', '\n']) {
            return Err(InvalidInput);
        }
        total = total.saturating_add(bytes.len());
        if total > 16 << 20 || entries.len() > 64 {
            return Err(LimitExceeded);
        }
    }
    Ok(())
}

#[derive(Default, Clone)]
pub(super) struct Tree {
    pub nodes: HashMap<u64, Node>,
    pub root: u64,
    pub focus: Option<u64>,
}
#[derive(Clone)]
pub(super) struct Node {
    pub role: String,
    pub label: String,
    pub value: Option<String>,
    pub children: Vec<u64>,
    pub bounds: [f32; 4],
    pub actions: Vec<String>,
}
pub(super) fn bounds(rect: &V) -> Result<[f32; 4], Error> {
    let origin = rect.field("origin")?;
    let size = rect.field("size")?;
    let w = size.field("width")?.number()?;
    let h = size.field("height")?.number()?;
    if w < 0. || h < 0. {
        return Err(InvalidInput);
    }
    Ok([
        origin.field("x")?.number()?,
        origin.field("y")?.number()?,
        w,
        h,
    ])
}
impl Tree {
    pub fn update(&self, delta: &V) -> Result<Self, Error> {
        let mut next = Self {
            root: delta.field("root")?.uint()?,
            focus: delta
                .field("focus")?
                .option()?
                .map(Value::uint)
                .transpose()?,
            nodes: self.nodes.clone(),
        };
        let mut seen = HashSet::new();
        for k in delta.field("removed")?.list()? {
            let key = k.uint()?;
            if !seen.insert(key) || next.nodes.remove(&key).is_none() {
                return Err(InvalidInput);
            }
        }
        for node in delta.field("changed")?.list()? {
            let key = node.field("id")?.uint()?;
            if !seen.insert(key) {
                return Err(InvalidInput);
            }
            let role = node.field("role")?.text()?.to_ascii_lowercase();
            let secret = matches!(
                role.as_str(),
                "password" | "passwordinput" | "password_input" | "secret" | "secure"
            );
            let label = if secret {
                String::new()
            } else {
                node.field("label")?.text()?.into()
            };
            let value = if secret {
                None
            } else {
                node.field("value")?
                    .option()?
                    .map(|v| v.text().map(str::to_owned))
                    .transpose()?
            };
            let children = node
                .field("children")?
                .list()?
                .iter()
                .map(Value::uint)
                .collect::<Result<Vec<_>, _>>()?;
            let actions = node
                .field("actions")?
                .list()?
                .iter()
                .map(|v| v.text().map(str::to_ascii_lowercase))
                .collect::<Result<Vec<_>, _>>()?;
            if label.len() > 16384
                || value.as_ref().is_some_and(|s| s.len() > 65536)
                || actions.len() > 32
                || children.len() > 16384
            {
                return Err(LimitExceeded);
            }
            next.nodes.insert(
                key,
                Node {
                    role,
                    label,
                    value,
                    children,
                    actions,
                    bounds: bounds(node.field("bounds")?)?,
                },
            );
        }
        if next.nodes.len() > 16384 {
            return Err(LimitExceeded);
        }
        seen.clear();
        let mut stack = vec![next.root];
        while let Some(key) = stack.pop() {
            if !seen.insert(key) {
                return Err(InvalidInput);
            }
            let current = next.nodes.get(&key).ok_or(InvalidInput)?;
            if current.children.len() > next.nodes.len() {
                return Err(InvalidInput);
            }
            stack.extend(&current.children);
        }
        if seen.len() != next.nodes.len() || next.focus.is_some_and(|k| !seen.contains(&k)) {
            return Err(InvalidInput);
        }
        Ok(next)
    }
}

pub(super) fn relative(root: &V) -> Result<std::path::PathBuf, Error> {
    let path = root.field("relative")?.text()?;
    if path == "." {
        return Ok(".".into());
    }
    crate::sandbox::workspace::normalize_relative(std::path::Path::new(path))
        .map_err(|_| InvalidInput)
}
pub(super) fn selection(root: &V, selected: &std::path::Path) -> Result<V, Error> {
    let base = relative(root)?;
    let path =
        crate::sandbox::workspace::normalize_relative(selected).map_err(|_| Error::Denied)?;
    if base != std::path::Path::new(".") && !path.starts_with(base) {
        return Err(Error::Denied);
    }
    Ok(option(Some(record([(
        "relative",
        V::String(path.to_str().ok_or(InvalidInput)?.into()),
    )]))))
}

#[derive(Default)]
pub(super) struct Virtual {
    menus: HashMap<u64, Vec<(u64, String, bool)>>,
    trees: HashMap<u64, Tree>,
    pub selection: Option<std::path::PathBuf>,
    pub notifications: usize,
    pub drag: Option<V>,
}
impl Virtual {
    pub fn remove(&mut self, key: u64) {
        self.trees.remove(&key);
        self.menus.remove(&key);
    }
    pub fn request(&mut self, op: Operation, key: u64, args: &[V]) -> Result<V, Error> {
        use Operation::*;
        let arg = || args.get(1).ok_or(InvalidInput);
        match op {
            Capabilities => return Ok(capabilities(false, true, true)),
            Monitors => {
                return Ok(V::List(vec![record([
                    ("name", V::String("Virtual".into())),
                    ("bounds", rect(0., 0., 1280., 1024.)),
                    ("scale", V::Float(1.)),
                    ("primary", V::Bool(true)),
                ])]));
            }
            Appearance => return Ok(empty("Light")),
            SetIme => {
                bounds(arg()?.field("caret")?)?;
            }
            SetCursor => {
                arg()?.case()?;
            }
            CapturePointer | ReleasePointer => return Err(InvalidInput),
            SetMenu => {
                self.menus.insert(key, menu(arg()?)?);
            }
            UpdateAccessibility => {
                let tree = self.trees.entry(key).or_default();
                *tree = tree.update(arg()?)?;
            }
            Show => {
                self.notifications += 1;
            }
            OpenFileDialog | SaveFileDialog => {
                relative(arg()?)?;
                return if let Some(path) = self.selection.take() {
                    selection(arg()?, &path)
                } else {
                    Ok(option(None))
                };
            }
            StartDrag => {
                transfer(arg()?)?;
                self.drag = Some(arg()?.clone());
            }
            _ => return Err(Error::Unsupported),
        }
        Ok(V::Unit)
    }
}
