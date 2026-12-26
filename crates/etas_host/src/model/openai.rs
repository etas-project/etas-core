use std::{future::Future, pin::Pin};

use serde_json::{Value, json};

#[cfg(test)]
#[path = "openai/response_tests.rs"]
mod response_tests;

use crate::{
    AuthConfig, HostError, HostErrorCode, HostValue, HttpTransport, ModelClient, ModelContent,
    ModelMessage, ModelOutput, ModelProviderCapabilities, ModelRequest, ModelResponse, ModelRole,
    ModelToolCall, ModelToolChoice, ModelUsage, PrivateResolutionPolicy, RetryPolicy,
    TransportTimeoutPolicy, host_json_to_value, host_value_to_json, host_value_to_json_string,
};

use super::tool_schema::{host_schema_to_json_schema, openai_legacy_functions, openai_tools};

const OPENAI_OUTPUT_TOOL: &str = "etas_emit_output";

mod output;
pub use output::OpenAiTypedOutputEncoding;

#[derive(Clone, Debug, PartialEq)]
pub struct OpenAiProviderRequest {
    pub base_url: String,
    pub request: ModelRequest,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OpenAiProviderResponse {
    pub response: ModelResponse,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenAiProtocolAdapter {
    pub base_url: String,
    pub transport: HttpTransport,
    pub dialect: OpenAiProviderDialect,
    pub omlx_options: Option<OmlxRequestOptions>,
    pub typed_output_encoding: Option<OpenAiTypedOutputEncoding>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenAiProviderDialect {
    OpenAiTools,
    LegacyFunctions,
    OmlxCompatible,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OmlxRequestOptions {
    pub enable_thinking: Option<bool>,
}

impl OpenAiProtocolAdapter {
    pub const LOCAL_OMLX_BASE_URL: &'static str = "http://127.0.0.1:8848/v1";

    pub fn new(base_url: impl Into<String>) -> Result<Self, HostError> {
        Self::try_new_with_policy(base_url, PrivateResolutionPolicy::PublicOnly)
    }

    pub fn try_new_with_policy(
        base_url: impl Into<String>,
        policy: PrivateResolutionPolicy,
    ) -> Result<Self, HostError> {
        let base_url = base_url.into();
        Ok(Self {
            transport: HttpTransport::try_new(&base_url, policy)?.with_request_timeout(None),
            base_url,
            dialect: OpenAiProviderDialect::OpenAiTools,
            omlx_options: None,
            typed_output_encoding: None,
        })
    }

    pub fn local_omlx() -> Result<Self, HostError> {
        Self::omlx_compatible(Self::LOCAL_OMLX_BASE_URL)
    }

    pub fn omlx_compatible(base_url: impl Into<String>) -> Result<Self, HostError> {
        let mut adapter =
            Self::try_new_with_policy(base_url, PrivateResolutionPolicy::AllowPrivate)?
                .with_dialect(OpenAiProviderDialect::OmlxCompatible);
        adapter.omlx_options = Some(OmlxRequestOptions::default());
        Ok(adapter)
    }

    pub fn legacy_functions(base_url: impl Into<String>) -> Result<Self, HostError> {
        Ok(Self::new(base_url)?.with_dialect(OpenAiProviderDialect::LegacyFunctions))
    }

    pub fn with_dialect(mut self, dialect: OpenAiProviderDialect) -> Self {
        self.dialect = dialect;
        if !matches!(dialect, OpenAiProviderDialect::OmlxCompatible) {
            self.omlx_options = None;
        }
        self
    }

    pub fn with_omlx_options(mut self, options: OmlxRequestOptions) -> Result<Self, HostError> {
        if !matches!(self.dialect, OpenAiProviderDialect::OmlxCompatible) {
            return Err(HostError::new(
                HostErrorCode::InvalidRequest,
                "oMLX request options require the oMLX-compatible OpenAI dialect",
            ));
        }
        self.omlx_options = Some(options);
        Ok(self)
    }

    pub fn with_typed_output_encoding(
        mut self,
        encoding: OpenAiTypedOutputEncoding,
    ) -> Result<Self, HostError> {
        output::resolve(self.dialect, Some(encoding))?;
        self.typed_output_encoding = Some(encoding);
        Ok(self)
    }

    pub fn effective_typed_output_encoding(&self) -> Result<OpenAiTypedOutputEncoding, HostError> {
        output::resolve(self.dialect, self.typed_output_encoding)
    }

    pub fn provider_capabilities(&self) -> Result<ModelProviderCapabilities, HostError> {
        self.effective_typed_output_encoding()
            .map(output::capabilities)
    }

    pub fn capabilities() -> ModelProviderCapabilities {
        Self::capabilities_for_dialect(OpenAiProviderDialect::OpenAiTools)
    }

    pub fn omlx_capabilities() -> ModelProviderCapabilities {
        Self::capabilities_for_dialect(OpenAiProviderDialect::OmlxCompatible)
    }

    pub fn legacy_capabilities() -> ModelProviderCapabilities {
        Self::capabilities_for_dialect(OpenAiProviderDialect::LegacyFunctions)
    }

    pub fn capabilities_for_dialect(dialect: OpenAiProviderDialect) -> ModelProviderCapabilities {
        output::capabilities(output::default_encoding(dialect))
    }

    pub fn with_auth(mut self, auth: AuthConfig) -> Self {
        self.transport = self.transport.with_auth(auth);
        self
    }

    pub fn with_retry(mut self, retry: RetryPolicy) -> Self {
        self.transport = self.transport.with_retry(retry);
        self
    }

    pub fn with_timeout(mut self, timeout: TransportTimeoutPolicy) -> Self {
        self.transport = self.transport.with_timeout(timeout);
        self
    }

    pub fn encode_request(&self, request: ModelRequest) -> OpenAiProviderRequest {
        OpenAiProviderRequest {
            base_url: self.base_url.clone(),
            request,
        }
    }

    pub fn decode_response(response: OpenAiProviderResponse) -> Result<ModelResponse, HostError> {
        Ok(response.response)
    }

    async fn complete_request(
        &self,
        request: ModelRequest,
        operation: Option<&crate::execution::OperationContext>,
    ) -> Result<ModelResponse, HostError> {
        let id = request.id;
        let budget_deadline = request.budget.deadline()?;
        let transport = match request.options.attempt_policy {
            super::ModelAttemptPolicy::Configured => self.transport.clone(),
            super::ModelAttemptPolicy::Single => {
                self.transport.clone().with_retry(RetryPolicy::none())
            }
        };
        let body = encode_openai_chat_request_with_dialect_body(
            &request,
            self.dialect,
            self.omlx_options.as_ref(),
            self.typed_output_encoding,
        )?;
        let response = transport
            .send_model(
                "/chat/completions",
                body,
                budget_deadline,
                operation,
                super::stream::StreamProtocol::OpenAi,
                &request,
            )
            .await?;
        if !(200..300).contains(&response.status) {
            return Err(HostError::new(
                HostErrorCode::ProviderRejected,
                "OpenAI-compatible endpoint returned an error status",
            )
            .with_detail("status", response.status.to_string()));
        }
        let decode = || {
            super::with_response_status(
                decode_openai_chat_response_observed(
                    id,
                    &response.body,
                    operation.and_then(|op| op.model_observation()),
                ),
                response.status,
            )
        };
        match operation.and_then(|op| op.model_timing()) {
            Some(timing) => timing.decode(decode),
            None => decode(),
        }
    }

    pub async fn complete_scoped(
        &self,
        request: ModelRequest,
        operation: &crate::execution::OperationContext,
    ) -> Result<ModelResponse, HostError> {
        let client = self.clone();
        operation
            .supervise(move |context| async move {
                client.complete_request(request, Some(&context)).await
            })
            .await
    }
}

impl ModelClient for OpenAiProtocolAdapter {
    type Error = HostError;
    type CompleteFuture<'a> =
        Pin<Box<dyn Future<Output = Result<ModelResponse, Self::Error>> + Send + 'a>>;

    fn complete(&self, request: ModelRequest) -> Self::CompleteFuture<'_> {
        Box::pin(async move { self.complete_request(request, None).await })
    }
}

#[cfg(test)]
fn encode_openai_chat_request_with_dialect(
    request: &ModelRequest,
    dialect: OpenAiProviderDialect,
    omlx_options: Option<&OmlxRequestOptions>,
    typed_output_encoding: Option<OpenAiTypedOutputEncoding>,
) -> Result<String, HostError> {
    encode_openai_chat_request_with_dialect_body(
        request,
        dialect,
        omlx_options,
        typed_output_encoding,
    )
    .map(|body| body.to_string())
}

fn encode_openai_chat_request_with_dialect_body(
    request: &ModelRequest,
    dialect: OpenAiProviderDialect,
    omlx_options: Option<&OmlxRequestOptions>,
    typed_output_encoding: Option<OpenAiTypedOutputEncoding>,
) -> Result<Value, HostError> {
    let encoding = output::resolve(dialect, typed_output_encoding)?;
    let require_model_tool =
        !request.tools.is_empty() && !matches!(request.tool_choice, ModelToolChoice::Auto);
    let mut messages = request
        .messages
        .iter()
        .map(encode_openai_message)
        .collect::<Result<Vec<_>, HostError>>()?;
    if let Some(schema) = &request.response_schema
        && !require_model_tool
    {
        messages.insert(0, structured_output_instruction(schema)?);
    }
    let mut body = serde_json::Map::new();
    body.insert("model".to_owned(), Value::String(request.model.0.clone()));
    body.insert("messages".to_owned(), Value::Array(messages));
    if let Some(temperature) = request.options.temperature {
        body.insert(
            "temperature".to_owned(),
            serde_json::Number::from_f64(f64::from(temperature))
                .map(Value::Number)
                .ok_or_else(|| {
                    HostError::new(
                        HostErrorCode::InvalidRequest,
                        "model temperature is not finite",
                    )
                })?,
        );
    }
    if let Some(max_tokens) = request.options.max_output_tokens {
        body.insert(
            "max_tokens".to_owned(),
            Value::Number(serde_json::Number::from(max_tokens)),
        );
    }
    if matches!(dialect, OpenAiProviderDialect::OmlxCompatible)
        && let Some(enable_thinking) = omlx_options.and_then(|options| options.enable_thinking)
    {
        body.insert(
            "chat_template_kwargs".to_owned(),
            json!({ "enable_thinking": enable_thinking }),
        );
    }
    if !request.options.metadata.is_empty() {
        body.insert(
            "metadata".to_owned(),
            metadata_to_json_object(&request.options.metadata)?,
        );
    }
    if request
        .tools
        .iter()
        .any(|tool| tool.tool.name == OPENAI_OUTPUT_TOOL)
    {
        return Err(HostError::new(
            HostErrorCode::InvalidRequest,
            "application tool name is reserved for typed model output",
        ));
    }
    if !request.tools.is_empty() {
        insert_model_tools(&mut body, request, dialect)?;
    }
    if let Some(schema) = &request.response_schema
        && !require_model_tool
    {
        match encoding {
            OpenAiTypedOutputEncoding::JsonSchema => output::insert_format(&mut body, schema)?,
            OpenAiTypedOutputEncoding::OutputTool => {
                output::insert_tool(&mut body, schema, dialect, request.tools.is_empty())?
            }
        }
    }
    Ok(Value::Object(body))
}

fn insert_model_tools(
    body: &mut serde_json::Map<String, Value>,
    request: &ModelRequest,
    dialect: OpenAiProviderDialect,
) -> Result<(), HostError> {
    match dialect {
        OpenAiProviderDialect::OpenAiTools | OpenAiProviderDialect::OmlxCompatible => {
            body.insert("tools".to_owned(), openai_tools(&request.tools)?);
            if let Some(tool_choice) = openai_tool_choice(&request.tool_choice)? {
                body.insert("tool_choice".to_owned(), tool_choice);
            }
        }
        OpenAiProviderDialect::LegacyFunctions => {
            body.insert(
                "functions".to_owned(),
                openai_legacy_functions(&request.tools)?,
            );
            if let Some(function_call) = openai_legacy_function_call(&request.tool_choice)? {
                body.insert("function_call".to_owned(), function_call);
            }
        }
    }
    Ok(())
}

fn openai_tool_choice(choice: &ModelToolChoice) -> Result<Option<Value>, HostError> {
    match choice {
        ModelToolChoice::Auto => Ok(None),
        ModelToolChoice::RequiredAny => Ok(Some(Value::String("required".to_owned()))),
        ModelToolChoice::RequiredTool(name) => {
            if name.is_empty() {
                return Err(HostError::new(
                    HostErrorCode::InvalidRequest,
                    "required model tool choice cannot be empty",
                ));
            }
            Ok(Some(Value::String("required".to_owned())))
        }
    }
}

fn openai_legacy_function_call(choice: &ModelToolChoice) -> Result<Option<Value>, HostError> {
    match choice {
        ModelToolChoice::Auto | ModelToolChoice::RequiredAny => Ok(None),
        ModelToolChoice::RequiredTool(name) => {
            if name.is_empty() {
                return Err(HostError::new(
                    HostErrorCode::InvalidRequest,
                    "required model tool choice cannot be empty",
                ));
            }
            Ok(Some(json!({ "name": name })))
        }
    }
}

fn structured_output_instruction(schema: &crate::HostSchema) -> Result<Value, HostError> {
    Ok(json!({
        "role": "system",
        "content": format!(
            "Return only a JSON value matching this JSON Schema. Do not include markdown, prose, or extra keys. Use plain UTF-8 string text; do not emit Unicode escape sequences.\n{}",
            host_schema_to_json_schema(schema)?
        ),
    }))
}

fn encode_openai_message(message: &ModelMessage) -> Result<Value, HostError> {
    match message.role {
        ModelRole::Tool => {
            let Some(tool_call_id) = &message.tool_call_id else {
                return Err(HostError::new(
                    HostErrorCode::InvalidRequest,
                    "OpenAI-compatible model adapter requires a tool_call_id for tool messages",
                ));
            };
            if !message.tool_calls.is_empty() {
                return Err(HostError::new(
                    HostErrorCode::InvalidRequest,
                    "OpenAI-compatible tool messages cannot carry tool_calls",
                ));
            }
            Ok(json!({
                "role": "tool",
                "tool_call_id": tool_call_id,
                "content": message_text(message)?,
            }))
        }
        role => {
            if message.tool_call_id.is_some() {
                return Err(HostError::new(
                    HostErrorCode::InvalidRequest,
                    "only tool messages may carry a tool_call_id",
                ));
            }
            let mut object = serde_json::Map::new();
            for (namespace, data) in &message.provider_data {
                let data = host_value_to_json(data)?;
                let Some(fields) = data.as_object() else {
                    return Err(HostError::new(
                        HostErrorCode::InvalidRequest,
                        "invalid OpenAI continuation data",
                    ));
                };
                if namespace != "openai.v1" || role != ModelRole::Assistant {
                    return Err(HostError::new(
                        HostErrorCode::InvalidRequest,
                        "unsupported model continuation namespace or role",
                    ));
                }
                for (name, value) in fields {
                    if !matches!(name.as_str(), "reasoning_content" | "reasoning_details") {
                        return Err(HostError::new(
                            HostErrorCode::InvalidRequest,
                            "continuation data cannot override request fields",
                        ));
                    }
                    object.insert(name.clone(), value.clone());
                }
            }
            object.insert(
                "role".to_owned(),
                Value::String(role_text(role)?.to_owned()),
            );
            if message.tool_calls.is_empty() {
                object.insert("content".to_owned(), Value::String(message_text(message)?));
            } else {
                if !matches!(role, ModelRole::Assistant) {
                    return Err(HostError::new(
                        HostErrorCode::InvalidRequest,
                        "only assistant messages may carry tool_calls",
                    ));
                }
                let content = if message.content.is_empty() {
                    Value::Null
                } else {
                    Value::String(message_text(message)?)
                };
                object.insert("content".to_owned(), content);
                object.insert(
                    "tool_calls".to_owned(),
                    Value::Array(
                        message
                            .tool_calls
                            .iter()
                            .map(encode_openai_tool_call)
                            .collect::<Result<Vec<_>, HostError>>()?,
                    ),
                );
            }
            Ok(Value::Object(object))
        }
    }
}

fn encode_openai_tool_call(call: &ModelToolCall) -> Result<Value, HostError> {
    Ok(json!({
        "id": call.id,
        "type": "function",
        "function": {
            "name": call.tool,
            "arguments": host_value_to_json_string(&call.args)?,
        },
    }))
}

pub(crate) fn message_text(message: &ModelMessage) -> Result<String, HostError> {
    message
        .content
        .iter()
        .map(|content| match content {
            ModelContent::Text(text) => Ok(text.clone()),
            ModelContent::Value(value) => host_value_to_json_string(value),
        })
        .collect::<Result<Vec<String>, HostError>>()
        .map(|parts| parts.join("\n"))
}

pub(crate) fn role_text(role: ModelRole) -> Result<&'static str, HostError> {
    match role {
        ModelRole::System => Ok("system"),
        ModelRole::User => Ok("user"),
        ModelRole::Assistant => Ok("assistant"),
        ModelRole::Tool => Err(HostError::new(
            HostErrorCode::InvalidRequest,
            "tool role cannot be encoded without protocol-specific tool call metadata",
        )),
    }
}

fn metadata_to_json_object(entries: &[(String, HostValue)]) -> Result<Value, HostError> {
    let mut seen = std::collections::BTreeSet::new();
    let mut object = serde_json::Map::new();
    for (name, value) in entries {
        if !seen.insert(name) {
            return Err(HostError::new(
                HostErrorCode::InvalidRequest,
                "model metadata contains duplicate key",
            )
            .with_detail("key", name));
        }
        object.insert(name.clone(), host_value_to_json(value)?);
    }
    Ok(Value::Object(object))
}

#[cfg(test)]
fn decode_openai_chat_response(
    id: crate::HostRequestId,
    body: &str,
) -> Result<ModelResponse, HostError> {
    decode_openai_chat_response_observed(id, body, None)
}

fn decode_openai_chat_response_observed(
    id: crate::HostRequestId,
    body: &str,
    observation: Option<&super::observation::ModelObservation>,
) -> Result<ModelResponse, HostError> {
    let value = serde_json::from_str::<Value>(body).map_err(|error| {
        HostError::new(
            HostErrorCode::InvalidResponse,
            "OpenAI-compatible response is not valid JSON",
        )
        .with_detail("error", error.to_string())
    })?;
    if let Some(obs) = observation {
        obs.observe_usage(&value);
    }
    Ok(ModelResponse {
        id,
        usage: decode_openai_usage(&value)?,
        result: decode_openai_output(&value),
    })
}

fn decode_openai_output(value: &Value) -> Result<ModelOutput, HostError> {
    let choice = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .ok_or_else(|| {
            HostError::new(
                HostErrorCode::InvalidResponse,
                "OpenAI-compatible response is missing choices[0]",
            )
        })?;
    let reason = choice
        .get("finish_reason")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            HostError::new(
                HostErrorCode::InvalidResponse,
                "OpenAI-compatible response is missing a non-null finish_reason",
            )
        })?;
    let mut termination = match reason {
        "stop" | "tool_calls" | "function_call" => crate::ModelTermination::Complete,
        "length" => crate::ModelTermination::Truncated,
        "content_filter" => crate::ModelTermination::Refused("content_filter".into()),
        _ => {
            return Err(HostError::new(
                HostErrorCode::InvalidResponse,
                "OpenAI-compatible response has an unknown finish_reason",
            ));
        }
    };
    let message = choice
        .get("message")
        .filter(|message| message.is_object())
        .ok_or_else(|| {
            HostError::new(
                HostErrorCode::InvalidResponse,
                "OpenAI-compatible response is missing choices[0].message",
            )
        })?;
    if let Some(refusal) = message.get("refusal").filter(|value| !value.is_null()) {
        termination = crate::ModelTermination::Refused(
            refusal
                .as_str()
                .ok_or_else(|| {
                    HostError::new(
                        HostErrorCode::InvalidResponse,
                        "OpenAI-compatible refusal is not text",
                    )
                })?
                .to_owned(),
        );
    }
    let has_tools = message
        .get("tool_calls")
        .and_then(Value::as_array)
        .is_some_and(|calls| !calls.is_empty());
    let has_function = message
        .get("function_call")
        .is_some_and(|value| !value.is_null());
    if reason == "stop" && (has_tools || has_function) {
        return Err(HostError::new(
            HostErrorCode::InvalidResponse,
            "OpenAI-compatible finish_reason does not match its message payload",
        ));
    }
    let mut content = match message.get("content") {
        Some(Value::String(content)) if !content.is_empty() => {
            vec![ModelContent::Text(content.clone())]
        }
        Some(Value::String(_)) | Some(Value::Null) | None => Vec::new(),
        Some(_) => {
            return Err(HostError::new(
                HostErrorCode::InvalidResponse,
                "OpenAI-compatible response message content is not a string",
            ));
        }
    };
    let (structured_content, tool_calls) = if termination == crate::ModelTermination::Complete {
        let decoded = if (reason == "tool_calls" && !has_tools)
            || (reason == "function_call" && !has_function)
        {
            Err(super::payload_error::ModelPayloadError::from(
                HostError::new(
                    HostErrorCode::InvalidResponse,
                    "model requested tools without a nonempty tool-call payload",
                ),
            ))
        } else {
            decode_openai_tool_calls(message)
        };
        match decoded {
            Ok(decoded) => decoded,
            Err(error) => {
                termination = error.into();
                (Vec::new(), Vec::new())
            }
        }
    } else {
        (Vec::new(), Vec::new())
    };
    content.extend(structured_content);
    if content.is_empty()
        && tool_calls.is_empty()
        && termination == crate::ModelTermination::Complete
    {
        return Err(HostError::new(
            HostErrorCode::InvalidResponse,
            "OpenAI-compatible response contained no assistant content or tool calls",
        ));
    }
    Ok(ModelOutput {
        message: ModelMessage {
            provider_data: {
                let fields = ["reasoning_content", "reasoning_details"]
                    .into_iter()
                    .filter_map(|name| {
                        message
                            .get(name)
                            .filter(|value| !value.is_null())
                            .map(|value| (name, value))
                    })
                    .map(|(name, value)| Ok((name.into(), host_json_to_value(value.clone())?)))
                    .collect::<Result<Vec<_>, HostError>>()?;
                if fields.is_empty() {
                    Vec::new()
                } else {
                    vec![("openai.v1".into(), HostValue::Record(fields))]
                }
            },
            role: ModelRole::Assistant,
            content,
            tool_call_id: None,
            tool_calls,
        },
        termination,
        provider_request_id: value
            .get("id")
            .filter(|id| !id.is_null())
            .map(|_| required_string(value, "id"))
            .transpose()?,
    })
}

