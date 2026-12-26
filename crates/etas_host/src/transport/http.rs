use std::{net::SocketAddr, time::Duration};

use reqwest::{
    Client, Method,
    header::{HeaderName, HeaderValue},
};
use tokio::time::Instant;

use crate::{
    AuthConfig, HostError, HostErrorCode, PrivateResolutionPolicy, RetryPolicy,
    TransportTimeoutPolicy,
};

use crate::model::{
    stream::{EventReader, StreamRequest},
    timing::HttpAttempt,
};

use super::{TransportEndpointAuthority, TransportEndpointResolver};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpTransport {
    authority: TransportEndpointAuthority,
    pub auth: AuthConfig,
    pub timeout: TransportTimeoutPolicy,
    request_timeout: RequestTimeout,
    pub retry: RetryPolicy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RequestTimeout {
    Policy,
    Override(Option<Duration>),
}

impl HttpTransport {
    pub fn try_new(
        base_url: impl AsRef<str>,
        private_resolution: PrivateResolutionPolicy,
    ) -> Result<Self, HostError> {
        Ok(Self {
            authority: TransportEndpointAuthority::try_new(base_url, private_resolution)?,
            auth: AuthConfig::None,
            timeout: TransportTimeoutPolicy::default(),
            request_timeout: RequestTimeout::Policy,
            retry: RetryPolicy::none(),
        })
    }

    pub fn base_url(&self) -> &str {
        self.authority.base_url()
    }

    pub fn with_auth(mut self, auth: AuthConfig) -> Self {
        self.auth = auth;
        self
    }

    pub fn with_timeout(mut self, timeout: TransportTimeoutPolicy) -> Self {
        self.timeout = timeout;
        self.request_timeout = RequestTimeout::Policy;
        self
    }

    /// Set the connection limit independently of the request's total duration.
    pub fn try_with_connect_timeout_millis(mut self, millis: u64) -> Result<Self, HostError> {
        self.timeout.set_connect_timeout_millis(millis)?;
        Ok(self)
    }

    /// Override the total time for a request including all attempts. With
    /// `None`, only the caller's outer deadline and cancellation apply.
    pub fn with_request_timeout(mut self, timeout: Option<Duration>) -> Self {
        self.request_timeout = RequestTimeout::Override(timeout);
        self
    }

    pub fn request_timeout(&self) -> Option<Duration> {
        match self.request_timeout {
            RequestTimeout::Policy => Some(self.timeout.request_deadline()),
            RequestTimeout::Override(timeout) => timeout,
        }
    }

    pub fn with_retry(mut self, retry: RetryPolicy) -> Self {
        self.retry = retry;
        self
    }

    pub async fn send_json(&self, path: &str, body: String) -> Result<HttpResponse, HostError> {
        self.send_json_with_deadline(path, body, None).await
    }

    pub async fn send_json_with_deadline(
        &self,
        path: &str,
        body: String,
        outer_deadline: Option<Instant>,
    ) -> Result<HttpResponse, HostError> {
        self.send_json_inner(path, body, outer_deadline, None, None)
            .await
    }

    pub async fn send_json_scoped(
        &self,
        path: &str,
        body: String,
        outer_deadline: Option<Instant>,
        operation: &crate::execution::OperationContext,
    ) -> Result<HttpResponse, HostError> {
        self.send_json_inner(path, body, outer_deadline, Some(operation), None)
            .await
    }

    pub(crate) async fn send_model(
        &self,
        path: &str,
        mut body: serde_json::Value,
        deadline: Option<Instant>,
        operation: Option<&crate::execution::OperationContext>,
        protocol: crate::model::stream::StreamProtocol,
        request: &crate::ModelRequest,
    ) -> Result<HttpResponse, HostError> {
        let mut stream = operation.and_then(|op| {
            let sink = op
                .model_text()
                .filter(|_| request.response_schema.is_none())?;
            body["stream"] = true.into();
            if matches!(protocol, crate::model::stream::StreamProtocol::OpenAi) {
                body["stream_options"] = serde_json::json!({"include_usage": true});
            }
            Some(StreamRequest {
                protocol,
                id: request.id,
                sink,
                timing: op.model_timing(),
                opened: false,
            })
        });
        let body = body.to_string();
        let observation = operation.and_then(|op| op.model_observation());
        if let Some(obs) = observation {
            obs.request
                .get_or_init(|| (body.len(), blake3::hash(body.as_bytes())));
        }
        let response = self
            .send_json_inner(path, body, deadline, operation, stream.as_mut())
            .await?;
        if let Some(obs) = observation {
            obs.status.get_or_init(|| response.status);
        }
        Ok(response)
    }

    async fn send_json_inner(
        &self,
        path: &str,
        body: String,
        outer_deadline: Option<Instant>,
        operation: Option<&crate::execution::OperationContext>,
        mut stream: Option<&mut StreamRequest<'_>>,
    ) -> Result<HttpResponse, HostError> {
        if self.retry.attempts == 0 {
            return Err(HostError::new(
                HostErrorCode::InvalidRequest,
                "HTTP retry policy must attempt each request at least once",
            ));
        }
        let deadline = self.effective_deadline(outer_deadline);
        let mut last_error = None;
        for attempt in 0..self.retry.attempts {
            let registration = operation
                .map(|operation| operation.register_work())
                .transpose()?;
            if let Some(registration) = &registration {
                registration.begin_dispatch()?;
            }
            let attempt_context = registration
                .as_ref()
                .map(|registration| registration.context());
            let timing = operation
                .and_then(|op| op.model_timing())
                .map(|recorder| recorder.begin_attempt());
            let result = self
                .send_once_before(
                    HttpRequest {
                        method: "POST".to_owned(),
                        path: path.to_owned(),
                        headers: if stream.is_some() {
                            vec![
                                ("Content-Type".into(), "application/json".into()),
                                ("Accept".into(), "text/event-stream".into()),
                            ]
                        } else {
                            vec![("Content-Type".into(), "application/json".into())]
                        },
                        body: body.clone(),
                    },
                    deadline,
                    attempt_context,
                    timing.as_ref(),
                    stream.as_deref_mut(),
                )
                .await;
            drop(timing);
            if let Some(registration) = registration {
                registration.complete(
                    if result.is_ok() {
                        crate::execution::ExternalOutcome::Confirmed
                    } else {
                        crate::execution::ExternalOutcome::Unknown
                    },
                    vec![],
                )?;
            }
            match result {
                Ok(response) => return Ok(response),
                Err(error) => {
                    if error.code == HostErrorCode::Cancelled
                        || stream.as_ref().is_some_and(|s| s.opened)
                    {
                        return Err(error);
                    }
                    last_error = Some(error);
                    if attempt + 1 < self.retry.attempts {
                        self.wait_for(tokio::time::sleep(self.retry.delay), deadline, operation)
                            .await?;
                    }
                }
            }
        }
        match last_error {
            Some(error) => Err(error),
            None => Err(HostError::new(
                HostErrorCode::InvalidRequest,
                "HTTP retry policy made no request attempts",
            )),
        }
    }

    pub async fn send_once(&self, request: HttpRequest) -> Result<HttpResponse, HostError> {
        self.send_once_with_timeout(request, None).await
    }

    /// Apply a per-call time limit without extending any transport deadline.
    /// A missing limit leaves the transport's own policy in effect.
    pub async fn send_once_with_timeout(
        &self,
        request: HttpRequest,
        timeout: Option<Duration>,
    ) -> Result<HttpResponse, HostError> {
        let outer_deadline = timeout.and_then(|duration| Instant::now().checked_add(duration));
        let deadline = self.effective_deadline(outer_deadline);
        self.send_once_before(request, deadline, None, None, None)
            .await
    }

    async fn send_once_before(
        &self,
        request: HttpRequest,
        deadline: Option<Instant>,
        context: Option<&crate::execution::OperationContext>,
        timing: Option<&HttpAttempt<'_>>,
        stream: Option<&mut StreamRequest<'_>>,
    ) -> Result<HttpResponse, HostError> {
        let url = self.authority.join(&request.path)?;
        let method = Method::from_bytes(request.method.as_bytes()).map_err(|error| {
            HostError::new(HostErrorCode::InvalidRequest, "invalid HTTP method")
                .with_detail("error", error.to_string())
        })?;
        let response = self
            .send_request_before(
                method,
                url,
                request.headers,
                request.body.into_bytes(),
                deadline,
                context,
                timing,
                stream,
            )
            .await?;
        let body = String::from_utf8(response.body).map_err(|error| {
            HostError::new(
                HostErrorCode::InvalidResponse,
                "HTTP response body is not valid UTF-8",
            )
            .with_detail("status", response.status.to_string())
            .with_detail("error", error.to_string())
        })?;
        Ok(HttpResponse {
            status: response.status,
            headers: response.headers,
            body,
        })
    }

    pub async fn send_raw(
        &self,
        method: impl AsRef<str>,
        url: impl AsRef<str>,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    ) -> Result<HttpRawResponse, HostError> {
        let deadline = self.effective_deadline(None);
        let url = self.authority.parse_and_authorize(url.as_ref())?;
        let method = Method::from_bytes(method.as_ref().as_bytes()).map_err(|error| {
            HostError::new(HostErrorCode::InvalidRequest, "invalid HTTP method")
                .with_detail("error", error.to_string())
        })?;
        self.send_request_before(method, url, headers, body, deadline, None, None, None)
            .await
    }

    async fn send_request_before(
        &self,
        method: Method,
        url: reqwest::Url,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
        deadline: Option<Instant>,
        context: Option<&crate::execution::OperationContext>,
        timing: Option<&HttpAttempt<'_>>,
        stream: Option<&mut StreamRequest<'_>>,
    ) -> Result<HttpRawResponse, HostError> {
        if let Some(context) = context {
            context.signal().check()?;
        }
        let operation = async {
            let mut connect_timeout = self.timeout.connect_timeout();
            if let Some(deadline) = deadline {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err(self.request_deadline_exceeded());
                }
                connect_timeout = connect_timeout.min(remaining);
            }
            let client = resolved_http_client(&self.authority, connect_timeout).await?;
            let mut builder = client.request(method, url).body(body);
            for (name, value) in headers.into_iter().chain(self.auth.headers()) {
                builder = builder.header(
                    parse_header_name(&name)?,
                    parse_header_value(&name, &value)?,
                );
            }
            if let Some(context) = context {
                context.signal().check()?;
            }
            if let Some(timing) = timing {
                timing.mark(|row| &mut row.send_started_us);
            }
            let mut response = builder
                .send()
                .await
                .map_err(|error| request_error("HTTP request failed", error))?;
            if let Some(timing) = timing {
                timing.mark(|row| &mut row.headers_us);
            }
            let status = response.status().as_u16();
            let headers = response_headers(response.headers())?;
            let read_error = |error| request_error("failed to read HTTP response", error);
            let is_sse = headers.iter().any(|(key, value)| {
                key.eq_ignore_ascii_case("content-type")
                    && value
                        .split(';')
                        .next()
                        .unwrap_or("")
                        .trim()
                        .eq_ignore_ascii_case("text/event-stream")
            });
            let body =
                if let Some(stream) = stream.filter(|_| (200..300).contains(&status) && is_sse) {
                    stream.opened = true;
                    let mut reader = EventReader::new(stream.protocol);
                    let mut first_body = true;
                    let mut first_text = true;
                    while let Some(chunk) = response.chunk().await.map_err(read_error)? {
                        if chunk.is_empty() {
                            continue;
                        }
                        if std::mem::take(&mut first_body)
                            && let Some(timing) = timing
                        {
                            timing.mark(|row| &mut row.first_body_us);
                        }
                        if reader.push(&chunk, |text| {
                            if std::mem::take(&mut first_text)
                                && let Some(timing) = stream.timing
                            {
                                timing.text_ready();
                            }
                            stream.sink.text_delta(stream.id, text);
                        })? {
                            if let Some(timing) = timing {
                                timing.mark(|row| &mut row.stream_complete_us);
                            }
                            break;
                        }
                    }
                    reader.finish()?
                } else if let Some(timing) = timing {
                    let mut body = Vec::new();
                    while let Some(chunk) = response.chunk().await.map_err(read_error)? {
                        if body.is_empty() && !chunk.is_empty() {
                            timing.mark(|row| &mut row.first_body_us);
                        }
                        body.extend_from_slice(&chunk);
                    }
                    timing.mark(|row| &mut row.body_complete_us);
                    body
                } else {
                    response.bytes().await.map_err(read_error)?.to_vec()
                };
            Ok(HttpRawResponse {
                status,
                headers,
                body,
            })
        };
        // Reqwest's request/body future owns local transport I/O. Dropping it
        // stops the local wait, but does not assert remote rollback or completion.
        self.wait_for(operation, deadline, context).await?
    }

    async fn wait_for<T>(
        &self,
        operation: impl Future<Output = T>,
        deadline: Option<Instant>,
        context: Option<&crate::execution::OperationContext>,
    ) -> Result<T, HostError> {
        let wait = async {
            match deadline {
                Some(deadline) => tokio::time::timeout_at(deadline, operation)
                    .await
                    .map_err(|_| self.request_deadline_exceeded()),
                None => Ok(operation.await),
            }
        };
        match context {
            Some(context) => tokio::select! {
                _ = context.signal().cancelled() => Err(cancelled_request()),
                result = wait => result,
            },
            None => wait.await,
        }
    }

    fn effective_deadline(&self, outer_deadline: Option<Instant>) -> Option<Instant> {
        self.request_timeout()
            .and_then(|timeout| Instant::now().checked_add(timeout))
            .into_iter()
            .chain(outer_deadline)
            .min()
    }

    fn request_deadline_exceeded(&self) -> HostError {
        let error = HostError::new(
            HostErrorCode::TimedOut,
            "HTTP transport request deadline exceeded",
        );
        match self.request_timeout() {
            Some(timeout) => error.with_detail(
                "configured_request_deadline_ms",
                timeout.as_millis().to_string(),
            ),
            None => error,
        }
    }
}

