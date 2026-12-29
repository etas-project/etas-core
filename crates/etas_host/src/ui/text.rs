//! App-local font identities and immutable layout snapshots. All shaping,
//! fallback and glyph rasterization happen once, in the layout operation.
use super::{Error, V, Value, id, record, render};
use cosmic_text::{Attrs, AttrsOwned, Buffer, Family, FontSystem, Metrics, Shaping, Wrap, fontdb};
use etas_builtin::text::unicode::next_grapheme_boundary;
use std::{collections::HashMap, sync::Arc};
use tiny_skia::{FilterQuality, Mask, Pixmap, PixmapPaint, Point, Transform};

mod snapshot;
use snapshot::{Bitmap, Snapshot};

const FONT_BYTES: usize = 64 << 20;
const RASTER_BYTES: usize = 96 << 20;

#[derive(Default)]
pub(super) struct Fonts {
    system: Option<Box<FontSystem>>,
    handles: HashMap<fontdb::ID, u64>,
    faces: HashMap<u64, fontdb::ID>,
    layouts: HashMap<u64, Bitmap>,
    loaded: usize,
    raster: usize,
}

fn font_value(
    system: &FontSystem,
    handles: &mut HashMap<fontdb::ID, u64>,
    faces: &mut HashMap<u64, fontdb::ID>,
    face: fontdb::ID,
) -> Result<V, Error> {
    let info = system.db().face(face).ok_or(Error::WrongOwner)?;
    let family = info.families.first().ok_or(Error::InvalidInput)?.0.clone();
    let key = *handles.entry(face).or_insert_with(|| {
        let key = id();
        faces.insert(key, face);
        key
    });
    Ok(record([
        ("endpoint", V::UInt(key.into())),
        ("family", V::String(family)),
    ]))
}

impl Fonts {
    pub(super) fn fonts(&mut self) -> Result<V, Error> {
        let system = self
            .system
            .get_or_insert_with(|| Box::new(FontSystem::new()));
        let values = system
            .db()
            .faces()
            .filter(|f| !f.families.is_empty())
            .map(|f| font_value(system, &mut self.handles, &mut self.faces, f.id))
            .collect::<Result<_, _>>()?;
        Ok(V::List(values))
    }

    pub(super) fn load(&mut self, bytes: &V) -> Result<V, Error> {
        let V::Bytes(data) = bytes else {
            return Err(Error::InvalidInput);
        };
        if self.loaded + data.len() > FONT_BYTES
            || ttf_parser::fonts_in_collection(data).is_some_and(|n| n > 64)
        {
            return Err(Error::LimitExceeded);
        }
        ttf_parser::Face::parse(data, 0).map_err(|_| Error::InvalidInput)?;
        let system = self
            .system
            .get_or_insert_with(|| Box::new(FontSystem::new()));
        let loaded = system
            .db_mut()
            .load_font_source(fontdb::Source::Binary(Arc::new(data.clone())));
        let &first = loaded.first().ok_or(Error::InvalidInput)?;
        self.loaded += data.len();
        font_value(system, &mut self.handles, &mut self.faces, first)
    }

    pub(super) fn layout(&mut self, text: &str, style: &V, constraints: &V) -> Result<V, Error> {
        let size = style.field("size")?.number()?;
        let height = style
            .field("line_height")?
            .option()?
            .map(Value::number)
            .transpose()?
            .unwrap_or(size * 1.25);
        let width = constraints
            .field("width")?
            .option()?
            .map(Value::number)
            .transpose()?;
        let wrap = constraints.field("wrap")?.boolean()?;
        let color = render::rgba(style.field("color")?)?;
        if size <= 0. || height <= 0. || width.is_some_and(|w| w <= 0.) {
            return Err(Error::InvalidInput);
        }
        let requested = style.field("fonts")?.list()?;
        if text.len() > 65536
            || requested.len() > 64
            || size > 512.
            || height > 8192.
            || width.is_some_and(|w| w > 65536.)
            || self.layouts.len() >= 65536
        {
            return Err(Error::LimitExceeded);
        }
        let faces = requested
            .iter()
            .map(|font| {
                self.faces
                    .get(&font.endpoint()?)
                    .copied()
                    .ok_or(Error::WrongOwner)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let system = self
            .system
            .get_or_insert_with(|| Box::new(FontSystem::new()));
        if system.db().faces().next().is_none() {
            return Err(Error::Unsupported);
        }
        let source = Input::new(text, constraints.field("direction")?)?;
        let mut buffer = Buffer::new(system, Metrics::new(size, height));
        {
            let spans = source.styles(system, &faces)?;
            let mut writer = buffer.borrow_with(system);
            writer.set_size(width, None);
            writer.set_wrap(if wrap { Wrap::WordOrGlyph } else { Wrap::None });
            writer.set_rich_text(
                spans
                    .iter()
                    .map(|(slice, attrs)| (*slice, attrs.as_attrs())),
                &Attrs::new(),
                Shaping::Advanced,
                None,
            );
            writer.shape_until_scroll(false);
        }
        let mut snapshot = Snapshot::default();
        for run in buffer.layout_runs() {
            snapshot.row(&run, &source, |face| {
                font_value(system, &mut self.handles, &mut self.faces, face)
            })?;
        }
        let bitmap = snapshot.rasterize(system, color, RASTER_BYTES - self.raster)?;
        self.raster += bitmap.pixels.data().len();
        let key = id();
        self.layouts.insert(key, bitmap);
        Ok(snapshot.value(key))
    }

    pub(super) fn draw(
        &self,
        handle: &V,
        at: Point,
        target: &mut Pixmap,
        transform: Transform,
        clip: Option<&Mask>,
    ) -> Result<(), Error> {
        let layout = self
            .layouts
            .get(&handle.endpoint()?)
            .ok_or(Error::WrongOwner)?;
        let transform =
            transform.pre_translate(at.x + layout.left as f32, at.y + layout.top as f32);
        if !transform.is_finite() {
            return Err(Error::InvalidInput);
        }
        target.draw_pixmap(
            0,
            0,
            layout.pixels.as_ref(),
            &PixmapPaint {
                quality: FilterQuality::Bilinear,
                ..Default::default()
            },
            transform,
            clip,
        );
        Ok(())
    }
}

// Use the same Unicode tables and break rules as Etas, including the
// trailing insertion point. The shaping backend may use another UAX version.
fn offsets(text: &str) -> impl Iterator<Item = usize> + '_ {
    std::iter::successors(Some(0), move |&start| {
        (start < text.len()).then(|| next_grapheme_boundary(text, start))
    })
}

// Directional marks establish paragraph base direction without overriding
// embedded runs. They never appear in exported clusters or byte offsets.
struct Input<'a> {
    original: &'a str,
    shaped: String,
    starts: Vec<usize>,
    prefix: usize,
    boundaries: Vec<usize>,
}