fn decode_openai_tool_calls(
    message: &Value,
) -> Result<(Vec<ModelContent>, Vec<ModelToolCall>), super::payload_error::ModelPayloadError> {
    if message
        .get("tool_calls")
        .is_some_and(|value| !value.is_null())
        && message
            .get("function_call")
            .is_some_and(|value| !value.is_null())
    {
        return Err(HostError::new(
            HostErrorCode::InvalidResponse,
            "OpenAI-compatible response contains both tool_calls and function_call",
        )
        .into());
    }
    let Some(tool_calls) = message.get("tool_calls").filter(|value| !value.is_null()) else {
        if let Some(function_call) = message
            .get("function_call")
            .filter(|value| !value.is_null())
        {
            return decode_openai_legacy_function_call(function_call);
        }
        return Ok((Vec::new(), Vec::new()));
    };
    let tool_calls = tool_calls.as_array().ok_or_else(|| {
        HostError::new(
            HostErrorCode::InvalidResponse,
            "OpenAI-compatible response tool_calls field is not an array",
        )
    })?;
    let mut structured = Vec::new();
    let mut decoded = Vec::new();
    for call in tool_calls {
        let id = required_string(call, "id")?;
        let function = call.get("function").ok_or_else(|| {
            HostError::new(
                HostErrorCode::InvalidResponse,
                "OpenAI-compatible tool call is missing function object",
            )
        })?;
        let tool = required_string(function, "name")?;
        let payload_error = |error| {
            super::payload_error::ModelPayloadError::for_tool(&tool, OPENAI_OUTPUT_TOOL, error)
        };
        let arguments = required_string(function, "arguments").map_err(payload_error)?;
        let args_json = serde_json::from_str::<Value>(&arguments)
            .map_err(|error| {
                HostError::new(
                    HostErrorCode::InvalidResponse,
                    "OpenAI-compatible tool call arguments are not valid JSON",
                )
                .with_detail("error", error.to_string())
            })
            .map_err(payload_error)?;
        if tool == OPENAI_OUTPUT_TOOL {
            structured.push(ModelContent::Value(
                host_json_to_value(args_json).map_err(payload_error)?,
            ));
        } else {
            decoded.push(ModelToolCall {
                id,
                tool,
                args: host_json_to_value(args_json)?,
            });
        }
    }
    Ok((structured, decoded))
}

