//! CPU renderer shared by all windows of one app. A submitted frame owns its
//! pixels and never borrows mutable image data or the application's font cache.
use super::{Error, Operation, V, Value, id, record, text};
use Error::{InvalidInput, LimitExceeded};
use tiny_skia::{
    BlendMode, Color, FillRule, FilterQuality, Mask, Paint, Path, PathBuilder, Pixmap, PixmapPaint,
    Point, Rect, Stroke, Transform,
};

mod image;
mod mesh;

const MAX_PIXELS: u64 = 16_777_216;
const FRAME_BYTES: usize = 192 << 20;

#[derive(Default)]
pub(super) struct Resources {
    images: image::Images,
    pub(super) text: text::Fonts,
}

fn dimensions(size: &V) -> Result<(u32, u32), Error> {
    let w = size.field("width")?.uint()?;
    let h = size.field("height")?.uint()?;
    if w == 0 || h == 0 {
        return Err(InvalidInput);
    }
    if w > 16384 || h > 16384 || w * h > MAX_PIXELS {
        return Err(LimitExceeded);
    }
    Ok((w as u32, h as u32))
}

pub(super) fn rgba(color: &V) -> Result<[u8; 4], Error> {
    let channel = |name| u8::try_from(color.field(name)?.uint()?).map_err(|_| InvalidInput);
    Ok([channel("r")?, channel("g")?, channel("b")?, channel("a")?])
}

fn paint(color: &V) -> Result<Paint<'static>, Error> {
    let [r, g, b, a] = rgba(color)?;
    let mut paint = Paint::default();
    paint.set_color(Color::from_rgba8(r, g, b, a));
    Ok(paint)
}

fn point(value: &V) -> Result<Point, Error> {
    Ok(Point::from_xy(
        value.field("x")?.number()?,
        value.field("y")?.number()?,
    ))
}

fn rect(value: &V) -> Result<Rect, Error> {
    let p = point(value.field("origin")?)?;
    let size = value.field("size")?;
    Rect::from_xywh(
        p.x,
        p.y,
        size.field("width")?.number()?,
        size.field("height")?.number()?,
    )
    .ok_or(InvalidInput)
}

fn path(value: &V) -> Result<Path, Error> {
    let segments = value.list()?;
    if segments.len() > 65536 {
        return Err(LimitExceeded);
    }
    let mut builder = PathBuilder::new();
    let mut started = false;
    for segment in segments {
        match segment.case()? {
            ("Move", [p]) => {
                let p = point(p)?;
                builder.move_to(p.x, p.y);
                started = true;
            }
            ("Line", [p]) if started => {
                let p = point(p)?;
                builder.line_to(p.x, p.y);
            }
            ("Quad", [a, b]) if started => {
                let (a, b) = (point(a)?, point(b)?);
                builder.quad_to(a.x, a.y, b.x, b.y);
            }
            ("Cubic", [a, b, c]) if started => {
                let (a, b, c) = (point(a)?, point(b)?, point(c)?);
                builder.cubic_to(a.x, a.y, b.x, b.y, c.x, c.y);
            }
            ("Close", []) if started => builder.close(),
            _ => return Err(InvalidInput),
        }
    }
    builder.finish().ok_or(InvalidInput)
}

enum State {
    Transform(Transform),
    Clip(Option<Mask>),
    Layer(Pixmap, PixmapPaint),
}

struct Canvas<'a> {
    text: text::FrameText<'a>,
    target: Pixmap,
    transform: Transform,
    clip: Option<Mask>,
    stack: Vec<State>,
    available: usize,
    work: usize,
}

