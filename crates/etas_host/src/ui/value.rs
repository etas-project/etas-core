//! Values at the checked Effect boundary. Never persist or trace user payloads.
use super::{Error, V};
use Error::InvalidInput;

pub(super) trait Value {
    fn field(&self, name: &str) -> Result<&V, Error>;
    fn uint(&self) -> Result<u64, Error>;
    fn number(&self) -> Result<f32, Error>;
    fn boolean(&self) -> Result<bool, Error>;
    fn text(&self) -> Result<&str, Error>;
    fn list(&self) -> Result<&[V], Error>;
    fn case(&self) -> Result<(&str, &[V]), Error>;
    fn option(&self) -> Result<Option<&V>, Error>;
    fn endpoint(&self) -> Result<u64, Error>;
}
impl Value for V {
    fn field(&self, name: &str) -> Result<&V, Error> {
        let V::Record(fields) = self else {
            return Err(InvalidInput);
        };
        fields
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v)
            .ok_or(InvalidInput)
    }
    fn uint(&self) -> Result<u64, Error> {
        let V::UInt(value) = self else {
            return Err(InvalidInput);
        };
        u64::try_from(*value).map_err(|_| InvalidInput)
    }
    fn number(&self) -> Result<f32, Error> {
        let V::Float(value) = self else {
            return Err(InvalidInput);
        };
        let n = *value as f32;
        n.is_finite().then_some(n).ok_or(InvalidInput)
    }
    fn boolean(&self) -> Result<bool, Error> {
        if let V::Bool(b) = self {
            Ok(*b)
        } else {
            Err(InvalidInput)
        }
    }
    fn text(&self) -> Result<&str, Error> {
        if let V::String(s) = self {
            Ok(s)
        } else {
            Err(InvalidInput)
        }
    }
    fn list(&self) -> Result<&[V], Error> {
        if let V::List(l) = self {
            Ok(l)
        } else {
            Err(InvalidInput)
        }
    }
    fn case(&self) -> Result<(&str, &[V]), Error> {
        if let V::Variant { name, fields } = self {
            Ok((name, fields))
        } else {
            Err(InvalidInput)
        }
    }
    fn option(&self) -> Result<Option<&V>, Error> {
        match self.case()? {
            ("Some", [v]) => Ok(Some(v)),
            ("None", []) => Ok(None),
            _ => Err(InvalidInput),
        }
    }
    fn endpoint(&self) -> Result<u64, Error> {
        self.field("endpoint")?.uint()
    }
}
pub(super) fn record<const N: usize>(fields: [(&str, V); N]) -> V {
    V::Record(fields.into_iter().map(|(k, v)| (k.into(), v)).collect())
}
pub(super) fn variant(name: &str, fields: Vec<V>) -> V {
    V::Variant {
        name: name.to_owned(),
        fields,
    }
}
pub(super) fn empty(name: &str) -> V {
    variant(name, vec![])
}
pub(super) fn option(value: Option<V>) -> V {
    match value {
        Some(v) => variant("Some", vec![v]),
        None => empty("None"),
    }
}
pub(super) fn point(x: f32, y: f32) -> V {
    record([("x", V::Float(x.into())), ("y", V::Float(y.into()))])
}
pub(super) fn size(w: f32, h: f32) -> V {
    record([
        ("width", V::Float(w.into())),
        ("height", V::Float(h.into())),
    ])
}
pub(super) fn rect(x: f32, y: f32, w: f32, h: f32) -> V {
    record([("origin", point(x, y)), ("size", size(w, h))])
}
pub(super) fn identity(key: u64) -> V {
    record([("value", V::UInt(key.into()))])
}
pub(super) fn event(key: Option<u64>, name: &str, data: Option<V>) -> V {
    record([
        ("window", option(key.map(identity))),
        ("kind", variant(name, data.into_iter().collect())),
    ])
}
