use super::super::{point, rect, size, variant};
use super::{Error, FontSystem, Input, Pixmap, V, fontdb, record};
use cosmic_text::{Color, LayoutRun, PhysicalGlyph, SwashCache};
use std::collections::BTreeMap;

pub(super) struct Bitmap {
    pub(super) left: i32,
    pub(super) top: i32,
    pub(super) pixels: Pixmap,
}

#[derive(Default)]
pub(super) struct Snapshot {
    width: f32,
    height: f32,
    glyphs: Vec<V>,
    rows: Vec<V>,
    spans: Vec<V>,
    // The two sides of a logical boundary may land on different lines
    // or opposite sides of a bidirectional run.
    carets: BTreeMap<usize, [Option<(f32, f32, f32)>; 2]>,
    pub(super) physical: Vec<PhysicalGlyph>,
}

fn range(start: usize, end: usize) -> V {
    record([
        ("start", V::UInt(start as u128)),
        ("end", V::UInt(end as u128)),
        ("include_start", V::Bool(true)),
        ("include_end", V::Bool(false)),
    ])
}

impl Snapshot {
    pub(super) fn row(
        &mut self,
        run: &LayoutRun<'_>,
        source: &Input<'_>,
        mut font: impl FnMut(fontdb::ID) -> Result<V, Error>,
    ) -> Result<(), Error> {
        if !run.line_w.is_finite()
            || !run.line_y.is_finite()
            || run.line_top + run.line_height > 65536.
            || run.line_w > 65536.
            || self.glyphs.len() + run.glyphs.len() > 16384
            || self.rows.len() >= 4096
        {
            return Err(Error::LimitExceeded);
        }
        let base = *source.starts.get(run.line_i).ok_or(Error::InvalidInput)?;
        let (mut first, mut last) = (usize::MAX, base);
        let mut left = f32::INFINITY;
        let mut clusters = BTreeMap::<(usize, usize), (f32, f32, bool)>::new();
        for glyph in run.glyphs {
            if glyph.end <= source.prefix {
                continue;
            }
            let start = base + glyph.start.saturating_sub(source.prefix);
            let end = base + glyph.end - source.prefix;
            source.original.get(start..end).ok_or(Error::InvalidInput)?;
            let x = glyph.x + glyph.x_offset * glyph.font_size;
            let y = run.line_y + glyph.y - glyph.y_offset * glyph.font_size;
            if !x.is_finite() || !y.is_finite() || x.abs() > 131072. || y.abs() > 131072. {
                return Err(Error::LimitExceeded);
            }
            self.glyphs.push(record([
                ("font", font(glyph.font_id)?),
                ("id", V::UInt(glyph.glyph_id.into())),
                ("cluster", range(start, end)),
                ("at", point(x, y)),
                ("advance", point(glyph.w, 0.)),
            ]));
            self.physical.push(glyph.physical((0., run.line_y), 1.));
            first = first.min(start);
            last = last.max(end);
            left = left.min(glyph.x);
            // Multiple glyphs can represent one grapheme (e.g. combining
            // marks). Only outer grapheme edges are legal cursor stops.
            let a = source
                .boundaries
                .partition_point(|&p| p <= start)
                .saturating_sub(1);
            let b = source.boundaries.partition_point(|&p| p < end);
            let cluster = clusters.entry((a, b)).or_insert((
                glyph.x,
                glyph.x + glyph.w,
                glyph.level.is_rtl(),
            ));
            cluster.0 = cluster.0.min(glyph.x);
            cluster.1 = cluster.1.max(glyph.x + glyph.w);
        }
        if first == usize::MAX {
            first = base;
            left = 0.;
            let caret = Some((left, run.line_top, run.line_height));
            self.carets.insert(base, [caret, caret]);
        }
        self.width = self.width.max(left + run.line_w);
        self.height = self.height.max(run.line_top + run.line_height);
        self.rows.push(record([
            ("range", range(first, last)),
            (
                "bounds",
                rect(left, run.line_top, run.line_w, run.line_height),
            ),
            ("baseline", V::Float(run.line_y.into())),
        ]));
        let mut visual = Vec::new();
        for ((a, b), (left, right, rtl)) in clusters {
            if a >= b {
                continue;
            }
            // Use the shaper's cluster advances. Ligatures contain multiple
            // caret intervals in a single cluster, ordered by embedding level.
            let step = (right - left) / (b - a) as f32;
            for i in a..b {
                let start = source.boundaries[i];
                let end = source.boundaries[i + 1];
                let x = if rtl {
                    right - step * (i - a + 1) as f32
                } else {
                    left + step * (i - a) as f32
                };
                let (leading, trailing) = if rtl { (x + step, x) } else { (x, x + step) };
                self.carets.entry(start).or_default()[1] =
                    Some((leading, run.line_top, run.line_height));
                self.carets.entry(end).or_default()[0] =
                    Some((trailing, run.line_top, run.line_height));
                visual.push((
                    x,
                    record([
                        ("range", range(start, end)),
                        ("bounds", rect(x, run.line_top, step, run.line_height)),
                    ]),
                ));
            }
        }
        visual.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.spans.extend(visual.into_iter().map(|(_, span)| span));
        Ok(())
    }

