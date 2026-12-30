//! App-local font identities and immutable layout snapshots. Shape at layout time,
//! lease derived bitmaps only while a submitted frame references them.
use super::{Error, V, Value, id, record, render};
use cosmic_text::{
    Attrs, AttrsList, AttrsOwned, Buffer, BufferLine, Family, FontSystem, LineEnding, Metrics,
    PhysicalGlyph, Shaping, Wrap, fontdb,
};
use etas_builtin::text::unicode::next_grapheme_boundary;
use std::{collections::HashMap, sync::Arc};
use tiny_skia::{FilterQuality, Mask, Pixmap, PixmapPaint, Point, Transform};

mod drawing;
mod snapshot;
use snapshot::{Bitmap, Snapshot};

const FONT_BYTES: usize = 64 << 20;
const RASTER_BYTES: usize = 96 << 20;

#[derive(Default)]
pub(super) struct Fonts {
    system: Option<Box<FontSystem>>,
    handles: HashMap<fontdb::ID, u64>,
    faces: HashMap<u64, fontdb::ID>,
    drawings: drawing::Drawings,
    last_owned: Option<(LayoutKey, V)>,
    // Legacy callers have ID-only endpoints and cannot restore a cache miss.
    requests: HashMap<LayoutKey, u64>,
    layouts: HashMap<u64, (Box<[PhysicalGlyph]>, [u8; 4])>,
    recent: Option<(u64, V)>,
    loaded: usize,
    retained: usize,
}

#[derive(PartialEq, Eq, Hash)]
struct LayoutKey {
    text: Box<str>,
    faces: Box<[fontdb::ID]>,
    direction: Box<str>,
    size: u32,
    height: u32,
    width: Option<u32>,
    wrap: bool,
    color: [u8; 4],
}

impl LayoutKey {
    fn bytes(&self) -> usize {
        std::mem::size_of_val(&*self.faces) + self.text.len() + self.direction.len()
    }
}

#[derive(Default)]
pub(super) struct FrameText<'a> {
    // The first use can provide the drawing for every occurrence of a slot,
    // including re-rasterization after dropping a bitmap under pressure.
    layouts: HashMap<u64, (&'a V, usize)>,
    eviction_cursor: usize,
    bitmaps: HashMap<u64, Bitmap>,
    bytes: usize,
}

impl<'a> FrameText<'a> {
    pub(super) fn track(&mut self, layout: &'a V) -> Result<(), Error> {
        self.layouts
            .entry(drawing::key(layout)?)
            .or_insert((layout, 0))
            .1 += 1;
        Ok(())
    }

