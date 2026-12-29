//! Indexed triangles with interpolated straight vertex colors and normalized
//! texture coordinates. Both the texture and target store premultiplied RGBA.
use super::{
    Error, InvalidInput, LimitExceeded, Mask, Pixmap, Point, Transform, V, Value, image::Images,
    point, rgba,
};

struct Vertex {
    p: Point,
    uv: Point,
    color: [u8; 4],
}

pub(super) fn draw(
    mesh: &V,
    images: &Images,
    target: &mut Pixmap,
    transform: Transform,
    clip: Option<&Mask>,
    work: &mut usize,
) -> Result<(), Error> {
    let texture = mesh
        .field("texture")?
        .option()?
        .map(|image| images.get(image))
        .transpose()?;
    let input = mesh.field("vertices")?.list()?;
    let indices = mesh.field("indices")?.list()?;
    if input.len() > 262144 || indices.len() > 786432 {
        return Err(LimitExceeded);
    }
    if !indices.len().is_multiple_of(3) {
        return Err(InvalidInput);
    }
    let mut vertices = Vec::with_capacity(input.len());
    for value in input {
        let mut p = point(value.field("at")?)?;
        transform.map_point(&mut p);
        let uv = point(value.field("uv")?)?;
        if !p.x.is_finite()
            || !p.y.is_finite()
            || !(0.0..=1.0).contains(&uv.x)
            || !(0.0..=1.0).contains(&uv.y)
        {
            return Err(InvalidInput);
        }
        vertices.push(Vertex {
            p,
            uv,
            color: rgba(value.field("color")?)?,
        });
    }
    let get = |i: &V| {
        vertices
            .get(usize::try_from(i.uint()?).map_err(|_| InvalidInput)?)
            .ok_or(InvalidInput)
    };
    for tri in indices.chunks_exact(3) {
        triangle(
            [get(&tri[0])?, get(&tri[1])?, get(&tri[2])?],
            texture,
            target,
            clip,
            work,
        )?;
    }
    Ok(())
}

fn cross(a: Point, b: Point, p: Point) -> f32 {
    (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)
}

fn triangle(
    mut vertices: [&Vertex; 3],
    texture: Option<&Pixmap>,
    target: &mut Pixmap,
    clip: Option<&Mask>,
    work: &mut usize,
) -> Result<(), Error> {
    let [a, b, c] = vertices;
    let area = cross(a.p, b.p, c.p);
    if !area.is_finite() {
        return Err(InvalidInput);
    }
    if area == 0. {
        return Ok(());
    }
    if area < 0. {
        vertices.swap(1, 2);
    }
    let [a, b, c] = vertices;
    let (w, h) = (target.width(), target.height());
    let x0 = (a.p.x.min(b.p.x).min(c.p.x).floor() as u32).min(w);
    let x1 = (a.p.x.max(b.p.x).max(c.p.x).ceil() as u32).min(w);
    let y0 = (a.p.y.min(b.p.y).min(c.p.y).floor() as u32).min(h);
    let y1 = (a.p.y.max(b.p.y).max(c.p.y).ceil() as u32).min(h);
    *work = work
        .checked_sub((x1 - x0) as usize * (y1 - y0) as usize)
        .ok_or(LimitExceeded)?;
    // Top-left fill rule assigns shared edges to exactly one triangle.
    let covers = |a: Point, b: Point, v: f32| {
        v > 0. || (v == 0. && (b.y < a.y || (b.y == a.y && b.x > a.x)))
    };
    for y in y0..y1 {
        for x in x0..x1 {
            let p = Point::from_xy(x as f32 + 0.5, y as f32 + 0.5);
            let (u, v, s) = (cross(b.p, c.p, p), cross(c.p, a.p, p), cross(a.p, b.p, p));
            if !covers(b.p, c.p, u) || !covers(c.p, a.p, v) || !covers(a.p, b.p, s) {
                continue;
            }
            let interpolate = |a: f32, b: f32, c: f32| (a * u + b * v + c * s) / area.abs();
            let tint = |i: usize| {
                interpolate(a.color[i] as f32, b.color[i] as f32, c.color[i] as f32) / 255.
            };
            let sample = if let Some(tex) = texture {
                let tx = ((interpolate(a.uv.x, b.uv.x, c.uv.x) * tex.width() as f32) as u32)
                    .min(tex.width() - 1);
                let ty = ((interpolate(a.uv.y, b.uv.y, c.uv.y) * tex.height() as f32) as u32)
                    .min(tex.height() - 1);
                let start = (ty * tex.width() + tx) as usize * 4;
                &tex.data()[start..start + 4]
            } else {
                &[255u8; 4][..]
            };
            let i = (y * w + x) as usize;
            let opacity = tint(3) * clip.map_or(1., |mask| mask.data()[i] as f32 / 255.);
            let alpha = opacity * sample[3] as f32;
            let dest = &mut target.data_mut()[i * 4..i * 4 + 4];
            for ch in 0..4 {
                let src = if ch == 3 {
                    alpha
                } else {
                    tint(ch) * sample[ch] as f32 * opacity
                };
                dest[ch] = (src + dest[ch] as f32 * (1. - alpha / 255.)).round() as u8;
            }
        }
    }
    Ok(())
}