impl<'a> Input<'a> {
    fn new(original: &'a str, direction: &V) -> Result<Self, Error> {
        let mark = match direction.case()? {
            ("Auto", []) => "",
            ("Ltr", []) => "\u{200e}",
            ("Rtl", []) => "\u{200f}",
            _ => return Err(Error::InvalidInput),
        };
        let mut shaped = String::new();
        let mut starts = Vec::new();
        for (range, _) in cosmic_text::LineIter::new(original) {
            if !starts.is_empty() {
                shaped.push('\n');
            }
            starts.push(range.start);
            shaped.push_str(mark);
            shaped.push_str(&original[range]);
        }
        if original.is_empty() || original.ends_with(['\n', '\r']) {
            if !starts.is_empty() {
                shaped.push('\n');
            }
            starts.push(original.len());
            shaped.push_str(mark);
        }
        let boundaries = offsets(original).collect();
        Ok(Self {
            original,
            shaped,
            starts,
            prefix: mark.len(),
            boundaries,
        })
    }

    // Resolve the first requested face covering a whole grapheme. Coalesce
    // consecutive choices so kerning, ligatures and joining are preserved.
    fn styles(
        &self,
        system: &FontSystem,
        requested: &[fontdb::ID],
    ) -> Result<Vec<(&str, AttrsOwned)>, Error> {
        if requested.is_empty() {
            return Ok(vec![(&self.shaped, AttrsOwned::new(&Attrs::new()))]);
        }
        let boundaries = offsets(&self.shaped).collect::<Vec<_>>();
        let mut clusters = boundaries
            .windows(2)
            .map(|pair| (pair[0], None))
            .collect::<Vec<_>>();
        let mut remaining = clusters.len();
        for &face in requested {
            if remaining == 0 {
                break;
            }
            system.db().with_face_data(face, |data, index| {
                let Ok(font) = ttf_parser::Face::parse(data, index) else {
                    return;
                };
                for ((_, slot), span) in clusters.iter_mut().zip(boundaries.windows(2)) {
                    let cluster = &self.shaped[span[0]..span[1]];
                    if slot.is_none()
                        && cluster.chars().all(|c| {
                            matches!(c, '\u{200d}' | '\u{fe0e}' | '\u{fe0f}')
                                || font.glyph_index(c).is_some()
                        })
                    {
                        *slot = Some(face);
                        remaining -= 1;
                    }
                }
            });
        }
        clusters.dedup_by_key(|(_, face)| *face);
        let mut spans = Vec::new();
        for (idx, &(start, face)) in clusters.iter().enumerate() {
            let end = clusters.get(idx + 1).map_or(self.shaped.len(), |v| v.0);
            let mut attrs = Attrs::new();
            if let Some(face) = face {
                let info = system.db().face(face).ok_or(Error::WrongOwner)?;
                let family = &info.families.first().ok_or(Error::InvalidInput)?.0;
                attrs = attrs
                    .family(Family::Name(family))
                    .weight(info.weight)
                    .style(info.style)
                    .stretch(info.stretch);
            }
            spans.push((&self.shaped[start..end], AttrsOwned::new(&attrs)));
        }
        Ok(spans)
    }
}
