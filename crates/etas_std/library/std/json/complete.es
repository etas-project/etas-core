module std.json;

// Structured JSON parse/stringify error support type.
public enum JsonError {
    InvalidJson(string),
}

// Structured JSON value support type.
public enum JsonValue {
    Null,
    Bool(bool),
    Number(f64),
    String(string),
    Array(std.collections.Array<JsonValue>),
    Object(std.collections.Map<string, JsonValue>),
}

public flow parse(text: string) -> Result<JsonValue, JsonError> ![] {
    var reader = JsonReader { input= text, offset= 0 };
    return reader.document()?;
}

public flow stringify(value: JsonValue) -> Result<string, JsonError> ![] {
    let writer = JsonWriter {};
    return writer.value(value)?;
}

// All delimiters are ASCII. A UTF-8 continuation can never end the span.
flow special_offset(input: bytes, start: usize) -> usize ![] {
    var i = start;
    while i < input.length {
        let b = input.get(i).unwrap();
        if b < 32 || b == 34 || b == 92 { break; }
        i = i + 1;
    }
    return i;
}