fn decode_openai_legacy_function_call(
    function_call: &Value,
) -> Result<(Vec<ModelContent>, Vec<ModelToolCall>), super::payload_error::ModelPayloadError> {
    let tool = required_string(function_call, "name")?;
    let payload_error =
        |error| super::payload_error::ModelPayloadError::for_tool(&tool, OPENAI_OUTPUT_TOOL, error);
    let arguments = required_string(function_call, "arguments").map_err(payload_error)?;
    let args_json = serde_json::from_str::<Value>(&arguments)
        .map_err(|error| {
            HostError::new(
                HostErrorCode::InvalidResponse,
                "OpenAI-compatible function_call arguments are not valid JSON",
            )
            .with_detail("error", error.to_string())
        })
        .map_err(payload_error)?;
    if tool == OPENAI_OUTPUT_TOOL {
        Ok((
            vec![ModelContent::Value(
                host_json_to_value(args_json).map_err(payload_error)?,
            )],
            Vec::new(),
        ))
    } else {
        Ok((
            Vec::new(),
            vec![ModelToolCall {
                id: "function-call-1".to_owned(),
                tool,
                args: host_json_to_value(args_json)?,
            }],
        ))
    }
}

fn decode_openai_usage(value: &Value) -> Result<Option<ModelUsage>, HostError> {
    super::usage::decode(value, "prompt_tokens", "completion_tokens")
}

