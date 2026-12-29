module std.ui;

public type Color = { r: u8, g: u8, b: u8, a: u8 };
public type Paint = { color: Color };
public alias Path = Array<Segment>;
public enum Segment { Move(Point), Line(Point), Quad(Point, Point), Cubic(Point, Point, Point), Close, }
public type Stroke = { paint: Paint, width: f32 };
public type Transform = { a: f32, b: f32, c: f32, d: f32, tx: f32, ty: f32 };
public enum Blend { SourceOver, Multiply, Screen, }
public type Layer = { opacity: f32, blend: Blend };
public type Vertex = { at: Point, uv: Point, color: Color };
public type Mesh = { vertices: Array<Vertex>, indices: Array<u32>, texture: Option<Image> };

type ImageEndpoint;
public type Image = { private endpoint: ImageEndpoint };
public type ImageData = { size: PixelSize, rgba: bytes };
public type PixelRect = { x: u32, y: u32, size: PixelSize };

public type Frame = { size: Size, ops: Array<DrawOp> };
public enum DrawOp {
    Clear(Color), FillRect(Rect, Paint), FillPath(Path, Paint), StrokePath(Path, Stroke),
    DrawImage(Image, PixelRect, Rect), DrawMesh(Mesh), DrawText(TextLayout, Point),
    PushClip(Path), PushTransform(Transform), PushLayer(Layer), Pop,
}

impl Color {
    public flow white() -> Color ![] {
        return Color { r= 255, g= 255, b= 255, a= 255 };
    }

    public flow blue() -> Color ![] {
        return Color { r= 0, g= 0, b= 255, a= 255 };
    }
}

impl Paint {
    public flow solid(color: Color) -> Paint ![] {
        return Paint { color= color };
    }
}

impl Frame {
    public flow new(size: Size) -> Frame ![] {
        return Frame { size= size, ops= [] };
    }

    public flow clear(var self, color: Color) -> unit ![] {
        self.ops = self.ops.push(DrawOp::Clear(color));
    }

    public flow fill_rect(var self, rect: Rect, paint: Paint) -> unit ![] {
        self.ops = self.ops.push(DrawOp::FillRect(rect, paint));
    }

    public flow fill_path(var self, path: Path, paint: Paint) -> unit ![] {
        self.ops = self.ops.push(DrawOp::FillPath(path, paint));
    }

    public flow stroke_path(var self, path: Path, style: Stroke) -> unit ![] {
        self.ops = self.ops.push(DrawOp::StrokePath(path, style));
    }

    public flow draw_image(var self, image: Image, src: PixelRect, dst: Rect) -> unit ![] {
        self.ops = self.ops.push(DrawOp::DrawImage(image, src, dst));
    }

    public flow draw_mesh(var self, mesh: Mesh) -> unit ![] {
        self.ops = self.ops.push(DrawOp::DrawMesh(mesh));
    }

    public flow draw_text(var self, layout: TextLayout, at: Point) -> unit ![] {
        self.ops = self.ops.push(DrawOp::DrawText(layout, at));
    }

    public flow push_clip(var self, path: Path) -> unit ![] {
        self.ops = self.ops.push(DrawOp::PushClip(path));
    }

    public flow push_transform(var self, matrix: Transform) -> unit ![] {
        self.ops = self.ops.push(DrawOp::PushTransform(matrix));
    }

    public flow push_layer(var self, options: Layer) -> unit ![] {
        self.ops = self.ops.push(DrawOp::PushLayer(options));
    }

    public flow pop(var self) -> unit ![] {
        self.ops = self.ops.push(DrawOp::Pop);
    }
}

impl App {
    public flow create_image(self, data: ImageData) -> Image ![Error<UiError>] {
        return perform std.effects.Ui::create_image(self, data);
    }
}

impl Image {
    public flow update(self, region: PixelRect, data: ImageData) -> unit ![Error<UiError>] {
        return perform std.effects.Ui::update_image(self, region, data);
    }

    public flow close(self) -> unit ![Error<UiError>] {
        return perform std.effects.Ui::close_image(self);
    }
}

impl Window {
    public flow present(self, frame: Frame) -> unit ![Error<UiError>] {
        return perform std.effects.Ui::present(self, frame);
    }
}
