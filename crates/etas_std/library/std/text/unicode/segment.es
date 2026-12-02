module std.text.unicode;

enum Gcb { Other, CR, LF, Control, L, V, T, LV, LVT, Extend, ZWJ, SpacingMark, Prepend, RegionalIndicator, }
enum Incb { None, Consonant, Extend, Linker, }
type GraphemeProperties = { kind: Gcb, indic: Incb, pictographic: bool };
type GraphemeData = {};

let GRAPHEME_DATA = GraphemeData {};

impl GraphemeData {
    flow weighted_bytes(input: bytes, weights: Array<usize>, start: usize, end: usize) -> usize ![Error<std.runtime.error.IndexError>] {
        var i = start;
        var total: usize = 0;
        while i < end {
            total = total + weights[usize { bits= input[i].bits }];
            i = i + 1;
        }
        return total;
    }

    flow independent_count(input: bytes) -> Option<usize> ![] {
        var start: usize = 0;
        var count: usize = 0;
        while start < input.length {
            let end = if input.length - start > 4096 { start + 4096 } else { input.length };
            let subtotal = GraphemeData.weighted_bytes(input, INDEPENDENT_WEIGHTS, start, end)?.unwrap();
            if subtotal >= 65536 { return None; }
            count = count + subtotal;
            start = end;
        }
        return Some(count);
    }

    // Strings already carry the UTF-8 invariant. Each branch extracts one
    // scalar and the byte stride to the following scalar.
    flow scalar_piece(input: bytes, at: usize) -> (string, usize) ![Error<std.runtime.error.IndexError>] {
        let lead = input[at].bits;
        if lead < 128 {
            return (string { scalars= [char { bits= lead }] }, 1);
        }
        if lead < 224 {
            return (string { scalars= [char { bits= (lead % 32) * 64 + input[at + 1].bits % 64 }] }, 2);
        }
        if lead < 240 {
            return (string { scalars= [char { bits= (lead % 16) * 4096 + (input[at + 1].bits % 64) * 64 + input[at + 2].bits % 64 }] }, 3);
        }
        return (string { scalars= [char { bits= (lead % 8) * 262144 + (input[at + 1].bits % 64) * 4096
            + (input[at + 2].bits % 64) * 64 + input[at + 3].bits % 64 }] }, 4);
    }

    flow scalar_pieces(input: bytes, at: usize) -> Iter<string> ![] {
        return Iter { next= () => {
            if at == input.length { return None; }
            return match GraphemeData.scalar_piece(input, at)? {
                Ok((piece, width)) => Some((piece, GraphemeData.scalar_pieces(input, at + width))),
                Err(_) => None,
            };
        } };
    }

    flow properties(self, scalar: char) -> GraphemeProperties ![] {
        let code = scalar.to_u32();
        if code >= 32 && code < 127 {
            return GraphemeProperties { kind= Gcb.Other, indic= Incb.None, pictographic= false };
        }
        let index = usize { bits= code.bits } / 256 * 2;
        let page = (GRAPHEME_INDEX.get(index).unwrap().bits - 48) * 32 + (GRAPHEME_INDEX.get(index + 1).unwrap().bits - 48);
        let value = GRAPHEME_PAGES.get(usize { bits= page }).unwrap().get(usize { bits= code.bits % 256 }).unwrap().bits - 48;
        return GRAPHEME_PROPERTIES.get(usize { bits= value }).unwrap();
    }
}

type GraphemeContext = {
    private previous: Option<Gcb>,
    private regional_count: usize,
    private pictographic_extend: bool,
    private zwj_after_pictographic: bool,
    private conjunct: bool,
    private linker_seen: bool,
};

impl GraphemeContext {
    flow new() -> GraphemeContext ![] {
        return GraphemeContext {
            previous= None, regional_count= 0, pictographic_extend= false,
            zwj_after_pictographic= false, conjunct= false, linker_seen= false,
        };
    }

    flow breaks(self, properties: GraphemeProperties) -> bool ![] {
        let previous = match self.previous { Some(kind) => kind, None => { return false; } };
        let current = properties.kind;
        if previous == Gcb.Other && current == Gcb.Other && !self.conjunct { return true; }
        if previous == Gcb.CR && current == Gcb.LF { return false; }
        if previous == Gcb.Control || previous == Gcb.CR || previous == Gcb.LF
            || current == Gcb.Control || current == Gcb.CR || current == Gcb.LF {
            return true;
        }
        if previous == Gcb.L && (current == Gcb.L || current == Gcb.V || current == Gcb.LV || current == Gcb.LVT) {
            return false;
        }
        if (previous == Gcb.LV || previous == Gcb.V) && (current == Gcb.V || current == Gcb.T) {
            return false;
        }
        if (previous == Gcb.LVT || previous == Gcb.T) && current == Gcb.T { return false; }
        if current == Gcb.Extend || current == Gcb.ZWJ || current == Gcb.SpacingMark || previous == Gcb.Prepend {
            return false;
        }
        if self.conjunct && self.linker_seen && properties.indic == Incb.Consonant { return false; }
        if self.zwj_after_pictographic && properties.pictographic { return false; }
        if previous == Gcb.RegionalIndicator && current == Gcb.RegionalIndicator && self.regional_count % 2 == 1 {
            return false;
        }
        return true;
    }

