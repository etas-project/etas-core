use super::super::{CancelSignal, ExecutionScope, ScopeId};
use super::OperationId;
use crate::{HostRequestId, TraceContext};

/// Local-only correlation and cancellation; never part of a provider payload.
#[derive(Clone, Debug)]
pub struct OperationContext {
    scope: ScopeId,
    operation: OperationId,
    parent: Option<OperationId>,
    request: Option<HostRequestId>,
    trace: TraceContext,
    signal: CancelSignal,
    resource_scope: Option<ExecutionScope>,
    model_text: Option<std::sync::Arc<dyn crate::model::stream::ModelTextSink>>,
    model_observation: Option<std::sync::Arc<crate::model::observation::ModelObservation>>,
    model_timing: Option<crate::model::timing::ModelTimingRecorder>,
}

impl OperationContext {
    /// Receive transient assistant text for this operation and its supervised transport.
    pub fn with_model_text(
        mut self,
        sink: std::sync::Arc<dyn crate::model::stream::ModelTextSink>,
    ) -> Self {
        self.model_text = Some(sink);
        self
    }

    pub fn model_text(&self) -> Option<&std::sync::Arc<dyn crate::model::stream::ModelTextSink>> {
        self.model_text.as_ref()
    }

    /// Attach a fresh observer for one logical model invocation, including retries.
    pub fn with_model_observation(
        mut self,
        observation: std::sync::Arc<crate::model::observation::ModelObservation>,
    ) -> Self {
        self.model_observation = Some(observation);
        self
    }

    pub(crate) fn model_observation(&self) -> Option<&crate::model::observation::ModelObservation> {
        self.model_observation.as_deref()
    }

    pub fn with_model_timing(
        mut self,
        recorder: crate::model::timing::ModelTimingRecorder,
    ) -> Self {
        self.model_timing = Some(recorder);
        self
    }

    pub fn model_timing(&self) -> Option<&crate::model::timing::ModelTimingRecorder> {
        self.model_timing.as_ref()
    }

    pub(crate) fn register_work(&self) -> Result<super::OperationRegistration, crate::HostError> {
        self.signal
            .register_child(self.operation, self.request, self.trace.clone())
    }

    /// Give resources returned by a request the lifetime of its enclosing scope.
    /// Work performed to obtain those resources remains owned by the request.
    pub fn retain_resources_in_parent_scope(mut self) -> Result<Self, crate::HostError> {
        if self.resource_scope.is_none() {
            self.resource_scope = self.signal.parent_scope()?;
        }
        Ok(self)
    }

    /// The runtime passes its nearest explicit managed owner. The capability
    /// is local to the host; Etas values cannot manufacture an execution scope.
    pub fn retain_resources_in_scope(mut self, scope: &ExecutionScope) -> Self {
        self.resource_scope = Some(scope.clone());
        self
    }

    pub(crate) fn resource_owner(&self) -> &ExecutionScope {
        self.resource_scope
            .as_ref()
            .unwrap_or_else(|| self.signal.execution_scope())
    }

    pub(crate) fn register_resource(
        &self,
    ) -> Result<super::OperationRegistration, crate::HostError> {
        self.signal.check()?;
        let registration = match &self.resource_scope {
            Some(scope) => scope.register(None, self.request, self.trace.clone()),
            None => self.register_work(),
        }?;
        registration
            .context()
            .signal()
            .mark_resource(registration.context().operation())?;
        Ok(registration)
    }

    /// Transfer backend work to an owned task. Dropping the receiver never drops
    /// the registration: it remains in the scope until the task actually settles.
    pub async fn supervise<T, F, Fut>(&self, job: F) -> Result<T, crate::HostError>
    where
        T: super::OperationResponse + Send + 'static,
        F: FnOnce(OperationContext) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = Result<T, crate::HostError>> + Send + 'static,
    {
        let registration =
            self.signal
                .register_child(self.operation, self.request, self.trace.clone())?;
        let mut context = registration.context().clone();
        context.resource_scope.clone_from(&self.resource_scope);
        context.model_text.clone_from(&self.model_text);
        context
            .model_observation
            .clone_from(&self.model_observation);
        context.model_timing.clone_from(&self.model_timing);
        let task = tokio::spawn(async move {
            if let Err(error) = registration.begin_dispatch() {
                registration.complete(super::ExternalOutcome::NotDispatched, vec![])?;
                return Err(error);
            }
            let result = job(context).await;
            // The job owns cleanup and must not return until its local work stops.
            let outcome = match &result {
                Ok(response) => response.external_outcome(),
                Err(_) => super::ExternalOutcome::Unknown,
            };
            registration.complete(outcome, vec![])?;
            result
        });
        task.await.map_err(|error| {
            crate::HostError::new(
                crate::HostErrorCode::ProviderUnavailable,
                "owned host operation task failed",
            )
            .with_detail("error", error.to_string())
        })?
    }
    pub fn record_progress(&self, completed_units: u64) -> Result<(), crate::HostError> {
        self.signal.record_progress(self.operation, completed_units)
    }
    /// Record cleanup failure without publishing termination. The resource owner
    /// must stay alive and complete only once cleanup is actually confirmed.
    pub(crate) fn record_cleanup_error(
        &self,
        error: crate::HostError,
    ) -> Result<(), crate::HostError> {
        self.signal.record_cleanup_error(self.operation, error)
    }
    pub(crate) fn new(
        scope: ScopeId,
        operation: OperationId,
        parent: Option<OperationId>,
        request: Option<HostRequestId>,
        trace: TraceContext,
        signal: CancelSignal,
    ) -> Self {
        Self {
            scope,
            operation,
            parent,
            request,
            trace,
            signal,
            resource_scope: None,
            model_observation: None,
            model_timing: None,
            model_text: None,
        }
    }
    pub fn scope(&self) -> ScopeId {
        self.scope
    }
    pub fn operation(&self) -> OperationId {
        self.operation
    }
    pub fn parent(&self) -> Option<OperationId> {
        self.parent
    }
    pub fn request(&self) -> Option<HostRequestId> {
        self.request
    }
    pub fn trace(&self) -> &TraceContext {
        &self.trace
    }
    pub fn signal(&self) -> &CancelSignal {
        &self.signal
    }
}
