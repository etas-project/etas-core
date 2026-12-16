module std.agent.provider;

import std.json.JsonValue;

public type Anthropic = {};

impl Anthropic {
    flow message(message: ProviderMessage) -> Result<JsonValue, string> ![] {
        if message.role == "tool" {
            let id = match message.tool_call_id {
                Some(id) => id,
                None => { return Err("Anthropic-compatible tool result messages require a tool_call_id"); },
            };
            if message.calls.length != 0 {
                return Err("Anthropic-compatible tool result messages cannot carry tool_calls");
            }
            let result = JsonValue::Object({
                "type" => JsonValue::String("tool_result"),
                "tool_use_id" => JsonValue::String(id),
                "content" => JsonValue::String(message.content),
            });
            return Ok(JsonValue::Object({
                "role" => JsonValue::String("user"),
                "content" => JsonValue::Array([result]),
            }));
        }
        if message.role != "user" && message.role != "assistant" {
            return Err("model role is not valid inside Anthropic messages");
        }
        if message.provider_data.is_empty() && message.calls.length == 0 {
            return Ok(JsonValue::Object({
                "role" => JsonValue::String(message.role),
                "content" => JsonValue::String(message.content),
            }));
        }

        // Preserve the signed thinking blocks before the assistant's text and calls.
        var blocks: Array<JsonValue> = [];
        for (namespace, data) in message.provider_data {
            if namespace != "anthropic.v1" || message.role != "assistant" {
                return Err("unsupported model continuation namespace or role");
            }
            let continuation = match data {
                JsonValue::Array(items) => items,
                _ => { return Err("invalid Anthropic continuation data"); },
            };
            for block in continuation {
                let kind = Wire::text(block, "type");
                if kind != Some("thinking") && kind != Some("redacted_thinking") {
                    return Err("continuation data is not a thinking block");
                }
                blocks = blocks.push(block);
            }
        }
        if message.content != "" {
            blocks = blocks.push(JsonValue::Object({
                "type" => JsonValue::String("text"),
                "text" => JsonValue::String(message.content),
            }));
        }
        for call in message.calls {
            if message.role != "assistant" { return Err("only assistant messages may carry tool calls"); }
            blocks = blocks.push(JsonValue::Object({
                "type" => JsonValue::String("tool_use"),
                "id" => JsonValue::String(call.id),
                "name" => JsonValue::String(call.name),
                "input" => call.args,
            }));
        }
        return Ok(JsonValue::Object({
            "role" => JsonValue::String(message.role),
            "content" => JsonValue::Array(blocks),
        }));
    }

    public flow encode(request: ProviderRequest) -> Result<string, string> ![] {
        if request.max_tokens.is_none() {
            return Err("Anthropic-compatible model adapter requires max_output_tokens");
        }
        var system: Array<string> = [];
        var messages: Array<JsonValue> = [];
        for message in request.messages {
            if message.role == "system" {
                system = system.push(message.content);
            } else {
                match Anthropic::message(message) {
                    Ok(item) => { messages = messages.push(item); },
                    Err(error) => { return Err(error); },
                };
            }
        }
        var body: Map<string, JsonValue> = {
            "model" => JsonValue::String(request.model),
            "messages" => JsonValue::Array(messages),
        };
        var tools: Array<JsonValue> = [];
        for tool in request.tools {
            tools = tools.push(JsonValue::Object({
                "name" => JsonValue::String(tool.name),
                "input_schema" => tool.schema,
            }));
        }
        // A required application tool takes precedence over structured output.
        var choice = request.choice;
        if request.schema.is_some() && (tools.length == 0 || choice == "auto") {
            let schema = request.schema.unwrap();
            let encoded = match Wire::encode(schema) {
                Ok(text) => text,
                Err(error) => { return Err(error); },
            };
            system = system.push("Return only a JSON value matching this JSON Schema. Do not include markdown, prose, or extra keys. Use plain UTF-8 string text; do not emit Unicode escape sequences.\n" + encoded);
            if tools.length == 0 { choice = "etas_emit_output"; }
            tools = tools.push(JsonValue::Object({
                "name" => JsonValue::String("etas_emit_output"),
                "description" => JsonValue::String("Emit the final Etas agent output."),
                "input_schema" => schema,
            }));
        }
        if system.length != 0 {
            body = body.insert("system", JsonValue::String(std.text.join(system, "\n")));
        }
        if tools.length != 0 {
            body = body.insert("tools", JsonValue::Array(tools));
            if choice == "required" {
                body = body.insert("tool_choice", JsonValue::Object({ "type" => JsonValue::String("any") }));
            } else if choice == "auto" {
                if request.schema.is_some() {
                    body = body.insert("tool_choice", JsonValue::Object({ "type" => JsonValue::String("auto") }));
                }
            } else {
                if choice == "" { return Err("required model tool choice cannot be empty"); }
                body = body.insert("tool_choice", JsonValue::Object({
                    "type" => JsonValue::String("tool"),
                    "name" => JsonValue::String(choice),
                }));
            }
        }
        return Wire::request(body, request.max_tokens);
    }