fn required_string(object: &Value, field: &'static str) -> Result<String, HostError> {
    object
        .get(field)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| {
            HostError::new(
                HostErrorCode::InvalidResponse,
                "provider response field is missing or not a string",
            )
            .with_detail("field", field)
        })
}

#[cfg(test)]
mod tests {
    use crate::{
        AuthorityContext, ExecutionBudget, HostFieldSchema, HostRequestId, HostSchema, HostValue,
        ModelName, ModelOptions, SandboxPolicy, TraceContext, TraceId,
    };

    use super::*;

    fn typed_request() -> ModelRequest {
        ModelRequest {
            action: crate::ModelAction::Infer,
            id: HostRequestId(1),
            provider: None,
            model: ModelName("test-model".to_owned()),
            messages: vec![ModelMessage {
                provider_data: Vec::new(),
                role: ModelRole::User,
                content: vec![ModelContent::Text("emit output".to_owned())],
                tool_call_id: None,
                tool_calls: Vec::new(),
            }],
            tools: Vec::new(),
            tool_choice: Default::default(),
            response_schema: Some(HostSchema::Record(vec![HostFieldSchema {
                name: "summary".to_owned(),
                schema: HostSchema::String,
                optional: false,
            }])),
            policy_ref: None,
            options: ModelOptions::default(),
            authority: AuthorityContext {
                grants: Vec::new(),
                approvals: Vec::new(),
                sandbox: SandboxPolicy::deny_all(),
                policy: Default::default(),
            },
            trace: TraceContext::root(TraceId(1)),
            budget: ExecutionBudget::default(),
        }
    }

