module std.json;

public type JsonLimits = { max_bytes: usize, max_depth: usize, max_values: usize };
public enum JsonStep { Field(string), Index(usize), }
public enum JsonFailureKind { Syntax, LimitExceeded, Missing, TypeMismatch, OutOfRange, }
public type JsonFailure = { kind: JsonFailureKind, path: Array<JsonStep>, offset: Option<usize> };
public type JsonView = {
    private token: string,
    private path: Array<JsonStep>,
    private offset: Option<usize>,
};

flow byte_limit(limits: JsonLimits) -> JsonFailure ![] {
    return JsonFailure { kind= JsonFailureKind::LimitExceeded, path= [], offset= Some(limits.max_bytes) };
}

public flow parse_limited(text: string, limits: JsonLimits) -> Result<JsonValue, JsonFailure> ![] {
    if text.length > limits.max_bytes { return Err(byte_limit(limits)); }
    var reader = reader_for(text, Some(limits), false, None);
    return match reader.document()? {
        Ok(value) => Ok(value),
        Err(error) => Err(error.failure),
    };
}

public flow view(text: string, limits: JsonLimits) -> Result<JsonView, JsonFailure> ![] {
    if text.length > limits.max_bytes { return Err(byte_limit(limits)); }
    var reader = reader_for(text, Some(limits), true, None);
    reader.whitespace();
    let start = reader.offset;
    match reader.value()? {
        Ok(_) => {},
        Err(error) => { return Err(error.failure); },
    };
    let end = reader.offset;
    reader.whitespace();
    if reader.offset != text.length {
        return Err(JsonFailure { kind= JsonFailureKind::Syntax, path= [], offset= Some(reader.offset) });
    }
    return Ok(JsonView {
        token= std.text.get_byte_slice(text, [start, end)).unwrap(),
        path= [], offset= Some(start),
    });
}

flow fragment(text: string) -> JsonView ![] {
    return JsonView { token= text, path= [], offset= None };
}

public flow from_i64(value: i64) -> JsonView ![] { return fragment(std.text.from_i64(value)); }
public flow from_u64(value: u64) -> JsonView ![] { return fragment(std.text.from_u64(value)); }

flow invalid_number(value: JsonValue, path: Array<JsonStep>) -> Option<JsonFailure> ![] {
    match value {
        JsonValue::Number(n) => {
            if n.bits % 9223372036854775808 >= 9218868437227405312 {
                return Some(JsonFailure { kind= JsonFailureKind::OutOfRange, path= path, offset= None });
            }
        },
        JsonValue::Array(items) => {
            var i: usize = 0;
            for item in items {
                let failure = invalid_number(item, path.push(JsonStep::Index(i)));
                if failure.is_some() { return failure; }
                i = i + 1;
            }
        },
        JsonValue::Object(fields) => {
            for (key, item) in fields {
                let failure = invalid_number(item, path.push(JsonStep::Field(key)));
                if failure.is_some() { return failure; }
            }
        },
        _ => {},
    };
    return None;
}

public flow from_value(value: JsonValue) -> Result<JsonView, JsonFailure> ![] {
    return match stringify(value) {
        Ok(text) => Ok(fragment(text)),
        Err(_) => Err(invalid_number(value, []).unwrap()),
    };
}

public flow array(items: Array<JsonView>) -> JsonView ![] {
    var text = "[";
    var separator = "";
    for item in items {
        text = text + separator + item.token;
        separator = ",";
    }
    return fragment(text + "]");
}

public flow object(fields: Map<string, JsonView>) -> JsonView ![] {
    var text = "{";
    var separator = "";
    let writer = JsonWriter {};
    for (key, item) in fields {
        text = text + separator + writer.quote(key) + ":" + item.token;
        separator = ",";
    }
    return fragment(text + "}");
}

impl JsonView {
    public flow text(self) -> string ![] { return self.token; }

    flow problem(self, kind: JsonFailureKind) -> JsonFailure ![] {
        return JsonFailure { kind= kind, path= self.path, offset= self.offset };
    }

    public flow get(self, key: string) -> Result<JsonView, JsonFailure> ![] {
        return self.select(JsonStep::Field(key));
    }

    public flow get(self, index: usize) -> Result<JsonView, JsonFailure> ![] {
        return self.select(JsonStep::Index(index));
    }

    flow select(self, step: JsonStep) -> Result<JsonView, JsonFailure> ![] {
        let path = self.path.push(step);
        let expected: u8 = match step { JsonStep::Field(_) => 123, JsonStep::Index(_) => 91 };
        if self.token.utf8.get(0) != Some(expected) {
            return Err(JsonFailure { kind= JsonFailureKind::TypeMismatch, path= path, offset= self.offset });
        }
        var reader = reader_for(self.token, None, true, Some(step));
        match reader.document()? {
            Ok(_) => {},
            Err(error) => { return Err(error.failure); },
        };
        let (start, end) = match reader.selected {
            None => { return Err(JsonFailure { kind= JsonFailureKind::Missing, path= path, offset= None }); },
            Some(bounds) => bounds,
        };
        return Ok(JsonView {
            token= std.text.get_byte_slice(self.token, [start, end)).unwrap(),
            path= path,
            offset= match self.offset { Some(origin) => Some(origin + start), None => None },
        });
    }

    public flow is_null(self) -> bool ![] { return self.token == "null"; }

    public flow as_bool(self) -> Result<bool, JsonFailure> ![] {
        if self.token == "true" { return Ok(true); }
        if self.token == "false" { return Ok(false); }
        return Err(self.problem(JsonFailureKind::TypeMismatch));
    }

    public flow as_string(self) -> Result<string, JsonFailure> ![] {
        if self.token.utf8.get(0) != Some(34) { return Err(self.problem(JsonFailureKind::TypeMismatch)); }
        var reader = reader_for(self.token, None, false, None);
        return match reader.string()? { Ok(value) => Ok(value), Err(error) => Err(error.failure) };
    }

    flow numeric(self) -> bool ![] {
        let b = self.token.utf8.get(0).unwrap();
        return b == 45 || (b >= 48 && b <= 57);
    }

    flow integer(self) -> bool ![] {
        return self.numeric() && !std.text.contains(self.token, ".") &&
            !std.text.contains(self.token, "e") && !std.text.contains(self.token, "E");
    }

    public flow as_number(self) -> Result<f64, JsonFailure> ![] {
        if !self.numeric() { return Err(self.problem(JsonFailureKind::TypeMismatch)); }
        return match parse(self.token) {
            Ok(JsonValue::Number(value)) => Ok(value),
            _ => Err(self.problem(JsonFailureKind::OutOfRange)),
        };
    }

    public flow as_i64(self) -> Result<i64, JsonFailure> ![] {
        if !self.integer() { return Err(self.problem(JsonFailureKind::TypeMismatch)); }
        return match std.text.parse_i64(self.token) {
            Ok(value) => Ok(value),
            Err(_) => Err(self.problem(JsonFailureKind::OutOfRange)),
        };
    }

    public flow as_u64(self) -> Result<u64, JsonFailure> ![] {
        if !self.integer() { return Err(self.problem(JsonFailureKind::TypeMismatch)); }
        if self.token.utf8.get(0) == Some(45) { return Err(self.problem(JsonFailureKind::OutOfRange)); }
        return match std.text.parse_u64(self.token) {
            Ok(value) => Ok(value),
            Err(_) => Err(self.problem(JsonFailureKind::OutOfRange)),
        };
    }
}