    public flow decode(body: string) -> Result<ProviderResponse, string> ![] {
        let response = match Wire::parse(body) {
            Ok(root) => root,
            Err(_) => { return Err("Anthropic-compatible response is not valid JSON"); },
        };
        let (input_tokens, output_tokens) = match Wire::usage(response, "input_tokens", "output_tokens") {
            Ok(counts) => counts,
            Err(error) => { return Err(error); },
        };
        let finish = Wire::text(response, "stop_reason").unwrap_or("");
        var stop = "complete";
        var reason = "";
        if finish == "max_tokens" || finish == "pause_turn" || finish == "model_context_window_exceeded" {
            stop = "truncated";
            reason = finish;
        } else if finish == "refusal" {
            stop = "refused";
            reason = finish;
        } else if finish != "end_turn" && finish != "stop_sequence" && finish != "tool_use" {
            return Err("Anthropic-compatible response has a missing or unknown stop_reason");
        }
        let content = match Wire::get(response, "content") {
            Some(JsonValue::Array(items)) => items,
            _ => { return Err("Anthropic-compatible response is missing content array"); },
        };
        var parts: Array<string> = [];
        var value: Option<JsonValue> = None;
        var calls: Array<ProviderCall> = [];
        var continuation: Array<JsonValue> = [];
        for block in content {
            let kind = match Wire::text(block, "type") {
                Some(kind) => kind,
                None => { return Err("Anthropic-compatible content block is missing type"); },
            };
            if kind == "thinking" || kind == "redacted_thinking" {
                continuation = continuation.push(block);
            } else if kind == "text" {
                let text = match Wire::text(block, "text") {
                    Some(text) => text,
                    None => { return Err("Anthropic-compatible text block is missing text"); },
                };
                if text != "" { parts = parts.push(text); }
            } else if kind == "tool_use" {
                // Partial arguments must never reach the tool executor.
                if stop != "complete" { continue; }
                let id = Wire::text(block, "id");
                let name = Wire::text(block, "name");
                let args = Wire::get(block, "input");
                if id.is_none() || name.is_none() {
                    stop = "invalid_tool_call";
                    reason = "provider response field is missing or not a string";
                } else if args.is_none() {
                    stop = if name == Some("etas_emit_output") { "invalid_output" } else { "invalid_tool_call" };
                    reason = "Anthropic-compatible tool_use block is missing input";
                } else if name == Some("etas_emit_output") {
                    if value.is_some() {
                        stop = "invalid_output";
                        reason = "Anthropic-compatible response contains multiple output values";
                    } else {
                        value = args;
                    }
                } else {
                    calls = calls.push(ProviderCall { id= id.unwrap(), name= name.unwrap(), args= args.unwrap() });
                }
                if stop != "complete" { calls = []; }
            } else {
                return Err("Anthropic-compatible response contains an unsupported content block");
            }
        }
        if stop == "complete" && calls.length == 0 && value.is_none() {
            if finish == "tool_use" {
                stop = "invalid_tool_call";
                reason = "model requested tools without a tool-use payload";
            } else if parts.length == 0 {
                return Err("Anthropic-compatible response contained no assistant content or tool calls");
            }
        }
        var provider_data: Map<string, JsonValue> = {};
        if continuation.length != 0 {
            provider_data = provider_data.insert("anthropic.v1", JsonValue::Array(continuation));
        }
        let id = match Wire::get(response, "id") {
            None => None,
            Some(JsonValue::Null) => None,
            Some(JsonValue::String(id)) => Some(id),
            _ => { return Err("provider response field is missing or not a string"); },
        };
        return Ok(ProviderResponse {
            text= std.text.join(parts, "\n"),
            value= value,
            calls= calls,
            provider_data= provider_data,
            id= id,
            input_tokens= input_tokens,
            output_tokens= output_tokens,
            stop= stop,
            reason= reason,
        });
    }
}
