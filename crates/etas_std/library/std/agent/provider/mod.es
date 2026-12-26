module std.agent.provider;

import std.json.JsonValue;

// Checked model requests carry no endpoint or authentication material.
public type ProviderCall = { id: string, name: string, args: JsonValue };
public type ProviderMessage = {
    role: string,
    content: string,
    calls: Array<ProviderCall>,
    tool_call_id: Option<string>,
    provider_data: Map<string, JsonValue>,
};
public type ProviderTool = { name: string, schema: JsonValue };
public type ProviderRequest = {
    model: string,
    messages: Array<ProviderMessage>,
    tools: Array<ProviderTool>,
    choice: string,
    schema: Option<JsonValue>,
    max_tokens: Option<u64>,
};
public type ProviderResponse = {
    text: string,
    value: Option<JsonValue>,
    calls: Array<ProviderCall>,
    provider_data: Map<string, JsonValue>,
    id: Option<string>,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    stop: string,
    reason: string,
};

type Wire = {};
impl Wire {
    flow get(obj: JsonValue, name: string) -> Option<JsonValue> ![] {
        return match obj {
            JsonValue::Object(fields) => fields.get(name),
            _ => None,
        };
    }
    flow text(obj: JsonValue, name: string) -> Option<string> ![] {
        return match Wire::get(obj, name) {
            Some(JsonValue::String(text)) => Some(text),
            _ => None,
        };
    }
    flow encode(value: JsonValue) -> Result<string, string> ![] {
        return match std.json.stringify(value) {
            Ok(text) => Ok(text),
            Err(_) => Err("invalid JSON in provider request"),
        };
    }
    flow parse(text: string) -> Result<JsonValue, string> ![] {
        return match std.json.parse(text) {
            Ok(value) => Ok(value),
            Err(_) => Err("invalid JSON in provider response"),
        };
    }
    // max_tokens is an integer on both wires. JsonValue.Number holds f64.
    flow request(fields: Map<string, JsonValue>, max_tokens: Option<u64>) -> Result<string, string> ![] {
        let body = match Wire::encode(JsonValue::Object(fields)) {
            Ok(value) => value,
            Err(error) => { return Err(error); },
        };
        return match max_tokens {
            None => Ok(body),
            Some(limit) => Ok(std.text.strip_suffix(body, "}").unwrap() + ",\"max_tokens\":" + std.text.from_u64(limit) + "}"),
        };
    }
    flow count(obj: std.json.JsonView, name: string) -> Result<Option<u64>, string> ![] {
        let field = match obj.get(name) {
            Ok(value) => value,
            Err(error) => match error.kind {
                std.json.JsonFailureKind::Missing => { return Ok(None); },
                _ => { return Err("invalid provider usage"); },
            },
        };
        if field.is_null() { return Ok(None); }
        return match field.as_u64() {
            Ok(total) => Ok(Some(total)),
            Err(_) => Err("invalid provider token count"),
        };
    }
    flow usage(body: string, input: string, output: string) -> Result<(Option<u64>, Option<u64>), string> ![] {
        // Counts must come from the original tokens: JsonValue rounds numbers to f64.
        // The already received body bounds both nesting depth and the value count.
        let limits = std.json.JsonLimits {
            max_bytes= body.length, max_depth= body.length, max_values= body.length,
        };
        let root = match std.json.view(body, limits) {
            Ok(value) => value,
            Err(_) => { return Err("invalid JSON in provider response"); },
        };
        let usage = match root.get("usage") {
            Ok(value) => value,
            Err(error) => match error.kind {
                std.json.JsonFailureKind::Missing => { return Ok((None, None)); },
                _ => { return Err("invalid provider usage"); },
            },
        };
        if usage.is_null() { return Ok((None, None)); }
        let received = match Wire::count(usage, input) {
            Ok(count) => count,
            Err(error) => { return Err(error); },
        };
        return match Wire::count(usage, output) {
            Ok(count) => Ok((received, count)),
            Err(error) => Err(error),
        };
    }
}

// The runtime chooses an authorized route. Its protocol is ordinary guest data.
enum Provider { OpenAI, Anthropic }

impl Provider {
    flow encode(self, request: ProviderRequest) -> Result<string, string> ![] {
        return match self {
            Provider::OpenAI => OpenAI::encode(request),
            Provider::Anthropic => Anthropic::encode(request),
        };
    }
    flow decode(self, body: string) -> Result<ProviderResponse, string> ![] {
        return match self {
            Provider::OpenAI => OpenAI::decode(body),
            Provider::Anthropic => Anthropic::decode(body),
        };
    }
}
