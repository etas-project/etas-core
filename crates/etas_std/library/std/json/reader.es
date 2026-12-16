module std.json;

type JsonReader = { private input: string, private offset: usize };

impl JsonReader {
    flow fail(self, message: string) -> never ![Error<JsonError>] {
        // Only diagnostics need a scalar index. Count UTF-8 leading bytes
        // in the consumed prefix once, including any escape spelling.
        var position: usize = 0;
        var i: usize = 0;
        while i < self.offset {
            let byte = self.input.utf8.get(i).unwrap();
            if byte < 128 || byte >= 192 { position = position + 1; }
            i = i + 1;
        }
        perform Error::raise<JsonError>(JsonError::InvalidJson(
            message + " at character " + std.text.from_usize(position)
        ));
    }

    flow peek(self) -> Option<char> ![] {
        let input = self.input.utf8;
        if self.offset == input.length { return None; }
        let lead = input.get(self.offset).unwrap().bits;
        if lead < 128 { return Some(char { bits= lead }); }
        let width: usize = if lead < 224 { 2 } else if lead < 240 { 3 } else { 4 };
        var scalar = lead % (if width == 2 { 32 } else if width == 3 { 16 } else { 8 });
        var index: usize = 1;
        while index < width {
            scalar = scalar * 64 + input.get(self.offset + index).unwrap().bits % 64;
            index = index + 1;
        }
        return Some(char { bits= scalar });
    }

    flow advance_ascii(var self) -> unit ![] {
        self.offset = self.offset + 1;
    }

    flow take(var self) -> char ![Error<JsonError>] {
        let scalar = match self.peek() {
            Some(value) => value,
            None => self.fail("unexpected end of JSON"),
        };
        let width: usize = if scalar.bits < 128 { 1 } else if scalar.bits < 2048 { 2 } else if scalar.bits < 65536 { 3 } else { 4 };
        self.offset = self.offset + width;
        return scalar;
    }

    flow whitespace(var self) -> unit ![] {
        let bytes_in = self.input.utf8;
        var offset = self.offset;
        while offset < bytes_in.length {
            let byte = bytes_in.get(offset).unwrap();
            if byte != 32 && byte != 10 && byte != 13 && byte != 9 { break; }
            offset = offset + 1;
        }
        self.offset = offset;
    }

    flow expect(var self, expected: char) -> unit ![Error<JsonError>] {
        if self.take() != expected {
            self.fail("unexpected JSON character");
        }
    }

    flow document(var self) -> JsonValue ![Error<JsonError>] {
        let value = self.value();
        self.whitespace();
        if self.offset != self.input.length {
            self.fail("trailing characters after JSON value");
        }
        return value;
    }

    flow value(var self) -> JsonValue ![Error<JsonError>] {
        self.whitespace();
        return match self.peek() {
            Some('n') => self.literal("null", JsonValue::Null),
            Some('t') => self.literal("true", JsonValue::Bool(true)),
            Some('f') => self.literal("false", JsonValue::Bool(false)),
            Some('"') => JsonValue::String(self.string()),
            Some('[') => self.array(),
            Some('{') => self.object(),
            Some('-') => self.number(),
            Some(digit) => {
                if digit >= '0' && digit <= '9' {
                    self.number()
                } else {
                    self.fail("expected a JSON value")
                }
            },
            None => self.fail("expected a JSON value"),
        };
    }

    flow literal(var self, spelling: string, value: JsonValue) -> JsonValue ![Error<JsonError>] {
        for scalar in std.text.chars(spelling) {
            self.expect(scalar);
        }
        return value;
    }

