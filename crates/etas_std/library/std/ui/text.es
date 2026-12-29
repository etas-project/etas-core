module std.ui;

type FontEndpoint;
public type Font = { private endpoint: FontEndpoint, private family: string };
public type TextStyle = { fonts: Array<Font>, size: f32, color: Color, line_height: Option<f32> };
public enum Direction { Auto, Ltr, Rtl, }
public type TextConstraints = { width: Option<f32>, wrap: bool, direction: Direction };
public enum Affinity { Upstream, Downstream, }
public type TextPosition = { offset: usize, affinity: Affinity };
public type TextLine = { range: Range<usize>, bounds: Rect, baseline: f32 };
public type Glyph = { font: Font, id: u32, cluster: Range<usize>, at: Point, advance: Point };

// Shaping supplies the visual caret positions and per-grapheme rectangles.
// A logical offset may have two visual positions across runs or line breaks.
type Caret = { pos: TextPosition, bounds: Rect };
type SelectionSpan = { range: Range<usize>, bounds: Rect };
type TextLayoutEndpoint;
public type TextLayout = {
    private endpoint: TextLayoutEndpoint, private extent: Size, private rows: Array<TextLine>,
    private runs: Array<Glyph>, private carets: Array<Caret>, private spans: Array<SelectionSpan>,
};

impl App {
    public flow fonts(self) -> Array<Font> ![Error<UiError>] {
        return perform std.effects.Ui::fonts(self);
    }

    public flow load_font(self, data: bytes) -> Font ![Error<UiError>] {
        return perform std.effects.Ui::load_font(self, data);
    }

    public flow layout_text(self, text: string, style: TextStyle, constraints: TextConstraints) -> TextLayout ![Error<UiError>] {
        return perform std.effects.Ui::layout_text(self, text, style, constraints);
    }
}

impl Font {
    public flow name(self) -> string ![] {
        return self.family;
    }
}

impl TextLayout {
    public flow size(self) -> Size ![] {
        return self.extent;
    }

    public flow lines(self) -> Array<TextLine> ![] {
        return self.rows;
    }

    public flow glyphs(self) -> Array<Glyph> ![] {
        return self.runs;
    }

    public flow hit_test(self, at: Point) -> TextPosition ![] {
        var nearest = TextPosition { offset= 0, affinity= Affinity::Downstream };
        var distance: f32 = 0.0;
        var found = false;
        for caret in self.carets {
            let rect = caret.bounds;
            let dx = at.x - rect.origin.x;
            var dy: f32 = 0.0;
            if at.y < rect.origin.y {
                dy = rect.origin.y - at.y;
            } else if at.y > rect.origin.y + rect.size.height {
                dy = at.y - (rect.origin.y + rect.size.height);
            }
            let squared = dx * dx + dy * dy;
            if !found || squared < distance {
                nearest = caret.pos;
                distance = squared;
                found = true;
            }
        }
        return nearest;
    }

    public flow caret_rect(self, pos: TextPosition) -> Option<Rect> ![] {
        for caret in self.carets {
            if caret.pos.offset == pos.offset && caret.pos.affinity == pos.affinity {
                return Some(caret.bounds);
            }
        }
        return None;
    }

    public flow selection_rects(self, range: Range<usize>) -> Option<Array<Rect>> ![] {
        var start = range.start;
        var end = range.end;
        if !range.include_start {
            if start == usize::maximum() { return None; }
            start = start + 1;
        }
        if range.include_end {
            if end == usize::maximum() { return None; }
            end = end + 1;
        }
        if start > end { return None; }
        var valid_start = false;
        var valid_end = false;
        for caret in self.carets {
            if caret.pos.offset == start { valid_start = true; }
            if caret.pos.offset == end { valid_end = true; }
            if valid_start && valid_end { break; }
        }
        if !valid_start || !valid_end { return None; }

        // Traverse in visual order. A single logical selection may cover
        // disjoint spans on the same line when the writing direction changes.
        var output: Array<Rect> = [];
        var pending: Option<Rect> = None;
        for span in self.spans {
            if span.range.start >= start && span.range.end <= end {
                var rect = span.bounds;
                match pending {
                    None => {},
                    Some(prior) => {
                        if prior.origin.y == rect.origin.y && prior.size.height == rect.size.height
                            && prior.origin.x + prior.size.width >= rect.origin.x {
                            let right = rect.origin.x + rect.size.width;
                            rect = prior;
                            if right > prior.origin.x + prior.size.width {
                                rect.size.width = right - prior.origin.x;
                            }
                        } else {
                            output = output.push(prior);
                        }
                    },
                };
                pending = Some(rect);
            }
        }
        match pending {
            None => {},
            Some(last) => { output = output.push(last); },
        };
        return Some(output);
    }
}