    fn reserve(&mut self, size: usize, available: usize) -> Result<(), Error> {
        if size > available {
            return Err(Error::LimitExceeded);
        }
        // Only evict regenerable pixels. Pending references and guest
        // aliases retain their endpoint and exact original glyph placement.
        if self.bytes + size > available {
            self.bitmaps.clear();
            self.bytes = 0;
        }
        self.bytes += size;
        Ok(())
    }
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
        // Loading a face can change fallback, but cannot invalidate existing layouts.
        self.retained -= self.requests.keys().map(LayoutKey::bytes).sum::<usize>();
        self.requests.clear();
        self.recent = None;
        self.last_owned = None;
        font_value(system, &mut self.handles, &mut self.faces, first)
    }

    pub(super) fn cached(&self, slot: u64) -> bool {
        self.drawings.get(slot).is_some()
    }

    pub(super) fn layout(
        &mut self,
        text: &str,
        style: &V,
        constraints: &V,
        owned: bool,
    ) -> Result<V, Error> {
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
        let direction = constraints.field("direction")?;
        let (name, []) = direction.case()? else {
            return Err(Error::InvalidInput);
        };
        let request = LayoutKey {
            text: text.into(),
            faces: faces.into_boxed_slice(),
            direction: name.into(),
            size: size.to_bits(),
            height: height.to_bits(),
            width: width.map(f32::to_bits),
            wrap,
            color,
        };
        if owned
            && let Some((last, value)) = &self.last_owned
            && last == &request
        {
            return Ok(value.clone());
        }
        let existing = if owned {
            None
        } else {
            self.requests.get(&request).copied()
        };
        if let Some((id, value)) = &self.recent
            && Some(*id) == existing
        {
            return Ok(value.clone());
        }
        if !owned && existing.is_none() && self.layouts.len() >= 65536 {
            return Err(Error::LimitExceeded);
        }
        let system = self
            .system
            .get_or_insert_with(|| Box::new(FontSystem::new()));
        if system.db().faces().next().is_none() {
            return Err(Error::Unsupported);
        }
        let source = Input::new(text, direction)?;
        let mut buffer = Buffer::new(system, Metrics::new(size, height));
        {
            let spans = source.styles(system, &request.faces)?;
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
        }
        // Rich text shaping omits the last empty paragraph. Give it a real
        // shaped line, with the same metrics and offsets as interior lines.
        if source.shaped.ends_with('\n') && buffer.lines.len() < source.starts.len() {
            buffer.lines.push(BufferLine::new(
                "",
                LineEnding::None,
                AttrsList::new(&Attrs::new()),
                Shaping::Advanced,
            ));
            buffer.shape_until_scroll(system, false);
        }
        let mut snapshot = Snapshot::default();
        for run in buffer.layout_runs() {
            snapshot.row(&run, &source, |face| {
                font_value(system, &mut self.handles, &mut self.faces, face)
            })?;
        }
        if owned {
            let physical = std::mem::take(&mut snapshot.physical).into_boxed_slice();
            let endpoint = self.seal(id(), (physical, color))?;
            let value = snapshot.value(endpoint);
            self.last_owned = (text.len() <= 256).then(|| (request, value.clone()));
            return Ok(value);
        }
        let key = if let Some(key) = existing {
            key
        } else {
            let physical = std::mem::take(&mut snapshot.physical).into_boxed_slice();
            let bytes = std::mem::size_of_val(&*physical) + request.bytes();
            if self.retained + bytes > RASTER_BYTES {
                return Err(Error::LimitExceeded);
            }
            self.retained += bytes;
            let key = id();
            self.layouts.insert(key, (physical, color));
            self.requests.insert(request, key);
            key
        };
        let value = snapshot.value(V::UInt(key.into()));
        // Avoid holding a second deep copy of large query results.
        if text.len() <= 256 {
            self.recent = Some((key, value.clone()));
        }
        Ok(value)
    }

    pub(super) fn draw(
        &mut self,
        frame: &mut FrameText<'_>,
        handle: &V,
        at: Point,
        target: &mut Pixmap,
        transform: Transform,
        clip: Option<&Mask>,
    ) -> Result<(), Error> {
        let key = drawing::key(handle)?;
        if !frame.bitmaps.contains_key(&key) {
            // All warm IDs named by this frame stay pinned until submission
            // finishes. A cold drawing can always be used directly, even if
            // it does not fit in the cache alongside the pinned set.
            let resident = self.drawings.get(key).or_else(|| self.layouts.get(&key));
            let restored = if resident.is_none() {
                let (first, _) = frame.layouts.get(&key).ok_or(Error::InvalidInput)?;
                Some(self.restore(first, key)?)
            } else {
                None
            };
            let (glyphs, color) = resident.or(restored.as_ref()).ok_or(Error::WrongOwner)?;
            let system = self.system.as_deref_mut().ok_or(Error::WrongOwner)?;
            let bitmap = Snapshot::rasterize(glyphs, system, *color, |size| {
                frame.reserve(size, RASTER_BYTES - self.retained)
            })?;
            if let Some(drawing) = restored {
                self.drawings
                    .admit(key, drawing, &mut frame.eviction_cursor, |slot| {
                        frame.layouts.contains_key(&slot)
                    });
            }
            frame.bitmaps.insert(key, bitmap);
        }
        let layout = &frame.bitmaps[&key];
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
        let (_, uses) = frame.layouts.get_mut(&key).ok_or(Error::InvalidInput)?;
        *uses -= 1;
        if *uses == 0 {
            frame.bytes -= layout.pixels.data().len();
            frame.bitmaps.remove(&key);
        }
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