fn cancelled_request() -> HostError {
    HostError::new(
        HostErrorCode::Cancelled,
        "HTTP transport wait cancelled; remote completion is unknown",
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpRawResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

async fn resolved_http_client(
    authority: &TransportEndpointAuthority,
    connect_timeout: Duration,
) -> Result<Client, HostError> {
    let (_, host, _) = authority.endpoint();
    let addresses = TransportEndpointResolver::resolve(authority).await?;
    build_resolved_http_client(host, &addresses, connect_timeout)
}

fn build_resolved_http_client(
    host: &str,
    addresses: &[SocketAddr],
    connect_timeout: Duration,
) -> Result<Client, HostError> {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(connect_timeout)
        .resolve_to_addrs(host, addresses)
        .build()
        .map_err(|error| {
            HostError::new(
                HostErrorCode::ProviderUnavailable,
                "failed to configure resolved HTTP endpoint",
            )
            .with_detail("host", host)
            .with_detail("error", error.to_string())
        })
}

fn request_error(message: &'static str, error: reqwest::Error) -> HostError {
    let code = if error.is_timeout() {
        HostErrorCode::TimedOut
    } else {
        HostErrorCode::ProviderUnavailable
    };
    HostError::new(code, message).with_detail("error", error.to_string())
}

fn response_headers(
    headers: &reqwest::header::HeaderMap,
) -> Result<Vec<(String, String)>, HostError> {
    headers
        .iter()
        .map(|(name, value)| {
            Ok((
                name.as_str().to_owned(),
                value
                    .to_str()
                    .map_err(|error| {
                        HostError::new(
                            HostErrorCode::InvalidResponse,
                            "HTTP response contains a non-UTF-8 header",
                        )
                        .with_detail("header", name.as_str())
                        .with_detail("error", error.to_string())
                    })?
                    .to_owned(),
            ))
        })
        .collect()
}

fn parse_header_name(name: &str) -> Result<HeaderName, HostError> {
    HeaderName::from_bytes(name.as_bytes()).map_err(|error| {
        HostError::new(
            HostErrorCode::InvalidRequest,
            "invalid HTTP request header name",
        )
        .with_detail("header", name)
        .with_detail("error", error.to_string())
    })
}

fn parse_header_value(name: &str, value: &str) -> Result<HeaderValue, HostError> {
    HeaderValue::from_str(value).map_err(|error| {
        HostError::new(
            HostErrorCode::InvalidRequest,
            "invalid HTTP request header value",
        )
        .with_detail("header", name)
        .with_detail("error", error.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AnthropicProtocolAdapter, OpenAiProtocolAdapter};

    #[test]
    fn model_transports_use_the_callers_deadline_by_default() {
        let openai = OpenAiProtocolAdapter::local_omlx().unwrap();
        let anthropic = AnthropicProtocolAdapter::local_omlx().unwrap();
        let outer = Instant::now() + Duration::from_secs(120);
        for transport in [&openai.transport, &anthropic.transport] {
            assert_eq!(transport.effective_deadline(None), None);
            assert_eq!(transport.effective_deadline(Some(outer)), Some(outer));
        }
        let policy = TransportTimeoutPolicy::try_from_millis(100, 500).unwrap();
        assert_eq!(
            openai.with_timeout(policy).transport.request_timeout(),
            Some(Duration::from_millis(500))
        );
    }

    #[tokio::test]
    async fn request_timeout_is_independent_of_connect_and_policy_limits() {
        let transport =
            HttpTransport::try_new("https://model.example", PrivateResolutionPolicy::PublicOnly)
                .unwrap();
        assert_eq!(transport.request_timeout(), Some(Duration::from_secs(30)));
        assert!(
            transport
                .clone()
                .try_with_connect_timeout_millis(99)
                .is_err()
        );
        let transport = transport.try_with_connect_timeout_millis(60_000).unwrap();
        assert_eq!(transport.timeout.connect_timeout(), Duration::from_secs(60));

        let two_hours = Duration::from_secs(7_200);
        let transport = transport.with_request_timeout(Some(two_hours));
        let earliest = Instant::now() + two_hours;
        assert!(transport.effective_deadline(None).unwrap() >= earliest);

        let request = HttpRequest {
            method: "POST".into(),
            path: "/model".into(),
            headers: vec![],
            body: "{}".into(),
        };
        let error = transport
            .send_once_with_timeout(request.clone(), Some(Duration::ZERO))
            .await
            .unwrap_err();
        assert_eq!(error.code, HostErrorCode::TimedOut);
        let error = transport
            .with_request_timeout(Some(Duration::ZERO))
            .send_once_with_timeout(request, Some(two_hours))
            .await
            .unwrap_err();
        assert_eq!(error.code, HostErrorCode::TimedOut);
    }
}
