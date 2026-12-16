module std.agent.provider;

import std.json.JsonValue;

public type OpenAI = {};

impl OpenAI {
    public flow encode(request: ProviderRequest) -> Result<string, string> ![] {
        var body: Map<string, JsonValue> = { "model" => JsonValue::String(request.model) };
        var messages: Array<JsonValue> = [];
        let require_tool = !request.tools.is_empty() && request.choice != "auto";
        if !require_tool {
            match request.schema {
                None => {},
                Some(schema) => {
                    let definition = match Wire::encode(schema) {
                        Ok(text) => text,
                        Err(error) => { return Err(error); },
                    };
                    messages = messages.push(JsonValue::Object({
                        "role" => JsonValue::String("system"),
                        "content" => JsonValue::String("Return only a JSON value matching this JSON Schema. Do not include markdown, prose, or extra keys. Use plain UTF-8 string text; do not emit Unicode escape sequences.\n" + definition),
                    }));
                    body = body.insert("response_format", JsonValue::Object({
                        "type" => JsonValue::String("json_schema"),
                        "json_schema" => JsonValue::Object({
                            "name" => JsonValue::String("etas_output"),
                            "strict" => JsonValue::Bool(true),
                            "schema" => schema,
                        }),
                    }));
                },
            };
        }
        for message in request.messages {
            match OpenAI::encode_message(message) {
                Ok(value) => { messages = messages.push(value); },
                Err(error) => { return Err(error); },
            };
        }
        body = body.insert("messages", JsonValue::Array(messages));
        if !request.tools.is_empty() {
            var tools: Array<JsonValue> = [];
            for tool in request.tools {
                if tool.name == "etas_emit_output" {
                    return Err("application tool name is reserved for typed model output");
                }
                tools = tools.push(JsonValue::Object({
                    "type" => JsonValue::String("function"),
                    "function" => JsonValue::Object({
                        "name" => JsonValue::String(tool.name),
                        "parameters" => tool.schema,
                    }),
                }));
            }
            body = body.insert("tools", JsonValue::Array(tools));
            if require_tool {
                if request.choice == "" { return Err("required model tool choice cannot be empty"); }
                body = body.insert("tool_choice", JsonValue::String("required"));
            }
        }
        return Wire::request(body, request.max_tokens);
    }

    flow encode_message(message: ProviderMessage) -> Result<JsonValue, string> ![] {
        var fields: Map<string, JsonValue> = {
            "role" => JsonValue::String(message.role),
            "content" => JsonValue::String(message.content),
        };
        if message.role == "tool" {
            let id = match message.tool_call_id {
                Some(value) => value,
                None => { return Err("OpenAI-compatible model adapter requires a tool_call_id for tool messages"); },
            };
            if !message.calls.is_empty() { return Err("OpenAI-compatible tool messages cannot carry tool_calls"); }
            return Ok(JsonValue::Object(fields.insert("tool_call_id", JsonValue::String(id))));
        }
        if message.tool_call_id.is_some() { return Err("only tool messages may carry a tool_call_id"); }
        if message.role != "assistant" && message.role != "system" && message.role != "user" {
            return Err("unsupported OpenAI message role");
        }
        for (namespace, data) in message.provider_data {
            let continuation = match data {
                JsonValue::Object(values) => values,
                _ => { return Err("invalid OpenAI continuation data"); },
            };
            if namespace != "openai.v1" || message.role != "assistant" {
                return Err("unsupported model continuation namespace or role");
            }
            for (key, value) in continuation {
                if key != "reasoning_content" && key != "reasoning_details" {
                    return Err("continuation data cannot override request fields");
                }
                fields = fields.insert(key, value);
            }
        }
        if !message.calls.is_empty() {
            if message.role != "assistant" { return Err("only assistant messages may carry tool_calls"); }
            if message.content == "" { fields = fields.insert("content", JsonValue::Null); }
            var calls: Array<JsonValue> = [];
            for call in message.calls {
                let arguments = match Wire::encode(call.args) {
                    Ok(text) => text,
                    Err(error) => { return Err(error); },
                };
                calls = calls.push(JsonValue::Object({
                    "id" => JsonValue::String(call.id),
                    "type" => JsonValue::String("function"),
                    "function" => JsonValue::Object({
                        "name" => JsonValue::String(call.name),
                        "arguments" => JsonValue::String(arguments),
                    }),
                }));
            }
            fields = fields.insert("tool_calls", JsonValue::Array(calls));
        }
        return Ok(JsonValue::Object(fields));
    }

    // Providers may explicitly send null for any absent message field.
    flow optional(object: JsonValue, name: string) -> Option<JsonValue> ![] {
        return match Wire::get(object, name) {
            Some(JsonValue::Null) => None,
            other => other,
        };
    }

    flow continuation(message: JsonValue) -> Map<string, JsonValue> ![] {
        var fields: Map<string, JsonValue> = {};
        let keys: Array<string> = ["reasoning_content", "reasoning_details"];
        for key in keys {
            match OpenAI::optional(message, key) {
                Some(value) => { fields = fields.insert(key, value); },
                None => {},
            };
        }
        if fields.is_empty() { return {}; }
        return { "openai.v1" => JsonValue::Object(fields) };
    }