    flow advance(var self, properties: GraphemeProperties) -> unit ![] {
        let current = properties.kind;
        self.regional_count = if current == Gcb.RegionalIndicator { self.regional_count + 1 } else { 0 };
        self.zwj_after_pictographic = current == Gcb.ZWJ && self.pictographic_extend;
        self.pictographic_extend = if properties.pictographic {
            true
        } else if current == Gcb.Extend {
            self.pictographic_extend
        } else {
            false
        };
        if properties.indic == Incb.Consonant {
            self.conjunct = true;
            self.linker_seen = false;
        } else if properties.indic == Incb.Extend && self.conjunct {
        } else if properties.indic == Incb.Linker && self.conjunct {
            self.linker_seen = true;
        } else {
            self.conjunct = false;
            self.linker_seen = false;
        }
        self.previous = Some(current);
    }
}

impl char {
    flow grapheme_utf8_width(self) -> usize ![] {
        if self.bits < 128 { return 1; }
        if self.bits < 2048 { return 2; }
        if self.bits < 65536 { return 3; }
        return 4;
    }
}

type ClusterCursor = {
    private remaining: Iter<char>,
    private offset: usize,
    private start: usize,
    private context: GraphemeContext,
};

impl ClusterCursor {
    flow ranges(self) -> Iter<(usize, usize)> ![] {
        return Iter { next= () => {
            var remaining = self.remaining;
            var offset = self.offset;
            var context = self.context;
            while true {
                match (remaining.next)() {
                    None => {
                        if offset == self.start { return None; }
                        return Some(((self.start, offset), Iter.empty()));
                    },
                    Some((scalar, tail)) => {
                        let properties = GRAPHEME_DATA.properties(scalar);
                        let boundary = context.breaks(properties);
                        let at = offset;
                        context.advance(properties);
                        offset = offset + scalar.grapheme_utf8_width();
                        if boundary {
                            return Some(((self.start, at), ClusterCursor {
                                remaining= tail, offset= offset, start= at, context= context,
                            }.ranges()));
                        }
                        remaining = tail;
                    },
                };
            }
            return std.core.abort("grapheme iterator limit exceeded");
        } };
    }
}

type GraphemeInput = { private input: bytes };
impl GraphemeInput {
    flow slice(self, start: usize, end: usize) -> string ![] {
        return match std.codec.text.utf8_decode(self.input[start, end)?.unwrap(), std.codec.text.Strict) {
            Ok(text) => text,
            Err(_) => std.core.abort("grapheme UTF-8 invariant"),
        };
    }
}

public flow grapheme_indices(value: string) -> Iter<(usize, string)> ![] {
    let cursor = ClusterCursor { remaining= std.text.chars(value), offset= 0, start= 0, context= GraphemeContext.new() };
    let input = GraphemeInput { input= value.utf8 };
    return cursor.ranges().map((range: (usize, usize)) => {
        let (start, end) = range;
        let part = input.slice(start, end);
        return (start, part);
    });
}

public flow graphemes(value: string) -> Iter<string> ![] {
    // Bound the lookahead for a consumer which only requests the first item.
    let bytes = value.utf8;
    if bytes.length <= 65536 {
        match GraphemeData.independent_count(bytes) {
            Some(_) => { return GraphemeData.scalar_pieces(bytes, 0); },
            None => {},
        };
    }
    let cursor = ClusterCursor { remaining= std.text.chars(value), offset= 0, start= 0, context= GraphemeContext.new() };
    let input = GraphemeInput { input= value.utf8 };
    return cursor.ranges().map((range: (usize, usize)) => {
        let (start, end) = range;
        return input.slice(start, end);
    });
}

public flow grapheme_count(value: string) -> usize ![] {
    match GraphemeData.independent_count(value.utf8) {
        Some(count) => { return count; },
        None => {},
    };
    let cursor = ClusterCursor { remaining= std.text.chars(value), offset= 0, start= 0, context= GraphemeContext.new() };
    var count: usize = 0;
    for range in cursor.ranges() {
        count = count + 1;
    }
    return count;
}

public flow reverse_graphemes(value: string) -> string ![] {
    let cursor = ClusterCursor { remaining= std.text.chars(value), offset= 0, start= 0, context= GraphemeContext.new() };
    let input = GraphemeInput { input= value.utf8 };
    var parts: List<string> = [];
    for (start, end) in cursor.ranges() {
        parts = input.slice(start, end) :: parts;
    }
    var output = std.text.TextBuilder.new();
    for part in parts { output.append(part); }
    return output.build();
}

public flow grapheme_slice<I ~ std.core.Index>(value: string, range: Range<I>) -> string ![Error<std.text.TextError>] {
    var start = match range.start::std.core.Index.to_usize() {
        Some(index) => index,
        None => perform Error.raise<std.text.TextError>(std.text.InvalidRange),
    };
    var end = match range.end::std.core.Index.to_usize() {
        Some(index) => index,
        None => perform Error.raise<std.text.TextError>(std.text.InvalidRange),
    };
    let maximum = usize.maximum();
    if !range.include_start {
        if start == maximum { perform Error.raise<std.text.TextError>(std.text.InvalidRange); }
        start = start + 1;
    }
    if range.include_end {
        if end == maximum { perform Error.raise<std.text.TextError>(std.text.InvalidRange); }
        end = end + 1;
    }
    if start > end { perform Error.raise<std.text.TextError>(std.text.InvalidRange); }
    if end == 0 { return ""; }
    let cursor = ClusterCursor { remaining= std.text.chars(value), offset= 0, start= 0, context= GraphemeContext.new() };
    var ordinal: usize = 0;
    let input = GraphemeInput { input= value.utf8 };
    var selected: usize = 0;
    for (begin, finish_offset) in cursor.ranges() {
        if ordinal == start { selected = begin; }
        ordinal = ordinal + 1;
        if ordinal == end { return input.slice(if start == end { finish_offset } else { selected }, finish_offset); }
    }
    perform Error.raise<std.text.TextError>(std.text.InvalidRange);
}