    #[tokio::test]
    async fn streamed_text_arrives_before_provider_finishes_the_request() {
        use crate::{
            execution::ExecutionScope,
            model::{stream::ModelTextSink, timing::ModelTimingRecorder},
        };
        use std::{sync::Arc, time::Duration};
        use tokio::{
            io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
            net::TcpListener,
            sync::mpsc,
            time::timeout,
        };

        #[derive(Debug)]
        struct Reader(mpsc::UnboundedSender<(HostRequestId, String)>);
        impl ModelTextSink for Reader {
            fn text_delta(&self, id: HostRequestId, text: &str) {
                self.0.send((id, text.into())).unwrap();
            }
        }

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let adapter = OpenAiProtocolAdapter::try_new_with_policy(
            format!("http://{}", listener.local_addr().unwrap()),
            PrivateResolutionPolicy::AllowPrivate,
        )
        .unwrap();
        let mut request = typed_request();
        request.response_schema = None;
        let id = request.id;
        let scope = ExecutionScope::new();
        let operation = scope
            .register(None, Some(id), request.trace.clone())
            .unwrap();
        operation.begin_dispatch().unwrap();
        let (send, mut deltas) = mpsc::unbounded_channel();
        let timing = ModelTimingRecorder::new(std::time::Instant::now());
        let observation = Arc::new(crate::model::observation::ModelObservation::default());
        let ctx = operation
            .context()
            .clone()
            .with_model_text(Arc::new(Reader(send)))
            .with_model_observation(observation.clone())
            .with_model_timing(timing.clone());
        let mut call = tokio::spawn(async move { adapter.complete_scoped(request, &ctx).await });
        let (socket, _) = tokio::select! {
            connection = listener.accept() => connection.unwrap(),
            result = &mut call => panic!("request ended before reaching the test server: {result:?}"),
        };
        let mut peer = BufReader::new(socket);
        let mut line = String::new();
        let mut length = 0;
        loop {
            line.clear();
            assert!(peer.read_line(&mut line).await.unwrap() > 0);
            if line == "\r\n" {
                break;
            }
            if let Some((key, value)) = line.split_once(':')
                && key.eq_ignore_ascii_case("content-length")
            {
                length = value.trim().parse().unwrap();
            }
        }
        let mut request = vec![0; length];
        peer.read_exact(&mut request).await.unwrap();
        assert_eq!(
            observation.request(),
            Some((request.len(), blake3::hash(&request)))
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&request).unwrap()["stream"],
            true
        );
        peer.get_mut().write_all("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"卡顿发生在\"}}]}\n\n".as_bytes()).await.unwrap();
        assert_eq!(
            timeout(Duration::from_secs(3), deltas.recv())
                .await
                .unwrap(),
            Some((id, "卡顿发生在".into()))
        );
        assert!(!call.is_finished());
        peer.get_mut().write_all("data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"文本换行阶段\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n".as_bytes()).await.unwrap();
        drop(peer);
        let output = call.await.unwrap().unwrap().result.unwrap();
        assert_eq!(
            output.message.content,
            vec![ModelContent::Text("卡顿发生在文本换行阶段".into())]
        );
        assert_eq!(deltas.recv().await, Some((id, "文本换行阶段".into())));
        let timing = timing.completion_dispatched();
        assert_eq!(timing.attempts.len(), 1);
        assert!(timing.first_text_us.is_some());
        assert_eq!(observation.http_status(), Some(200));
        operation
            .complete(crate::execution::ExternalOutcome::Confirmed, vec![])
            .unwrap();
    }