    flow string(var self) -> string ![Error<JsonError>] {
        self.expect('"');
        let input = self.input;
        let first = self.offset;
        var text = "";
        while true {
            let start = self.offset;
            let end = special_offset(input.utf8, start);
            self.offset = end;
            if end == input.length { self.fail("unexpected end of JSON"); }
            let delimiter = input.utf8.get(end).unwrap();
            self.offset = end + 1;
            if start < end {
                let span = std.text.get_byte_slice(input, [start, end)).unwrap();
                // A string without escapes needs no concatenation buffer.
                if start == first && delimiter == 34 { return span; }
                text = text + span;
            }
            if delimiter == 34 { return text; }
            if delimiter < 32 { self.fail("unescaped control character in JSON string"); }
            let escaped = self.take();
            let decoded = match escaped {
                '"' => char { bits= 34 },
                '\\' => char { bits= 92 },
                '/' => char { bits= 47 },
                'b' => char { bits= 8 },
                'f' => char { bits= 12 },
                'n' => char { bits= 10 },
                'r' => char { bits= 13 },
                't' => char { bits= 9 },
                'u' => {
                    var code = self.hex_quad();
                    if code >= 55296 && code <= 56319 {
                        self.expect('\\');
                        self.expect('u');
                        let low = self.hex_quad();
                        if low < 56320 || low > 57343 {
                            self.fail("expected a low Unicode surrogate");
                        }
                        code = 65536 + (code - 55296) * 1024 + low - 56320;
                    }
                    let decoded = match char::from_u32(code) {
                        Some(value) => value,
                        None => self.fail("invalid Unicode scalar in JSON escape"),
                    };
                    decoded
                },
                _ => self.fail("invalid JSON string escape"),
            };
            text = text + std.text.from_char(decoded);
        }
    }

    flow hex_quad(var self) -> u32 ![Error<JsonError>] {
        var code: u32 = 0;
        var count: usize = 0;
        while count < 4 {
            let scalar = self.take();
            let digit = scalar.to_u32();
            code = code * 16 + if scalar >= '0' && scalar <= '9' {
                digit - 48
            } else if scalar >= 'a' && scalar <= 'f' {
                digit - 87
            } else if scalar >= 'A' && scalar <= 'F' {
                digit - 55
            } else {
                self.fail("invalid hexadecimal JSON escape")
            };
            count = count + 1;
        }
        return code;
    }

    flow array(var self) -> JsonValue ![Error<JsonError>] {
        self.expect('[');
        self.whitespace();
        var output: Array<JsonValue> = [];
        if self.peek() == Some(']') {
            self.advance_ascii();
            return JsonValue::Array(output);
        }
        while true {
            output = output.push(self.value());
            self.whitespace();
            match self.take() {
                ']' => { return JsonValue::Array(output); },
                ',' => {},
                _ => self.fail("expected comma or closing array bracket"),
            };
        }
    }

    flow object(var self) -> JsonValue ![Error<JsonError>] {
        self.expect('{');
        self.whitespace();
        var output: Map<string, JsonValue> = {};
        if self.peek() == Some('}') {
            self.advance_ascii();
            return JsonValue::Object(output);
        }
        while true {
            self.whitespace();
            let key = self.string();
            self.whitespace();
            self.expect(':');
            let value = self.value();
            output = output.insert(key, value);
            self.whitespace();
            match self.take() {
                '}' => { return JsonValue::Object(output); },
                ',' => {},
                _ => self.fail("expected comma or closing object brace"),
            };
        }
    }

    flow digits(var self) -> usize ![] {
        let start = self.offset;
        while true {
            match self.input.utf8.get(self.offset) {
                Some(byte) => { if byte < 48 || byte > 57 { break; } },
                None => { break; },
            };
            self.advance_ascii();
        }
        return self.offset - start;
    }

    flow number(var self) -> JsonValue ![Error<JsonError>] {
        let start = self.offset;
        if self.peek() == Some('-') { self.advance_ascii(); }
        let initial = self.take();
        if initial >= '1' && initial <= '9' { self.digits(); }
        else if initial != '0' { self.fail("expected integer part of JSON number"); }
        if self.peek() == Some('.') {
            self.advance_ascii();
            if self.digits() == 0 { self.fail("expected fraction digits"); }
        }
        let exponent = self.peek();
        if exponent == Some('e') || exponent == Some('E') {
            self.advance_ascii();
            let sign = self.peek();
            if sign == Some('+') || sign == Some('-') { self.advance_ascii(); }
            if self.digits() == 0 { self.fail("expected exponent digits"); }
        }
        let text = std.text.get_byte_slice(self.input, [start, self.offset)).unwrap();
        let value = match std.text.parse_f64(text) {
            Ok(value) => value,
            Err(_) => self.fail("JSON number is outside f64 range"),
        };
        if value.bits % 9223372036854775808 >= 9218868437227405312 {
            self.fail("JSON number is not finite");
        }
        return JsonValue::Number(value);
    }
}
