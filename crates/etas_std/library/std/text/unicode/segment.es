module std.text.unicode;

type GraphemeData = {};
impl GraphemeData {
    flow fold_bytes(input: bytes, high: bytes, low: bytes, bases: Array<usize>, weights: Array<usize>, start: usize, end: usize, initial: usize, factor: usize) -> (usize, usize) ![Error<std.runtime.error.IndexError>] {
        var i = start;
        var state = initial;
        var total: usize = 0;
        while i < end {
            let edge = bases[state] + usize { bits= input[i].bits };
            state = (usize { bits= high[edge].bits } - 48) * 32 + (usize { bits= low[edge].bits } - 48);
            total = total * factor + weights[state];
            i = i + 1;
        }
        return (total, state);
    }

    flow scalar_only(input: bytes) -> bool ![] {
        var state: usize = 0;
        var at: usize = 0;
        while at < input.length {
            let end = if input.length - at > 4096 { at + 4096 } else { input.length };
            let (joined, next) = GraphemeData::fold_bytes(input, BOUNDARY_HIGH, BOUNDARY_LOW, BOUNDARY_BASE,
                BOUNDARY_JOIN, at, end, state, 1)?.unwrap();
            if joined != 0 { return false; }
            state = next;
            at = end;
        }
        return true;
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
            return match GraphemeData::scalar_piece(input, at)? {
                Ok((piece, width)) => Some((piece, GraphemeData::scalar_pieces(input, at + width))),
                Err(_) => None,
            };
        } };
    }
}

// Each marked byte completes the first scalar of a cluster. State carries
// both unfinished UTF-8 and grapheme history across the 32-byte blocks.
type BoundaryCursor = { input: bytes, offset: usize, state: usize, marks: usize };
impl BoundaryCursor {
    flow new(input: bytes) -> BoundaryCursor ![] {
        return BoundaryCursor { input= input, offset= 0, state= 0, marks= 0 };
    }

    flow next_boundary(var self, start: usize) -> usize ![] {
        while true {
            while self.marks == 0 {
                if self.offset == self.input.length { return self.offset; }
                let end = if self.input.length - self.offset > 32 { self.offset + 32 } else { self.input.length };
                let (mask, state) = GraphemeData::fold_bytes(self.input, BOUNDARY_HIGH, BOUNDARY_LOW, BOUNDARY_BASE,
                    BOUNDARY_BREAK, self.offset, end, self.state, 2)?.unwrap();
                self.offset = end;
                self.state = state;
                self.marks = mask;
            }
            let base: usize = if self.marks >= 16777216 { 24 } else if self.marks >= 65536 { 16 }
                else if self.marks >= 256 { 8 } else { 0 };
            let bit = base + HIGH_BIT[self.marks / BIT[base]?.unwrap()]?.unwrap();
            self.marks = self.marks - BIT[bit]?.unwrap();
            var lead = self.offset - 1 - bit;
            while self.input[lead]?.unwrap() / 64 == 2 { lead = lead - 1; }
            if lead > start { return lead; }
        }
        return self.input.length;
    }

    flow ranges(self, start: usize) -> Iter<(usize, usize)> ![] {
        return Iter { next= () => {
            if start == self.input.length { return None; }
            var cursor = self;
            let end = cursor.next_boundary(start);
            return Some(((start, end), cursor.ranges(end)));
        } };
    }
}

type GraphemeInput = { private input: bytes };
impl GraphemeInput {
    flow slice(self, start: usize, end: usize) -> string ![] {
        if start == end { return ""; }
        let (first, stride) = GraphemeData::scalar_piece(self.input, start)?.unwrap();
        var part = first;
        var at = start + stride;
        while at < end {
            let (piece, size) = GraphemeData::scalar_piece(self.input, at)?.unwrap();
            part = part + piece;
            at = at + size;
        }
        return part;
    }
}

public flow grapheme_indices(value: string) -> Iter<(usize, string)> ![] {
    let cursor = BoundaryCursor::new(value.utf8);
    let input = GraphemeInput { input= value.utf8 };
    return cursor.ranges(0).map((range: (usize, usize)) => {
        let (start, end) = range;
        let part = input.slice(start, end);
        return (start, part);
    });
}

public flow graphemes(value: string) -> Iter<string> ![] {
    let bytes = value.utf8;
    if bytes.length <= 65536 && GraphemeData::scalar_only(bytes) {
        return GraphemeData::scalar_pieces(bytes, 0);
    }
    let input = GraphemeInput { input= bytes };
    return BoundaryCursor::new(bytes).ranges(0).map((range: (usize, usize)) => {
        let (start, end) = range;
        return input.slice(start, end);
    });
}

public flow grapheme_count(value: string) -> usize ![] {
    let input = value.utf8;
    var at: usize = 0;
    var state: usize = 0;
    var count: usize = 0;
    while at < input.length {
        let end = if input.length - at > 4096 { at + 4096 } else { input.length };
        let (added, next) = GraphemeData::fold_bytes(input, BOUNDARY_HIGH, BOUNDARY_LOW, BOUNDARY_BASE,
            BOUNDARY_BREAK, at, end, state, 1)?.unwrap();
        count = count + added;
        state = next;
        at = end;
    }
    return count;
}

public flow reverse_graphemes(value: string) -> string ![] {
    let cursor = BoundaryCursor::new(value.utf8);
    let input = GraphemeInput { input= value.utf8 };
    var parts: List<string> = [];
    for (start, end) in cursor.ranges(0) {
        parts = input.slice(start, end) :: parts;
    }
    var output = std.text.TextBuilder::new();
    for part in parts { output.append(part); }
    return output.build();
}

public flow grapheme_slice<I ~ std.core.Index>(value: string, range: Range<I>) -> string ![Error<std.text.TextError>] {
    var start = match range.start::std.core.Index::to_usize() {
        Some(index) => index,
        None => perform Error::raise<std.text.TextError>(std.text.InvalidRange),
    };
    var end = match range.end::std.core.Index::to_usize() {
        Some(index) => index,
        None => perform Error::raise<std.text.TextError>(std.text.InvalidRange),
    };
    let maximum = usize::maximum();
    if !range.include_start {
        if start == maximum { perform Error::raise<std.text.TextError>(std.text.InvalidRange); }
        start = start + 1;
    }
    if range.include_end {
        if end == maximum { perform Error::raise<std.text.TextError>(std.text.InvalidRange); }
        end = end + 1;
    }
    if start > end { perform Error::raise<std.text.TextError>(std.text.InvalidRange); }
    if end == 0 { return ""; }
    let cursor = BoundaryCursor::new(value.utf8);
    var ordinal: usize = 0;
    let input = GraphemeInput { input= value.utf8 };
    var selected: usize = 0;
    for (begin, finish_offset) in cursor.ranges(0) {
        if ordinal == start { selected = begin; }
        ordinal = ordinal + 1;
        if ordinal == end { return input.slice(if start == end { finish_offset } else { selected }, finish_offset); }
    }
    perform Error::raise<std.text.TextError>(std.text.InvalidRange);
}
