module std.text;

public enum ColumnWidth { One, Two, }
public enum ColumnBias { Before, After, }
public type WidthPolicy = { ambiguous: ColumnWidth, emoji: ColumnWidth };
public let DefaultWidthPolicy = WidthPolicy { ambiguous= ColumnWidth.One, emoji= ColumnWidth.Two };
public enum DisplayError { ControlCharacter, InvalidColumns, InvalidTabWidth, LengthOverflow, }

impl WidthPolicy {
    flow properties(code: u32) -> u32 ![] {
        let index = usize { bits= code.bits } / 256 * 2;
        let page = (COLUMN_INDEX.get(index).unwrap().bits - 48) * 32 + (COLUMN_INDEX.get(index + 1).unwrap().bits - 48);
        let value = COLUMN_PAGES.get(usize { bits= page }).unwrap().get(usize { bits= code.bits % 256 }).unwrap().bits - 48;
        return u32 { bits= value };
    }

    flow cluster(self, part: string) -> Result<usize, DisplayError> ![] {
        if part.length == 1 {
            let byte = part.utf8[0]?.unwrap();
            if byte < 32 || byte == 127 { return Err(DisplayError.ControlCharacter); }
            return Ok(1);
        }
        var width: usize = 0;
        var emoji = false;
        var eligible = false;
        var pictograph = false;
        var after_joiner = false;
        for scalar in chars(part) {
            let code = scalar.to_u32();
            if code < 32 || (code >= 127 && code <= 159) || code == 8232 || code == 8233 {
                return Err(DisplayError.ControlCharacter);
            }
            let flags = WidthPolicy.properties(code);
            let kind = flags % 4;
            let cells: usize = if kind == 3 {
                if self.ambiguous == ColumnWidth.Two { 2 } else { 1 }
            } else if kind == 2 { 2 } else if kind == 1 { 1 } else { 0 };
            if cells > width { width = cells; }
            if code == 65038 && eligible { emoji = false; }
            if (code == 65039 || code == 8419) && eligible { emoji = true; }
            if flags / 4 % 2 == 1 || (after_joiner && flags >= 16) { emoji = true; }
            after_joiner = code == 8205 && pictograph;
            if flags >= 16 { pictograph = true; }
            if code != 65039 { eligible = flags / 8 % 2 == 1; }
        }
        if emoji { return Ok(if self.emoji == ColumnWidth.Two { 2 } else { 1 }); }
        return Ok(width);
    }
}

