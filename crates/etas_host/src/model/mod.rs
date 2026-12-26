pub mod anthropic;
pub mod client;
pub mod observation;
pub mod openai;
mod payload_error;
pub mod protocol;
pub mod stream;
pub mod timing;
pub(crate) mod tool_schema;
mod usage;

pub use tool_schema::host_schema_to_json_schema;

pub use anthropic::{
    AnthropicProtocolAdapter, AnthropicProviderRequest, AnthropicProviderResponse,
};
pub use client::ModelClient;
pub use openai::{
    OmlxRequestOptions, OpenAiProtocolAdapter, OpenAiProviderRequest, OpenAiProviderResponse,
    OpenAiTypedOutputEncoding,
};
pub use protocol::{
    ModelAction, ModelAttemptPolicy, ModelContent, ModelCostUsage, ModelMessage, ModelName,
    ModelOptions, ModelOutput, ModelProviderCapabilities, ModelProviderId, ModelRequest,
    ModelResponse, ModelRole, ModelTermination, ModelToolCall, ModelToolChoice, ModelUsage,
};

/// Attach the HTTP status at the adapter boundary, including protocol errors
/// embedded in a successful response after usage has been decoded.
fn with_response_status(
    response: Result<ModelResponse, crate::HostError>,
    status: u16,
) -> Result<ModelResponse, crate::HostError> {
    let annotate = |error: crate::HostError| error.with_detail("status", status.to_string());
    let mut response = response.map_err(annotate)?;
    response.result = response.result.map_err(annotate);
    Ok(response)
}
