use super::invalid;
use crate::HostError;
use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct Message {
    message: Option<Value>,
    blocks: Vec<(Value, String)>,
}
impl Message {
    pub fn push(
        &mut self,
        event: Value,
        publish: &mut impl FnMut(&str),
    ) -> Result<bool, HostError> {
        match event["type"].as_str() {
            Some("message_start") => self.message = Some(event["message"].clone()),
            Some("content_block_start") => {
                if event["index"].as_u64() != Some(self.blocks.len() as u64) {
                    return Err(invalid("unexpected streamed content block index"));
                }
                let block = &event["content_block"];
                if block["type"] == "text"
                    && let Some(text) = block["text"].as_str().filter(|s| !s.is_empty())
                {
                    publish(text);
                }
                self.blocks.push((block.clone(), String::new()));
            }
            Some("content_block_delta") => {
                let index = event["index"]
                    .as_u64()
                    .ok_or_else(|| invalid("missing streamed content block index"))?;
                let (block, tool_input) = self
                    .blocks
                    .get_mut(index as usize)
                    .ok_or_else(|| invalid("unknown streamed content block"))?;
                let delta = &event["delta"];
                let field = match delta["type"].as_str() {
                    Some("text_delta") => "text",
                    Some("thinking_delta") => "thinking",
                    Some("signature_delta") => "signature",
                    Some("input_json_delta") => {
                        tool_input.push_str(
                            delta["partial_json"]
                                .as_str()
                                .ok_or_else(|| invalid("invalid streamed tool fragment"))?,
                        );
                        return Ok(false);
                    }
                    _ => return Ok(false),
                };
                let fragment = delta[field]
                    .as_str()
                    .ok_or_else(|| invalid("invalid streamed content fragment"))?;
                if block[field].is_null() {
                    block[field] = json!("");
                }
                let Value::String(text) = &mut block[field] else {
                    return Err(invalid("invalid streamed content field"));
                };
                text.push_str(fragment);
                if field == "text" && block["type"] == "text" && !fragment.is_empty() {
                    publish(fragment);
                }
            }
            Some("message_delta") => {
                let message = self
                    .message
                    .as_mut()
                    .ok_or_else(|| invalid("missing streamed message start"))?;
                if let Some(fields) = event["delta"].as_object() {
                    for (key, value) in fields {
                        message[key] = value.clone();
                    }
                }
                if let Some(usage) = event["usage"].as_object() {
                    for (key, value) in usage {
                        message["usage"][key] = value.clone();
                    }
                }
            }
            Some("message_stop") => return Ok(true),
            _ => {}
        }
        Ok(false)
    }
    pub fn finish(self) -> Result<Value, HostError> {
        let mut message = self
            .message
            .ok_or_else(|| invalid("missing streamed message start"))?;
        message["content"] = Value::Array(
            self.blocks
                .into_iter()
                .map(|(mut block, arguments)| {
                    if !arguments.is_empty() {
                        if let Ok(input) = serde_json::from_str(&arguments) {
                            block["input"] = input;
                        } else if let Some(fields) = block.as_object_mut() {
                            // Let the ordinary tool decoder report incomplete arguments with its stop reason.
                            fields.remove("input");
                        }
                    }
                    block
                })
                .collect(),
        );
        Ok(message)
    }
}