    #[test]
    fn typed_output_does_not_combine_output_tool_and_json_schema_encodings() {
        for dialect in [
            OpenAiProviderDialect::OpenAiTools,
            OpenAiProviderDialect::OmlxCompatible,
        ] {
            let body =
                encode_openai_chat_request_with_dialect(&typed_request(), dialect, None, None)
                    .unwrap();
            let body: Value = serde_json::from_str(&body).unwrap();
            assert!(
                !(body.get("tools").is_some() && body.get("response_format").is_some()),
                "{dialect:?}: {body}"
            );
            assert!(body.get("tools").is_none());
            assert!(body.get("tool_choice").is_none());
            assert_eq!(body["response_format"]["type"], "json_schema");
            assert_eq!(body["response_format"]["json_schema"]["strict"], true);
            assert_eq!(
                body["response_format"]["json_schema"]["schema"]["properties"]["summary"]["type"],
                "string"
            );
        }
    }

    #[test]
    fn openai_request_for_typed_output_uses_forced_output_tool() {
        let request = typed_request();
        let body = encode_openai_chat_request_with_dialect(
            &request,
            OpenAiProviderDialect::OpenAiTools,
            None,
            Some(OpenAiTypedOutputEncoding::OutputTool),
        )
        .expect("request should encode");
        let body: Value = serde_json::from_str(&body).expect("encoded request should be JSON");
        assert_eq!(body["messages"][0]["role"], "system");
        assert!(
            body["messages"][0]["content"]
                .as_str()
                .is_some_and(|content| content.contains("JSON Schema"))
        );
        assert_eq!(body["tools"][0]["function"]["name"], OPENAI_OUTPUT_TOOL);
        assert_eq!(body["tool_choice"]["function"]["name"], OPENAI_OUTPUT_TOOL);
        assert_eq!(
            body["tools"][0]["function"]["parameters"]["properties"]["summary"]["type"],
            "string"
        );
        assert!(body.get("response_format").is_none());
        assert!(body.get("chat_template_kwargs").is_none());
    }