    pub(super) fn value(self, key: u64) -> V {
        let mut carets = Vec::with_capacity(2 * self.carets.len());
        for (offset, sides) in self.carets {
            for (i, name) in ["Upstream", "Downstream"].into_iter().enumerate() {
                if let Some((x, y, height)) = sides[i].or(sides[1 - i]) {
                    let pos = record([
                        ("offset", V::UInt(offset as u128)),
                        ("affinity", variant(name, vec![])),
                    ]);
                    carets.push(record([("pos", pos), ("bounds", rect(x, y, 1., height))]));
                }
            }
        }
        record([
            ("endpoint", V::UInt(key.into())),
            ("extent", size(self.width, self.height)),
            ("rows", V::List(self.rows)),
            ("runs", V::List(self.glyphs)),
            ("carets", V::List(carets)),
            ("spans", V::List(self.spans)),
        ])
    }

    pub(super) fn rasterize(
        physical: &[PhysicalGlyph],
        system: &mut FontSystem,
        rgba: [u8; 4],
        reserve: impl FnOnce(usize) -> Result<(), Error>,
    ) -> Result<Bitmap, Error> {
        let mut cache = SwashCache::new();
        let (mut left, mut top, mut right, mut bottom) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        let mut scratch = 0;
        let mut work = 0u64;
        for glyph in physical {
            let fresh = !cache.image_cache.contains_key(&glyph.cache_key);
            let Some(image) = cache.get_image(system, glyph.cache_key) else {
                continue;
            };
            let p = image.placement;
            if fresh {
                scratch += image.data.len();
            }
            work += u64::from(p.width) * u64::from(p.height);
            if scratch > 32 << 20 || work > 128 << 20 {
                return Err(Error::LimitExceeded);
            }
            if p.width == 0 || p.height == 0 {
                continue;
            }
            let x = glyph.x + p.left;
            let y = glyph.y - p.top;
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + p.width as i32);
            bottom = bottom.max(y + p.height as i32);
        }
        if left == i32::MAX {
            (left, top, right, bottom) = (0, 0, 1, 1);
        }
        let w = (right - left) as u32;
        let h = (bottom - top) as u32;
        if w > 16384 || h > 16384 {
            return Err(Error::LimitExceeded);
        }
        reserve(w as usize * h as usize * 4)?;
        let mut pixels = Pixmap::new(w, h).ok_or(Error::LimitExceeded)?;
        let base = Color::rgb(rgba[0], rgba[1], rgba[2]);
        for glyph in physical {
            cache.with_pixels(system, glyph.cache_key, base, |x, y, color| {
                let alpha = u32::from(color.a()) * u32::from(rgba[3]) / 255;
                if alpha == 0 {
                    return;
                }
                let at =
                    ((glyph.y + y - top) as usize * w as usize + (glyph.x + x - left) as usize) * 4;
                let pixel = &mut pixels.data_mut()[at..at + 4];
                for (dst, src) in pixel.iter_mut().zip([color.r(), color.g(), color.b(), 255]) {
                    *dst = ((u32::from(src) * alpha + u32::from(*dst) * (255 - alpha) + 127) / 255)
                        as u8;
                }
            });
        }
        Ok(Bitmap { left, top, pixels })
    }
}
