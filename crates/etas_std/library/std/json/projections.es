module std.json;

impl JsonValue {
    public flow get(self, key: string) -> Option<JsonValue> ![] {
        return match self { JsonValue::Object(fields) => fields.get(key), _ => None };
    }
    public flow get(self, index: usize) -> Option<JsonValue> ![] {
        return match self { JsonValue::Array(items) => items.get(index), _ => None };
    }
    public flow is_null(self) -> bool ![] {
        return match self { JsonValue::Null => true, _ => false };
    }
    public flow as_bool(self) -> Option<bool> ![] {
        return match self { JsonValue::Bool(value) => Some(value), _ => None };
    }
    public flow as_number(self) -> Option<f64> ![] {
        return match self { JsonValue::Number(value) => Some(value), _ => None };
    }
    public flow as_string(self) -> Option<string> ![] {
        return match self { JsonValue::String(value) => Some(value), _ => None };
    }
    public flow as_array(self) -> Option<Array<JsonValue>> ![] {
        return match self { JsonValue::Array(value) => Some(value), _ => None };
    }
    public flow as_object(self) -> Option<Map<string, JsonValue>> ![] {
        return match self { JsonValue::Object(value) => Some(value), _ => None };
    }
}