    #[test]
    fn typed_output_encoding_is_explicit_and_matches_effective_capabilities() {
        for dialect in [
            OpenAiProviderDialect::OpenAiTools,
            OpenAiProviderDialect::OmlxCompatible,
            OpenAiProviderDialect::LegacyFunctions,
        ] {
            for encoding in [
                OpenAiTypedOutputEncoding::JsonSchema,
                OpenAiTypedOutputEncoding::OutputTool,
            ] {
                let adapter = OpenAiProtocolAdapter::new("https://api.example.com/v1")
                    .unwrap()
                    .with_dialect(dialect)
                    .with_typed_output_encoding(encoding);
                if dialect == OpenAiProviderDialect::LegacyFunctions
                    && encoding == OpenAiTypedOutputEncoding::JsonSchema
                {
                    assert_eq!(adapter.unwrap_err().code, HostErrorCode::InvalidRequest);
                    assert!(
                        encode_openai_chat_request_with_dialect(
                            &typed_request(),
                            dialect,
                            None,
                            Some(encoding)
                        )
                        .is_err()
                    );
                    continue;
                }
                let adapter = adapter.unwrap();
                assert_eq!(adapter.effective_typed_output_encoding().unwrap(), encoding);
                let caps = adapter.provider_capabilities().unwrap();
                assert_eq!(
                    caps.supports_json_schema_response_format,
                    encoding == OpenAiTypedOutputEncoding::JsonSchema
                );
                assert_eq!(
                    caps.supports_forced_tool_output,
                    encoding == OpenAiTypedOutputEncoding::OutputTool
                );
                let body = encode_openai_chat_request_with_dialect(
                    &typed_request(),
                    dialect,
                    None,
                    Some(encoding),
                )
                .unwrap();
                let body: Value = serde_json::from_str(&body).unwrap();
                assert_eq!(
                    body.get("response_format").is_some(),
                    encoding == OpenAiTypedOutputEncoding::JsonSchema
                );
                if encoding == OpenAiTypedOutputEncoding::OutputTool {
                    let (key, choice, name) = if dialect == OpenAiProviderDialect::LegacyFunctions {
                        ("functions", "function_call", &body["functions"][0]["name"])
                    } else {
                        (
                            "tools",
                            "tool_choice",
                            &body["tools"][0]["function"]["name"],
                        )
                    };
                    assert_eq!(body[key].as_array().unwrap().len(), 1);
                    assert!(body.get(choice).is_some());
                    assert_eq!(name, OPENAI_OUTPUT_TOOL);
                } else {
                    assert!(body.get("tools").is_none());
                    assert!(body.get("functions").is_none());
                    assert_eq!(body["response_format"]["json_schema"]["strict"], true);
                }
            }
        }
        for value in ["", "both", "plain-json", "JSON_SCHEMA"] {
            assert_eq!(
                value.parse::<OpenAiTypedOutputEncoding>().unwrap_err().code,
                HostErrorCode::InvalidRequest
            );
        }
        for mode in [
            OpenAiTypedOutputEncoding::JsonSchema,
            OpenAiTypedOutputEncoding::OutputTool,
        ] {
            assert_eq!(
                mode.as_str().parse::<OpenAiTypedOutputEncoding>().unwrap(),
                mode
            );
        }
    }

    #[test]
    fn typed_output_tool_coexists_with_application_tools_without_a_second_encoding() {
        let mut request = typed_request();
        request.tools.push(crate::ToolSchema {
            tool: crate::ToolRef::anonymous_test("lookup"),
            input: HostSchema::String,
            output: Some(HostSchema::String),
        });
        for dialect in [
            OpenAiProviderDialect::OpenAiTools,
            OpenAiProviderDialect::OmlxCompatible,
        ] {
            let body = encode_openai_chat_request_with_dialect(
                &request,
                dialect,
                None,
                Some(OpenAiTypedOutputEncoding::OutputTool),
            )
            .unwrap();
            let body: Value = serde_json::from_str(&body).unwrap();
            assert_eq!(body["tools"].as_array().unwrap().len(), 2);
            assert_eq!(body["tools"][0]["function"]["name"], "lookup");
            assert_eq!(body["tools"][1]["function"]["name"], OPENAI_OUTPUT_TOOL);
            assert_eq!(body["tool_choice"], "required");
            assert!(body.get("response_format").is_none());
        }
        assert!(
            encode_openai_chat_request_with_dialect(
                &request,
                OpenAiProviderDialect::LegacyFunctions,
                None,
                Some(OpenAiTypedOutputEncoding::OutputTool)
            )
            .is_err()
        );
        request.tools[0].tool.name = OPENAI_OUTPUT_TOOL.into();
        for encoding in [
            OpenAiTypedOutputEncoding::JsonSchema,
            OpenAiTypedOutputEncoding::OutputTool,
        ] {
            assert_eq!(
                encode_openai_chat_request_with_dialect(
                    &request,
                    OpenAiProviderDialect::OpenAiTools,
                    None,
                    Some(encoding)
                )
                .unwrap_err()
                .code,
                HostErrorCode::InvalidRequest
            );
        }
    }

    #[test]
    fn omlx_request_encodes_explicit_thinking_control() {
        let request = ModelRequest {
            action: crate::ModelAction::Infer,
            id: HostRequestId(1),
            provider: None,
            model: ModelName("qwen-thinking-model".to_owned()),
            messages: vec![ModelMessage {
                provider_data: Vec::new(),
                role: ModelRole::User,
                content: vec![ModelContent::Text("reply briefly".to_owned())],
                tool_call_id: None,
                tool_calls: Vec::new(),
            }],
            tools: Vec::new(),
            tool_choice: Default::default(),
            response_schema: None,
            policy_ref: None,
            options: ModelOptions::default(),
            authority: AuthorityContext {
                grants: Vec::new(),
                approvals: Vec::new(),
                sandbox: SandboxPolicy::deny_all(),
                policy: Default::default(),
            },
            trace: TraceContext::root(TraceId(1)),
            budget: ExecutionBudget::default(),
        };

        let body = encode_openai_chat_request_with_dialect(
            &request,
            OpenAiProviderDialect::OmlxCompatible,
            Some(&OmlxRequestOptions {
                enable_thinking: Some(false),
            }),
            None,
        )
        .expect("oMLX request should encode");
        let body: Value = serde_json::from_str(&body).expect("encoded request should be JSON");
        assert_eq!(body["chat_template_kwargs"]["enable_thinking"], false);

        let body = encode_openai_chat_request_with_dialect(
            &request,
            OpenAiProviderDialect::OmlxCompatible,
            Some(&OmlxRequestOptions::default()),
            None,
        )
        .expect("oMLX request without an override should encode");
        let body: Value = serde_json::from_str(&body).expect("encoded request should be JSON");
        assert!(body.get("chat_template_kwargs").is_none());
    }