    public flow decode(body: string) -> Result<ProviderResponse, string> ![] {
        let root = match Wire::parse(body) {
            Ok(value) => value,
            Err(_) => { return Err("OpenAI-compatible response is not valid JSON"); },
        };
        let (input, output) = match Wire::usage(root, "prompt_tokens", "completion_tokens") {
            Ok(counts) => counts,
            Err(error) => { return Err(error); },
        };
        let id = match OpenAI::optional(root, "id") {
            None => None,
            Some(JsonValue::String(value)) => Some(value),
            _ => { return Err("provider response field is missing or not a string"); },
        };
        let first = match Wire::get(root, "choices") {
            Some(JsonValue::Array(items)) => items.get(0),
            _ => None,
        };
        let choice = match first {
            Some(item) => item,
            None => { return Err("OpenAI-compatible response is missing choices[0]"); },
        };
        let finish_reason = match Wire::text(choice, "finish_reason") {
            Some(value) => value,
            None => { return Err("OpenAI-compatible response is missing a non-null finish_reason"); },
        };
        var stop = "complete";
        var reason = "";
        if finish_reason == "length" {
            stop = "truncated";
            reason = finish_reason;
        } else if finish_reason == "content_filter" {
            stop = "refused";
            reason = finish_reason;
        } else if finish_reason != "stop" && finish_reason != "tool_calls" && finish_reason != "function_call" {
            return Err("OpenAI-compatible response has an unknown finish_reason");
        }
        let message = match Wire::get(choice, "message") {
            Some(JsonValue::Object(fields)) => JsonValue::Object(fields),
            _ => { return Err("OpenAI-compatible response is missing choices[0].message"); },
        };
        match OpenAI::optional(message, "refusal") {
            None => {},
            Some(JsonValue::String(value)) => { stop = "refused"; reason = value; },
            _ => { return Err("OpenAI-compatible refusal is not text"); },
        };
        let text = match OpenAI::optional(message, "content") {
            None => "",
            Some(JsonValue::String(value)) => value,
            _ => { return Err("OpenAI-compatible response message content is not a string"); },
        };
        let response = ProviderResponse {
            text= text, value= None, calls= [], provider_data= OpenAI::continuation(message),
            id= id, input_tokens= input, output_tokens= output, stop= stop, reason= reason,
        };
        return OpenAI::decode_calls(response, finish_reason, message);
    }

    flow decode_calls(response: ProviderResponse, finish_reason: string, message: JsonValue) -> Result<ProviderResponse, string> ![] {
        let tools = OpenAI::optional(message, "tool_calls");
        let legacy = OpenAI::optional(message, "function_call");
        let has_tools = match tools {
            Some(JsonValue::Array(items)) => !items.is_empty(),
            _ => false,
        };
        if finish_reason == "stop" && (has_tools || legacy.is_some()) {
            return Err("OpenAI-compatible finish_reason does not match its message payload");
        }
        // Truncated or refused payloads can contain partial tool arguments.
        if response.stop != "complete" { return Ok(response); }
        if (finish_reason == "tool_calls" && !has_tools) || (finish_reason == "function_call" && legacy.is_none()) {
            return Ok(response { stop= "invalid_tool_call", reason= "model requested tools without a nonempty tool-call payload" });
        }
        if tools.is_some() && legacy.is_some() {
            return Ok(response { stop= "invalid_tool_call", reason= "OpenAI-compatible response contains both tool_calls and function_call" });
        }
        let calls: Array<JsonValue> = match tools {
            Some(JsonValue::Array(items)) => items,
            Some(_) => {
                return Ok(response { stop= "invalid_tool_call", reason= "OpenAI-compatible response tool_calls field is not an array" });
            },
            None => match legacy {
                None => [],
                Some(function) => [JsonValue::Object({
                    "id" => JsonValue::String("function-call-1"),
                    "function" => function,
                })],
            },
        };
        if calls.is_empty() && response.text == "" {
            return Err("OpenAI-compatible response contained no assistant content or tool calls");
        }
        // Publish calls together only after every argument string has decoded.
        var decoded: Array<ProviderCall> = [];
        var value: Option<JsonValue> = None;
        let missing = "provider response field is missing or not a string";
        for call in calls {
            let id = match Wire::text(call, "id") {
                Some(text) => text,
                None => { return Ok(response { stop= "invalid_tool_call", reason= missing }); },
            };
            let function = match Wire::get(call, "function") {
                Some(item) => item,
                None => { return Ok(response { stop= "invalid_tool_call", reason= "OpenAI-compatible tool call is missing function object" }); },
            };
            let name = match Wire::text(function, "name") {
                Some(text) => text,
                None => { return Ok(response { stop= "invalid_tool_call", reason= missing }); },
            };
            let typed = name == "etas_emit_output";
            let invalid = if typed { "invalid_output" } else { "invalid_tool_call" };
            let arguments = match Wire::text(function, "arguments") {
                Some(text) => text,
                None => { return Ok(response { stop= invalid, reason= missing }); },
            };
            let args = match Wire::parse(arguments) {
                Ok(item) => item,
                Err(_) => {
                    let kind = if legacy.is_some() { "function_call" } else { "tool call" };
                    return Ok(response { stop= invalid, reason= "OpenAI-compatible " + kind + " arguments are not valid JSON" });
                },
            };
            if typed {
                if value.is_some() { return Ok(response { stop= "invalid_output", reason= "multiple typed model outputs" }); }
                value = Some(args);
            } else {
                decoded = decoded.push(ProviderCall { id= id, name= name, args= args });
            }
        }
        return Ok(response { calls= decoded, value= value });
    }
}
