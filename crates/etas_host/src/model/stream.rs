//! Transient assistant text observations for a single authorized model request.
use crate::{HostError, HostErrorCode, HostRequestId};
use serde_json::Value;
use std::sync::Arc;

mod anthropic;
mod openai;

pub trait ModelTextSink: std::fmt::Debug + Send + Sync {
    fn text_delta(&self, request: HostRequestId, text: &str);
}

#[derive(Clone, Copy)]
pub(crate) enum StreamProtocol {
    OpenAi,
    Anthropic,
}

pub(crate) struct StreamRequest<'a> {
    pub protocol: StreamProtocol,
    pub id: HostRequestId,
    pub sink: &'a Arc<dyn ModelTextSink>,
    pub timing: Option<&'a super::timing::ModelTimingRecorder>,
    // Once the provider has opened its stream, replaying the request could
    // duplicate visible text or model work.
    pub opened: bool,
}

pub(crate) fn invalid(message: &str) -> HostError {
    HostError::new(HostErrorCode::InvalidResponse, message)
}

pub(crate) struct EventReader {
    line: Vec<u8>,
    data: Vec<u8>,
    skip_lf: bool,
    first_line: bool,
    response: Response,
    done: bool,
}

enum Response {
    OpenAi(openai::Completion),
    Anthropic(anthropic::Message),
}

impl EventReader {
    pub fn new(protocol: StreamProtocol) -> Self {
        Self {
            line: Vec::new(),
            data: Vec::new(),
            skip_lf: false,
            first_line: true,
            done: false,
            response: match protocol {
                StreamProtocol::OpenAi => Response::OpenAi(Default::default()),
                StreamProtocol::Anthropic => Response::Anthropic(Default::default()),
            },
        }
    }

    pub fn push(&mut self, bytes: &[u8], mut publish: impl FnMut(&str)) -> Result<bool, HostError> {
        for &byte in bytes {
            if std::mem::take(&mut self.skip_lf) && byte == b'\n' {
                continue;
            }
            if byte != b'\r' && byte != b'\n' {
                self.line.push(byte);
                continue;
            }
            self.skip_lf = byte == b'\r';
            let line = if std::mem::take(&mut self.first_line) {
                self.line
                    .strip_prefix(&[0xef, 0xbb, 0xbf])
                    .unwrap_or(&self.line)
            } else {
                &self.line
            };
            if line.is_empty() && !self.data.is_empty() {
                self.data.pop();
                if matches!(self.response, Response::OpenAi(_)) && self.data == b"[DONE]" {
                    self.done = true;
                } else {
                    let event: Value = serde_json::from_slice(&self.data)
                        .map_err(|_| invalid("invalid JSON in model stream event"))?;
                    if event.get("error").is_some_and(|e| !e.is_null()) {
                        return Err(HostError::new(
                            HostErrorCode::ProviderRejected,
                            "model provider reported a stream error",
                        ));
                    }
                    match &mut self.response {
                        Response::OpenAi(state) => state.push(event, &mut publish)?,
                        Response::Anthropic(state) => {
                            self.done = state.push(event, &mut publish)?
                        }
                    }
                }
                self.data.clear();
            } else if line == b"data" || line.starts_with(b"data:") {
                let field = line.get(5..).unwrap_or_default();
                self.data
                    .extend_from_slice(field.strip_prefix(b" ").unwrap_or(field));
                self.data.push(b'\n');
            }
            self.line.clear();
            if self.done {
                break;
            }
        }
        Ok(self.done)
    }

    pub fn finish(self) -> Result<Vec<u8>, HostError> {
        if !self.done {
            return Err(invalid("model stream ended before its completion event"));
        }
        let value = match self.response {
            Response::OpenAi(state) => state.finish()?,
            Response::Anthropic(state) => state.finish()?,
        };
        Ok(serde_json::to_vec(&value).expect("JSON model response"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn split_utf8_and_interleaved_tools_preserve_text_usage_and_call_ids() {
        let mut stream = EventReader::new(StreamProtocol::OpenAi);
        let events = [
            json!({"choices":[{"index":0,"delta":{"content":"卡顿","reasoning_content":"private"}}]}),
            json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"a","function":{"name":"first","arguments":"{"}},{"index":1,"id":"b","function":{"name":"second","arguments":"["}}]}}]}),
            json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":1,"function":{"arguments":"]"}},{"index":0,"function":{"arguments":"}"}}]},"finish_reason":"tool_calls"}]}),
            json!({"choices":[],"usage":{"prompt_tokens":2,"completion_tokens":3}}),
        ];
        let mut seen = String::new();
        for event in events {
            for byte in format!("data: {event}\r\n\r\n").bytes() {
                assert!(!stream.push(&[byte], |s| seen.push_str(s)).unwrap());
            }
        }
        assert_eq!(seen, "卡顿");
        assert!(
            stream
                .push(b"data: [DONE]\n\n", |_| unreachable!())
                .unwrap()
        );
        let value: Value = serde_json::from_slice(&stream.finish().unwrap()).unwrap();
        let calls = &value["choices"][0]["message"]["tool_calls"];
        assert_eq!(calls[0]["function"]["arguments"], "{}");
        assert_eq!(calls[1]["id"], "b");
        assert_eq!(value["usage"]["completion_tokens"], 3);
    }

    #[test]
    fn anthropic_only_publishes_text_and_retains_final_usage() {
        let mut stream = EventReader::new(StreamProtocol::Anthropic);
        let mut seen = String::new();
        for event in [
            json!({"type":"message_start","message":{"id":"a","content":[],"usage":{"input_tokens":3}}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"private"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"hello"}}),
            json!({"type":"content_block_stop","index":1}),
            json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":2}}),
            json!({"type":"message_stop"}),
        ] {
            stream
                .push(format!("data: {event}\n\n").as_bytes(), |s| {
                    seen.push_str(s)
                })
                .unwrap();
        }
        assert_eq!(seen, "hello");
        let value: Value = serde_json::from_slice(&stream.finish().unwrap()).unwrap();
        assert_eq!(value["content"][0]["thinking"], "private");
        assert_eq!(value["usage"], json!({"input_tokens":3,"output_tokens":2}));
    }
}