    #[test]
    fn openai_dialect_rejects_omlx_request_options() {
        let error = OpenAiProtocolAdapter::new("https://api.example.com/v1")
            .expect("public endpoint should be valid")
            .with_omlx_options(OmlxRequestOptions {
                enable_thinking: Some(false),
            })
            .expect_err("oMLX options must not be accepted by the OpenAI dialect");

        assert_eq!(error.code, HostErrorCode::InvalidRequest);
    }

    #[test]
    fn openai_request_for_required_tool_choice_names_tool() {
        let request = ModelRequest {
            action: crate::ModelAction::Infer,
            id: HostRequestId(1),
            provider: None,
            model: ModelName("test-model".to_owned()),
            messages: vec![ModelMessage {
                provider_data: Vec::new(),
                role: ModelRole::User,
                content: vec![ModelContent::Text("use the tool".to_owned())],
                tool_call_id: None,
                tool_calls: Vec::new(),
            }],
            tools: vec![crate::ToolSchema {
                tool: crate::ToolRef::anonymous_test("host.echo"),
                input: HostSchema::Record(vec![HostFieldSchema {
                    name: "message".to_owned(),
                    schema: HostSchema::String,
                    optional: false,
                }]),
                output: Some(HostSchema::String),
            }],
            tool_choice: ModelToolChoice::RequiredTool("host.echo".to_owned()),
            response_schema: Some(HostSchema::Record(vec![HostFieldSchema {
                name: "summary".to_owned(),
                schema: HostSchema::String,
                optional: false,
            }])),
            policy_ref: None,
            options: ModelOptions::default(),
            authority: AuthorityContext {
                grants: Vec::new(),
                approvals: Vec::new(),
                sandbox: SandboxPolicy::deny_all(),
                policy: Default::default(),
            },
            trace: TraceContext::root(TraceId(1)),
            budget: ExecutionBudget::default(),
        };

        let body = encode_openai_chat_request_with_dialect(
            &request,
            OpenAiProviderDialect::OpenAiTools,
            None,
            None,
        )
        .expect("request should encode");
        let body: Value = serde_json::from_str(&body).expect("encoded request should be JSON");
        assert_eq!(body["messages"][0]["role"], "user");
        assert_eq!(body["tools"][0]["function"]["name"], "host.echo");
        assert!(body.get("functions").is_none());
        assert_eq!(body["tool_choice"], "required");
        assert!(body.get("function_call").is_none());
        assert!(body.get("response_format").is_none());
    }

    #[test]
    fn legacy_function_dialect_does_not_emit_openai_tools() {
        let request = ModelRequest {
            action: crate::ModelAction::Infer,
            id: HostRequestId(1),
            provider: None,
            model: ModelName("test-model".to_owned()),
            messages: vec![ModelMessage {
                provider_data: Vec::new(),
                role: ModelRole::User,
                content: vec![ModelContent::Text("use the tool".to_owned())],
                tool_call_id: None,
                tool_calls: Vec::new(),
            }],
            tools: vec![crate::ToolSchema {
                tool: crate::ToolRef::anonymous_test("host.echo"),
                input: HostSchema::Record(vec![HostFieldSchema {
                    name: "message".to_owned(),
                    schema: HostSchema::String,
                    optional: false,
                }]),
                output: Some(HostSchema::String),
            }],
            tool_choice: ModelToolChoice::RequiredTool("host.echo".to_owned()),
            response_schema: None,
            policy_ref: None,
            options: ModelOptions::default(),
            authority: AuthorityContext {
                grants: Vec::new(),
                approvals: Vec::new(),
                sandbox: SandboxPolicy::deny_all(),
                policy: Default::default(),
            },
            trace: TraceContext::root(TraceId(1)),
            budget: ExecutionBudget::default(),
        };

        let body = encode_openai_chat_request_with_dialect(
            &request,
            OpenAiProviderDialect::LegacyFunctions,
            None,
            None,
        )
        .expect("legacy request should encode");
        let body: Value = serde_json::from_str(&body).expect("encoded request should be JSON");
        assert!(body.get("tools").is_none());
        assert!(body.get("tool_choice").is_none());
        assert_eq!(body["functions"][0]["name"], "host.echo");
        assert_eq!(body["function_call"]["name"], "host.echo");
    }

    #[test]
    fn openai_output_tool_call_decodes_to_structured_model_content() {
        let body = json!({
            "choices": [{
                "finish_reason": "tool_calls",
                "message": {
                    "role": "assistant",
                    "content": null,
                    "tool_calls": [{
                        "id": "out-1",
                        "type": "function",
                        "function": {
                            "name": OPENAI_OUTPUT_TOOL,
                            "arguments": r#"{"summary":"done"}"#,
                        },
                    }],
                },
            }],
        })
        .to_string();

        let response =
            decode_openai_chat_response(HostRequestId(7), &body).expect("response decodes");
        let response = response.result.expect("complete output");
        assert!(response.message.tool_calls.is_empty());
        assert_eq!(
            response.message.content,
            vec![ModelContent::Value(HostValue::Json(
                crate::HostJsonValue::Object(vec![(
                    "summary".to_owned(),
                    crate::HostJsonValue::String("done".to_owned())
                )])
            ))]
        );
    }

    #[test]
    fn openai_legacy_function_call_decodes_to_tool_call() {
        let body = json!({
            "choices": [{
                "finish_reason": "function_call",
                "message": {
                    "role": "assistant",
                    "content": null,
                    "function_call": {
                        "name": "host.echo",
                        "arguments": r#"{"message":"hello"}"#,
                    },
                },
            }],
        })
        .to_string();

        let response =
            decode_openai_chat_response(HostRequestId(7), &body).expect("response decodes");
        let response = response.result.expect("complete output");
        assert_eq!(response.message.tool_calls.len(), 1);
        assert_eq!(response.message.tool_calls[0].id, "function-call-1");
        assert_eq!(response.message.tool_calls[0].tool, "host.echo");
    }
}
