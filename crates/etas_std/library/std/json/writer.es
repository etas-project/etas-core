module std.json;

type JsonWriter = {};

impl JsonWriter {
    flow quote(self, text: string) -> string ![] {
        let input = text.utf8;
        var offset = special_offset(input, 0);
        if offset == input.length { return "\"" + text + "\""; }
        var start: usize = 0;
        var output = "\"";
        while true {
            if start < offset {
                output = output + std.text.get_byte_slice(text, [start, offset)).unwrap();
            }
            if offset == input.length { return output + "\""; }
            let byte = input.get(offset).unwrap();
            output = output + match byte.bits {
                34 => "\\\"", 92 => "\\\\", 8 => "\\b", 12 => "\\f",
                10 => "\\n", 13 => "\\r", 9 => "\\t",
                _ => {
                    let high = std.text.char_get("0123456789abcdef", byte.bits / 16).unwrap();
                    let low = std.text.char_get("0123456789abcdef", byte.bits % 16).unwrap();
                    "\\u00" + std.text.from_char(high) + std.text.from_char(low)
                },
            };
            start = offset + 1;
            offset = special_offset(input, start);
        }
    }

    flow number(self, value: f64) -> string ![Error<JsonError>] {
        if value.bits % 9223372036854775808 >= 9218868437227405312 {
            perform Error::raise<JsonError>(JsonError::InvalidJson("number is not finite"));
        }
        let fixed = std.text.from_f64(value);
        var digits = "";
        var decimal: Option<usize> = None;
        var sign = "";
        for scalar in std.text.chars(fixed) {
            if scalar == '-' { sign = "-"; }
            else if scalar == '.' { decimal = Some(digits.length); }
            else { digits = digits + std.text.from_char(scalar); }
        }
        let point = match decimal { Some(at) => at, None => digits.length };
        var first: usize = 0;
        while first < digits.length && digits.utf8.get(first) == Some(48) {
            first = first + 1;
        }
        if first == digits.length { return sign + "0.0"; }
        let exponent = i32 { bits= point.bits } - i32 { bits= first.bits } - 1;
        // serde_json's pinned f64 writer uses fixed notation for [-5,15].
        // The significant digits still come from the exact source converter.
        if exponent >= -5 && exponent <= 15 {
            return if decimal.is_some() { fixed } else { fixed + ".0" };
        }
        var last = digits.length;
        while last > first + 1 && digits.utf8.get(last - 1) == Some(48) {
            last = last - 1;
        }
        var mantissa = std.text.get_byte_slice(digits, [first, first + 1)).unwrap();
        if last > first + 1 {
            mantissa = mantissa + "." + std.text.get_byte_slice(digits, [first + 1, last)).unwrap();
        }
        let suffix = if exponent >= 0 { "e+" + std.text.from_i32(exponent) } else { "e" + std.text.from_i32(exponent) };
        return sign + mantissa + suffix;
    }

    flow value(self, value: JsonValue) -> string ![Error<JsonError>] {
        return match value {
            JsonValue::Null => "null",
            JsonValue::Bool(value) => if value { "true" } else { "false" },
            JsonValue::String(value) => self.quote(value),
            JsonValue::Number(value) => self.number(value),
            JsonValue::Array(values) => {
                var text = "[";
                var separator = "";
                for value in values {
                    text = text + separator + self.value(value);
                    separator = ",";
                }
                text + "]"
            },
            JsonValue::Object(values) => {
                let count = values.len();
                if count == 0 { return "{}"; }
                let short = count <= 8;
                // Keep only two string descriptors per field. Sort by the original
                // key so escaping quotes or control characters cannot change order.
                var fields: Array<(string, string)> = [];
                for (key, value) in values {
                    let encoded = self.value(value);
                    if count == 1 { return "{" + self.quote(key) + ":" + encoded + "}"; }
                    fields = fields.push((key, encoded));
                    // Insertion sort avoids merge workspaces for short records.
                    if short {
                        var slot = fields.length - 1;
                        while slot > 0 {
                            let previous = fields.get(slot - 1).unwrap();
                            let (name, _) = previous;
                            if name <= key { break; }
                            fields = fields.set(slot, previous)?.unwrap();
                            slot = slot - 1;
                        }
                        if slot + 1 < fields.length {
                            fields = fields.set(slot, (key, encoded))?.unwrap();
                        }
                    }
                }
                if !short {
                    fields = std.collections.sort_by(fields, (a: (string, string), b: (string, string)) => {
                        let (left, _) = a;
                        let (right, _) = b;
                        return if left < right { -1 } else if left > right { 1 } else { 0 };
                    });
                }
                var text = "{";
                var separator = "";
                for (key, encoded) in fields {
                    text = text + separator + self.quote(key) + ":" + encoded;
                    separator = ",";
                }
                text + "}"
            },
        };
    }
}