impl Canvas<'_> {
    fn reserve(&mut self, bytes: usize) -> Result<(), Error> {
        self.available = self.available.checked_sub(bytes).ok_or(LimitExceeded)?;
        Ok(())
    }

    fn op(&mut self, op: &V, resources: &mut Resources) -> Result<(), Error> {
        if self.stack.len() >= 256 && op.case()?.0 != "Pop" {
            return Err(LimitExceeded);
        }
        let t = self.transform;
        let (w, h) = (self.target.width(), self.target.height());
        let clip = self.clip.as_ref();
        match op.case()? {
            ("Clear", [color]) => {
                let mut brush = paint(color)?;
                brush.blend_mode = BlendMode::Source;
                let bounds = Rect::from_xywh(0., 0., w as f32, h as f32).ok_or(InvalidInput)?;
                self.target
                    .fill_rect(bounds, &brush, Transform::identity(), clip);
            }
            ("FillRect", [area, brush]) => {
                self.target
                    .fill_rect(rect(area)?, &paint(brush.field("color")?)?, t, clip)
            }
            ("FillPath", [segments, brush]) => self.target.fill_path(
                &path(segments)?,
                &paint(brush.field("color")?)?,
                FillRule::Winding,
                t,
                clip,
            ),
            ("StrokePath", [segments, style]) => {
                let width = style.field("width")?.number()?;
                if width <= 0. {
                    return Err(InvalidInput);
                }
                self.target.stroke_path(
                    &path(segments)?,
                    &paint(style.field("paint")?.field("color")?)?,
                    &Stroke {
                        width,
                        ..Default::default()
                    },
                    t,
                    clip,
                );
            }
            ("DrawImage", [image, source, destination]) => {
                let image = resources.images.get(image)?;
                let (x, y, sw, sh) = image::pixel_rect(source, image)?;
                let dest = rect(destination)?;
                let transform = t
                    .pre_translate(dest.x(), dest.y())
                    .pre_scale(dest.width() / sw as f32, dest.height() / sh as f32);
                if !transform.is_finite() {
                    return Err(InvalidInput);
                }
                let cropped;
                let image = if (sw, sh) == (image.width(), image.height()) {
                    image
                } else {
                    cropped = image
                        .clone_rect(
                            tiny_skia::IntRect::from_xywh(x as i32, y as i32, sw, sh)
                                .ok_or(InvalidInput)?,
                        )
                        .ok_or(InvalidInput)?;
                    &cropped
                };
                self.target.draw_pixmap(
                    0,
                    0,
                    image.as_ref(),
                    &PixmapPaint {
                        quality: FilterQuality::Bilinear,
                        ..Default::default()
                    },
                    transform,
                    clip,
                );
            }
            ("DrawMesh", [mesh]) => mesh::draw(
                mesh,
                &resources.images,
                &mut self.target,
                t,
                clip,
                &mut self.work,
            )?,
            ("DrawText", [layout, at]) => {
                let p = point(at)?;
                resources
                    .text
                    .draw(&mut self.text, layout, p, &mut self.target, t, clip)?;
            }
            ("PushTransform", [matrix]) => {
                let n = |field| matrix.field(field)?.number();
                let transform = t.pre_concat(Transform::from_row(
                    n("a")?,
                    n("b")?,
                    n("c")?,
                    n("d")?,
                    n("tx")?,
                    n("ty")?,
                ));
                if !transform.is_finite() {
                    return Err(InvalidInput);
                }
                self.stack.push(State::Transform(t));
                self.transform = transform;
            }
            ("PushClip", [segments]) => {
                self.reserve(w as usize * h as usize)?;
                let path = path(segments)?;
                let mut mask = if let Some(prior) = &self.clip {
                    prior.clone()
                } else {
                    Mask::new(w, h).ok_or(LimitExceeded)?
                };
                if self.clip.is_some() {
                    mask.intersect_path(&path, FillRule::Winding, true, t);
                } else {
                    mask.fill_path(&path, FillRule::Winding, true, t);
                }
                self.stack.push(State::Clip(self.clip.replace(mask)));
            }
            ("PushLayer", [layer]) => {
                let opacity = layer.field("opacity")?.number()?;
                if !(0.0..=1.0).contains(&opacity) {
                    return Err(InvalidInput);
                }
                let blend_mode = match layer.field("blend")?.case()? {
                    ("SourceOver", []) => BlendMode::SourceOver,
                    ("Multiply", []) => BlendMode::Multiply,
                    ("Screen", []) => BlendMode::Screen,
                    _ => return Err(InvalidInput),
                };
                self.reserve(self.target.data().len())?;
                let layer = Pixmap::new(w, h).ok_or(LimitExceeded)?;
                self.stack.push(State::Layer(
                    std::mem::replace(&mut self.target, layer),
                    PixmapPaint {
                        opacity,
                        blend_mode,
                        ..Default::default()
                    },
                ));
            }
            ("Pop", []) => match self.stack.pop().ok_or(InvalidInput)? {
                State::Transform(old) => self.transform = old,
                State::Clip(old) => {
                    self.clip = old;
                    self.available += w as usize * h as usize;
                }
                State::Layer(mut parent, paint) => {
                    parent.draw_pixmap(
                        0,
                        0,
                        self.target.as_ref(),
                        &paint,
                        Transform::identity(),
                        None,
                    );
                    self.target = parent;
                    self.available += self.target.data().len();
                }
            },
            _ => return Err(InvalidInput),
        }
        Ok(())
    }
}

