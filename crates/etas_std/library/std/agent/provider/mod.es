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
    flow count(obj: JsonValue, name: string) -> Result<Option<u64>, string> ![] {
        return match Wire::get(obj, name) {
            None => Ok(None),
            Some(JsonValue::Null) => Ok(None),
            Some(JsonValue::Number(n)) => match std.text.parse_u64(std.text.from_f64(n)) {
                Ok(total) => Ok(Some(total)),
                Err(_) => Err("invalid provider token count"),
            },
            _ => Err("invalid provider token count"),
        };
    }
    flow usage(body: JsonValue, input: string, output: string) -> Result<(Option<u64>, Option<u64>), string> ![] {
        let usage = match Wire::get(body, "usage") {
            None => { return Ok((None, None)); },
            Some(JsonValue::Null) => { return Ok((None, None)); },
            Some(JsonValue::Object(fields)) => JsonValue::Object(fields),
            _ => { return Err("invalid provider usage"); },
        };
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
public enum Provider { OpenAI, Anthropic }

impl Provider {
    public flow encode(self, request: ProviderRequest) -> Result<string, string> ![] {
        return match self {
            Provider::OpenAI => OpenAI::encode(request),
            Provider::Anthropic => Anthropic::encode(request),
        };
    }
    public flow decode(self, body: string) -> Result<ProviderResponse, string> ![] {
        return match self {
            Provider::OpenAI => OpenAI::decode(body),
            Provider::Anthropic => Anthropic::decode(body),
        };
    }
}