// A boundary query retains only the two byte offsets that bracket its column.
// Equality is represented separately to resolve leading/trailing zero-width clusters.
type ColumnPoint = { target: usize, before: usize, after: usize, exact: bool };
impl ColumnPoint {
    flow new(target: usize) -> ColumnPoint ![] {
        return ColumnPoint { target= target, before= 0, after= 0, exact= target == 0 };
    }
    flow observe(var self, offset: usize, column: usize, previous: usize) -> unit ![] {
        if column < self.target { self.before = offset; self.after = offset; }
        else if column == self.target {
            if !self.exact { self.before = offset; self.exact = true; }
            self.after = offset;
        } else if previous < self.target { self.after = offset; }
    }
    flow ascii(target: usize, length: usize) -> ColumnPoint ![] {
        let offset = if target > length { length } else { target };
        return ColumnPoint { target= target, before= offset, after= offset, exact= target <= length };
    }
}
type ColumnScan = { width: usize, first: ColumnPoint, last: ColumnPoint };
impl WidthPolicy {
    flow scan(self, text: string, start: usize, end: usize) -> Result<ColumnScan, DisplayError> ![] {
        let input = text.utf8;
        var ascii: usize = 0;
        while ascii < input.length {
            let byte = input.get(ascii).unwrap();
            if byte < 32 || byte == 127 { return Err(DisplayError.ControlCharacter); }
            if byte > 127 { break; }
            ascii = ascii + 1;
        }
        if ascii == input.length {
            return Ok(ColumnScan { width= ascii, first= ColumnPoint.ascii(start, ascii), last= ColumnPoint.ascii(end, ascii) });
        }
        var first = ColumnPoint.new(start);
        var last = ColumnPoint.new(end);
        var column: usize = 0;
        for item in std.text.unicode.grapheme_indices(text) {
            let (at, part) = item;
            let cells = match self.cluster(part) { Ok(n) => n, Err(e) => { return Err(e); } };
            if cells > usize.maximum() - column { return Err(DisplayError.LengthOverflow); }
            let next = column + cells;
            first.observe(at + part.length, next, column);
            last.observe(at + part.length, next, column);
            column = next;
        }
        return Ok(ColumnScan { width= column, first= first, last= last });
    }
}
public flow display_width(text: string, policy: WidthPolicy = DefaultWidthPolicy) -> Result<usize, DisplayError> ![] {
    return match policy.scan(text, 0, 0) { Ok(scan) => Ok(scan.width), Err(e) => Err(e) };
}
public flow truncate_columns(text: string, max_columns: usize, policy: WidthPolicy = DefaultWidthPolicy) -> Result<string, DisplayError> ![] {
    let scan = match policy.scan(text, 0, max_columns) { Ok(s) => s, Err(e) => { return Err(e); } };
    if max_columns >= scan.width { return Ok(text); }
    let end = if scan.last.exact { scan.last.after } else { scan.last.before };
    return Ok(TextSpan { input= text.utf8, start= 0, end= end }.materialize());
}
public flow slice_columns(text: string, start: usize, end: usize, policy: WidthPolicy = DefaultWidthPolicy) -> Result<string, DisplayError> ![] {
    if start > end { return Err(DisplayError.InvalidColumns); }
    let scan = match policy.scan(text, start, end) { Ok(s) => s, Err(e) => { return Err(e); } };
    if end > scan.width { return Err(DisplayError.InvalidColumns); }
    if start == end { return Ok(""); }
    let lo = if scan.first.exact { scan.first.before } else { scan.first.after };
    let hi = if scan.last.exact { scan.last.after } else { scan.last.before };
    if lo >= hi { return Ok(""); }
    return Ok(TextSpan { input= text.utf8, start= lo, end= hi }.materialize());
}
public flow column_to_byte(text: string, column: usize, bias: ColumnBias, policy: WidthPolicy = DefaultWidthPolicy) -> Result<usize, DisplayError> ![] {
    let scan = match policy.scan(text, column, column) { Ok(s) => s, Err(e) => { return Err(e); } };
    if column > scan.width { return Err(DisplayError.InvalidColumns); }
    return Ok(if bias == ColumnBias.Before { scan.first.before } else { scan.first.after });
}
public flow expand_tabs(text: string, tab_width: usize, start_column: usize = 0, policy: WidthPolicy = DefaultWidthPolicy) -> Result<string, DisplayError> ![] {
    if tab_width == 0 { return Err(DisplayError.InvalidTabWidth); }
    let input = text.utf8;
    var start: usize = 0;
    var offset: usize = 0;
    var column = start_column;
    var length = text.length;
    var chunks: List<(string, usize)> = [];
    while true {
        if offset == input.length || input.get(offset).unwrap() == 9 {
            let part = if start == 0 && offset == input.length { text } else {
                TextSpan { input= input, start= start, end= offset }.materialize()
            };
            let cells = match display_width(part, policy) { Ok(n) => n, Err(e) => { return Err(e); } };
            if cells > usize.maximum() - column { return Err(DisplayError.LengthOverflow); }
            column = column + cells;
            if start == 0 && offset == input.length { return Ok(text); }
            if offset == input.length { chunks = (part, 0) :: chunks; break; }
            let spaces = tab_width - column % tab_width;
            if spaces > usize.maximum() - column || spaces - 1 > usize.maximum() - length {
                return Err(DisplayError.LengthOverflow);
            }
            column = column + spaces;
            length = length + (spaces - 1);
            chunks = (part, spaces) :: chunks;
            start = offset + 1;
        }
        offset = offset + 1;
    }
    // Emit only after all column and output byte sums have been checked.
    var output: Array<char> = [];
    for chunk in chunks.reverse() {
        let (part, spaces) = chunk;
        for value in chars(part) { output = output.push(value); }
        var i: usize = 0;
        while i < spaces { output = output.push(' '); i = i + 1; }
    }
    return Ok(string { scalars= output });
}