impl Resources {
    pub(super) fn call(
        &mut self,
        op: Operation,
        args: &[V],
        owned_layout: bool,
    ) -> Result<V, Error> {
        match (op, args) {
            (Operation::CreateImage, [_, data]) => self.images.create(data),
            (Operation::UpdateImage, [image, region, data]) => {
                self.images.update(image, region, data)
            }
            (Operation::CloseImage, [image]) => self.images.close(image),
            (Operation::Fonts, [_]) => self.text.fonts(),
            (Operation::LoadFont, [_, data]) => self.text.load(data),
            (Operation::LayoutText, [_, text, style, constraints]) => {
                self.text
                    .layout(text.text()?, style, constraints, owned_layout)
            }
            _ => Err(InvalidInput),
        }
    }

    pub(super) fn present(
        &mut self,
        frame: &V,
        size: (u32, u32),
        scale: f32,
    ) -> Result<Vec<u32>, Error> {
        let (w, h) = size;
        let logical = frame.field("size")?;
        let width = logical.field("width")?.number()?;
        let height = logical.field("height")?.number()?;
        if width <= 0. || height <= 0. || !scale.is_finite() || scale <= 0. {
            return Err(InvalidInput);
        }
        if w == 0
            || h == 0
            || (width * scale).round() != w as f32
            || (height * scale).round() != h as f32
        {
            return Err(Error::SurfaceLost);
        }
        let ops = frame.field("ops")?.list()?;
        if w > 16384 || h > 16384 || w as u64 * h as u64 > MAX_PIXELS || ops.len() > 65536 {
            return Err(LimitExceeded);
        }
        let target = Pixmap::new(w, h).ok_or(LimitExceeded)?;
        // Staging is private. No window or previous buffer is touched unless
        // every command, handle, stack operation and allocation succeeds.
        let mut text = text::FrameText::default();
        for op in ops {
            if let V::Variant { name, fields } = op
                && name == "DrawText"
            {
                text.track(fields.first().ok_or(InvalidInput)?)?;
            }
        }
        let mut canvas = Canvas {
            text,
            available: FRAME_BYTES - target.data().len(),
            target,
            clip: None,
            stack: Vec::new(),
            transform: Transform::from_scale(scale, scale),
            work: 256 << 20,
        };
        for op in ops {
            canvas.op(op, self)?;
        }
        if !canvas.stack.is_empty() {
            return Err(InvalidInput);
        }
        Ok(canvas
            .target
            .data()
            .chunks_exact(4)
            .map(|p| u32::from_be_bytes([0, p[0], p[1], p[2]]))
            .collect())
    }
}

#[cfg(test)]
mod tests;
