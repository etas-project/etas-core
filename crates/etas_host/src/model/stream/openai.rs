use super::invalid;
use crate::HostError;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Completion {
    id: Option<Value>,
    usage: Option<Value>,
    content: String,
    refusal: String,
    reasoning: String,
    details: Vec<Value>,
    tools: BTreeMap<u64, Value>,
    function: Option<Value>,
    finish_reason: Option<Value>,
}

fn append(object: &mut Value, key: &str, fragment: &Value) -> Result<(), HostError> {
    if let Some(fragment) = fragment.get(key).filter(|v| !v.is_null()) {
        let fragment = fragment
            .as_str()
            .ok_or_else(|| invalid("invalid model stream string fragment"))?;
        if object[key].is_null() {
            object[key] = Value::String(String::new());
        }
        if let Value::String(text) = &mut object[key] {
            text.push_str(fragment);
        }
    }
    Ok(())
}

impl Completion {
    pub fn push(&mut self, event: Value, publish: &mut impl FnMut(&str)) -> Result<(), HostError> {
        if let Some(id) = event.get("id") {
            self.id = Some(id.clone());
        }
        if let Some(usage) = event.get("usage").filter(|v| !v.is_null()) {
            self.usage = Some(usage.clone());
        }
        for choice in event["choices"]
            .as_array()
            .ok_or_else(|| invalid("missing streamed chat choices"))?
        {
            if choice["index"].as_u64() != Some(0) {
                continue;
            }
            let delta = &choice["delta"];
            if let Some(text) = delta["content"].as_str().filter(|s| !s.is_empty()) {
                self.content.push_str(text);
                publish(text);
            }
            if let Some(text) = delta["refusal"].as_str() {
                self.refusal.push_str(text);
            }
            if let Some(text) = delta["reasoning_content"].as_str() {
                self.reasoning.push_str(text);
            }
            if let Some(details) = delta["reasoning_details"].as_array() {
                self.details.extend(details.iter().cloned());
            }
            if let Some(calls) = delta["tool_calls"].as_array() {
                for part in calls {
                    let index = part["index"]
                        .as_u64()
                        .ok_or_else(|| invalid("missing streamed tool index"))?;
                    let tool = self
                        .tools
                        .entry(index)
                        .or_insert_with(|| json!({"type":"function","function":{}}));
                    for key in ["id", "type"] {
                        if let Some(value) = part.get(key).filter(|v| !v.is_null()) {
                            tool[key] = value.clone();
                        }
                    }
                    for key in ["name", "arguments"] {
                        append(&mut tool["function"], key, &part["function"])?;
                    }
                }
            }
            if let Some(part) = delta.get("function_call").filter(|v| !v.is_null()) {
                let function = self.function.get_or_insert_with(|| json!({}));
                for key in ["name", "arguments"] {
                    append(function, key, part)?;
                }
            }
            if let Some(reason) = choice.get("finish_reason").filter(|r| !r.is_null()) {
                self.finish_reason = Some(reason.clone());
            }
        }
        Ok(())
    }
    pub fn finish(self) -> Result<Value, HostError> {
        let reason = self
            .finish_reason
            .ok_or_else(|| invalid("streamed chat response missing finish_reason"))?;
        let mut message = json!({"role":"assistant","content":self.content});
        if !self.refusal.is_empty() {
            message["refusal"] = self.refusal.into();
        }
        if !self.reasoning.is_empty() {
            message["reasoning_content"] = self.reasoning.into();
        }
        if !self.details.is_empty() {
            message["reasoning_details"] = self.details.into();
        }
        if !self.tools.is_empty() {
            message["tool_calls"] = Value::Array(self.tools.into_values().collect());
        }
        if let Some(function) = self.function {
            message["function_call"] = function;
        }
        Ok(
            json!({"id":self.id, "usage":self.usage, "choices":[{"message":message,"finish_reason":reason}]}),
        )
    }
}
