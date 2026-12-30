use super::super::{empty, option, point, record, rect, size, variant};
use super::{Error, Operation, Resources, V, Value};

fn color(r: u8, g: u8, b: u8) -> V {
    record([
        ("r", V::UInt(r.into())),
        ("g", V::UInt(g.into())),
        ("b", V::UInt(b.into())),
        ("a", V::UInt(255)),
    ])
}

fn frame(w: u32, h: u32, ops: Vec<V>) -> V {
    record([("size", size(w as f32, h as f32)), ("ops", V::List(ops))])
}

#[test]
fn submitted_pixels_survive_cropped_image_updates_and_close() -> Result<(), Error> {
    let mut app = Resources::default();
    let one = record([("width", V::UInt(1)), ("height", V::UInt(1))]);
    let region = record([("x", V::UInt(1)), ("y", V::UInt(0)), ("size", one.clone())]);
    let data = record([
        (
            "size",
            record([("width", V::UInt(2)), ("height", V::UInt(1))]),
        ),
        ("rgba", V::Bytes(vec![0, 255, 0, 255, 255, 0, 0, 255])),
    ]);
    let image = app.call(Operation::CreateImage, &[V::Unit, data], false)?;
    let draw = frame(
        2,
        2,
        vec![variant(
            "DrawImage",
            vec![image.clone(), region.clone(), rect(0., 0., 2., 2.)],
        )],
    );
    let submitted = app.present(&draw, (2, 2), 1.)?;
    let update = record([("size", one), ("rgba", V::Bytes(vec![0, 0, 255, 255]))]);
    app.call(
        Operation::UpdateImage,
        &[image.clone(), region, update],
        false,
    )?;
    let next = app.present(&draw, (2, 2), 1.)?;
    app.call(Operation::CloseImage, std::slice::from_ref(&image), false)?;
    app.call(Operation::CloseImage, &[image], false)?;
    assert_eq!(submitted, vec![0xff0000; 4]);
    assert_eq!(next, vec![0x0000ff; 4]);
    assert_eq!(app.present(&draw, (2, 2), 1.), Err(Error::Closed));
    Ok(())
}

#[test]
fn mesh_respects_path_clip_transform_and_layer() -> Result<(), Error> {
    let mut app = Resources::default();
    let segment = |op, x, y| variant(op, vec![point(x, y)]);
    let clip = V::List(vec![
        segment("Move", 0., 0.),
        segment("Line", 8., 0.),
        segment("Line", 0., 8.),
        empty("Close"),
    ]);
    let vertex = |x, y| {
        record([
            ("at", point(x, y)),
            ("uv", point(0., 0.)),
            ("color", color(255, 0, 0)),
        ])
    };
    let triangle = record([
        (
            "vertices",
            V::List(vec![vertex(0., 0.), vertex(20., 0.), vertex(0., 20.)]),
        ),
        ("indices", V::List(vec![V::UInt(0), V::UInt(1), V::UInt(2)])),
        ("texture", option(None)),
    ]);
    let transform = record([
        ("a", V::Float(1.)),
        ("b", V::Float(0.)),
        ("c", V::Float(0.)),
        ("d", V::Float(1.)),
        ("tx", V::Float(1.)),
        ("ty", V::Float(1.)),
    ]);
    let layer = record([("opacity", V::Float(0.5)), ("blend", empty("SourceOver"))]);
    let content = frame(
        10,
        10,
        vec![
            variant("Clear", vec![color(0, 0, 0)]),
            variant("PushTransform", vec![transform]),
            variant("PushClip", vec![clip]),
            variant("PushLayer", vec![layer]),
            variant("DrawMesh", vec![triangle]),
            empty("Pop"),
            empty("Pop"),
            empty("Pop"),
        ],
    );
    let result = app.present(&content, (10, 10), 1.)?;
    assert!(matches!(result[22], 0x800000 | 0x7f0000));
    assert_eq!(result[0], 0);
    assert_eq!(result[77], 0);
    Ok(())
}

#[test]
fn mixed_direction_layout_retains_utf8_carets_and_draws_snapshot() -> Result<(), Error> {
    let mut app = Resources::default();
    let fonts = app.call(Operation::Fonts, &[V::Unit], false)?;
    let Some(font) = fonts.list()?.first() else {
        return Ok(());
    };
    let style = record([
        ("fonts", V::List(vec![font.clone()])),
        ("size", V::Float(14.)),
        ("color", color(255, 255, 255)),
        ("line_height", option(Some(V::Float(20.)))),
    ]);
    let constraints = record([
        ("width", option(Some(V::Float(220.)))),
        ("wrap", V::Bool(true)),
        ("direction", empty("Rtl")),
    ]);
    let text = "a\u{301} 中文 👩‍💻\nabc אבג";
    let mut request = [V::Unit, V::String(text.into()), style, constraints];
    let layout = app.call(Operation::LayoutText, &request, false)?;
    assert_eq!(
        layout.endpoint()?,
        app.call(Operation::LayoutText, &request, false)?
            .endpoint()?
    );
    assert_eq!(layout.field("rows")?.list()?.len(), 2);
    let stops = layout
        .field("carets")?
        .list()?
        .iter()
        .map(|v| v.field("pos")?.field("offset")?.uint())
        .collect::<Result<std::collections::BTreeSet<_>, Error>>()?;
    let expected = [0, 3, 4, 7, 10, 11, 22, 23, 24, 25, 26, 27, 29, 31, 33]
        .into_iter()
        .collect();
    assert_eq!(stops, expected);
    let content = frame(
        240,
        60,
        vec![variant(
            "DrawText",
            vec![
                record([("endpoint", layout.field("endpoint")?.clone())]),
                point(0., 0.),
            ],
        )],
    );
    let first = app.present(&content, (240, 60), 1.)?;
    assert!(first.iter().any(|&p| p != 0));
    // A pending frame only needs the endpoint, even after later layouts.
    request[1] = V::String("new text".into());
    app.call(Operation::LayoutText, &request, false)?;
    assert_eq!(first, app.present(&content, (240, 60), 1.)?);
    // An owned endpoint in a saved frame still has the same pixels
    // after unrelated text has replaced every warm drawing.
    let old = app.text.layout(text, &request[2], &request[3], true)?;
    let saved = frame(240, 60, vec![variant("DrawText", vec![old, point(0., 0.)])]);
    for i in 0..256 {
        app.text
            .layout(&i.to_string(), &request[2], &request[3], true)?;
    }
    assert_eq!(first, app.present(&saved, (240, 60), 1.)?);
    Ok(())
}

#[test]
fn malformed_frame_cannot_be_submitted() {
    let mut app = Resources::default();
    let underflow = frame(1, 1, vec![empty("Pop")]);
    assert_eq!(
        app.present(&underflow, (1, 1), 1.),
        Err(Error::InvalidInput)
    );
    let mesh = record([
        ("vertices", V::List(vec![])),
        ("indices", V::List(vec![V::UInt(0); 3])),
        ("texture", option(None)),
    ]);
    let bad = frame(1, 1, vec![variant("DrawMesh", vec![mesh])]);
    assert_eq!(app.present(&bad, (1, 1), 1.), Err(Error::InvalidInput));
    assert_eq!(app.present(&bad, (2, 2), 1.), Err(Error::SurfaceLost));
}
