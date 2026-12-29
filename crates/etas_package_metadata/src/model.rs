#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackageMetadata {
    pub version: u32,
    pub std_compatibility: String,
    pub package: PackageIdentity,
    pub dependencies: Vec<ResolvedDependency>,
    pub external_modules: Vec<ExternalModule>,
    pub public_metadata: PublicMetadata,
    pub effect_metadata: EffectMetadata,
    pub tool_bindings: Vec<ToolBinding>,
    pub bins: Vec<BinTarget>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackageIdentity {
    pub name: String,
    pub version: String,
    pub edition: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedDependency {
    pub identity: PackageIdentity,
    pub std_compatibility: String,
    pub import_root: String,
    pub source: ResolvedDependencySource,
    pub dependencies: Vec<ResolvedDependency>,
    pub public_metadata: PublicMetadata,
    pub effect_metadata: EffectMetadata,
    pub tool_bindings: Vec<ToolBinding>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolvedDependencySource {
    Builtin {
        checksum: String,
    },
    Registry {
        registry: String,
        checksum: String,
        store: Option<String>,
    },
    Git {
        url: String,
        rev: String,
        checksum: String,
        store: Option<String>,
    },
    GitHubClone {
        repo: String,
        rev: String,
        checksum: String,
        store: Option<String>,
    },
    GitHubRelease {
        repo: String,
        release: String,
        asset: String,
        asset_checksum: String,
        payload_checksum: String,
        store: Option<String>,
    },
    Path {
        path: String,
        checksum: String,
    },
    Vendor {
        path: String,
        checksum: String,
        store: Option<String>,
        definition_origin: Option<etas_code::PackageKey>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExternalModule {
    pub package: Option<ExternalModuleOwner>,
    pub id: u32,
    pub path: Vec<String>,
    pub exports: Vec<ExternalExport>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExternalModuleOwner {
    pub identity: PackageIdentity,
    pub import_root: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExternalExport {
    pub id: u32,
    pub name: String,
    pub visibility: Visibility,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PublicMetadata {
    pub constructor_contracts: Vec<ConstructorContract>,
    pub scoped_callbacks: Vec<crate::ScopedCallbackContract>,
    pub definition_descriptors: Option<etas_code::descriptor::DefinitionDescriptorSet>,
    pub definition_origins: Option<etas_code::identity::PackageDefinitionOrigins>,
    pub modules: Vec<ExternalModule>,
    pub types: Vec<NamedSignature>,
    pub values: Vec<NamedSignature>,
    pub enums: Vec<NamedSignature>,
    pub flows: Vec<CallableSignature>,
    pub agents: Vec<CallableSignature>,
    pub tools: Vec<CallableSignature>,
    pub effects: Vec<NamedSignature>,
    pub actions: Vec<ActionSignature>,
    pub trace_specs: Vec<NamedSignature>,
    pub spec_signatures: Vec<SpecSignature>,
    pub methods: Vec<PublishedMethod>,
    pub spec_impls: Vec<SpecImpl>,
    pub type_spec_satisfactions: Vec<TypeSpecSatisfaction>,
    pub callable_spec_satisfactions: Vec<CallableSpecSatisfaction>,
    pub trace_spec_conformances: Vec<TraceSpecConformance>,
    pub protocols: Vec<NamedSignature>,
    pub effect_summaries: Vec<EffectSummary>,
    pub action_summaries: Vec<ActionSummary>,
    pub tool_schemas: Vec<ToolSchema>,
    pub trace_spec_summaries: Vec<TraceSpecSummary>,
    pub re_exports: Vec<ReExport>,
    pub annotations: Vec<AnnotationMetadata>,
    pub fingerprint: Option<String>,
}

impl PublicMetadata {
    pub fn is_empty(&self) -> bool {
        self.constructor_contracts.is_empty()
            && self.scoped_callbacks.is_empty()
            && self.definition_descriptors.is_none()
            && self.definition_origins.is_none()
            && self.modules.is_empty()
            && self.types.is_empty()
            && self.values.is_empty()
            && self.enums.is_empty()
            && self.flows.is_empty()
            && self.agents.is_empty()
            && self.tools.is_empty()
            && self.effects.is_empty()
            && self.actions.is_empty()
            && self.trace_specs.is_empty()
            && self.spec_signatures.is_empty()
            && self.methods.is_empty()
            && self.spec_impls.is_empty()
            && self.type_spec_satisfactions.is_empty()
            && self.callable_spec_satisfactions.is_empty()
            && self.trace_spec_conformances.is_empty()
            && self.protocols.is_empty()
            && self.effect_summaries.is_empty()
            && self.action_summaries.is_empty()
            && self.tool_schemas.is_empty()
            && self.trace_spec_summaries.is_empty()
            && self.re_exports.is_empty()
            && self.annotations.is_empty()
            && self.fingerprint.is_none()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AnnotationMetadata {
    pub item: Vec<String>,
    pub path: Vec<String>,
    pub args: Vec<AnnotationArgMetadata>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AnnotationArgMetadata {
    pub name: String,
    pub value: AnnotationValueMetadata,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AnnotationFieldMetadata {
    pub name: String,
    pub value: AnnotationValueMetadata,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AnnotationValueMetadata {
    pub kind: AnnotationValueKind,
    pub value: String,
    pub path: Vec<String>,
    pub elements: Vec<AnnotationValueMetadata>,
    pub fields: Vec<AnnotationFieldMetadata>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum AnnotationValueKind {
    #[default]
    Unit,
    Bool,
    Int,
    Float,
    String,
    Char,
    Path,
    Array,
    List,
    Set,
    Tuple,
    Record,
    Constructor,
    Limit,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NamedSignature {
    pub path: Vec<String>,
    pub generic_params: Vec<GenericParam>,
    pub visibility: Visibility,
    pub ty: Option<Type>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CallableSignature {
    /// Exact source implementation, distinct from a public overload-group name.
    pub definition: Option<etas_code::DefinitionKey>,
    pub path: Vec<String>,
    pub generic_params: Vec<GenericParam>,
    pub param_names: Vec<String>,
    pub parameter_defaults: Vec<ParameterDefault>,
    pub input: Vec<Type>,
    pub output: Option<Type>,
    pub effects: Option<EffectRow>,
    pub visibility: Visibility,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActionSignature {
    pub selects_by_owner: bool,
    pub path: Vec<String>,
    pub generic_params: Vec<ActionGenericParam>,
    pub param_names: Vec<String>,
    pub parameter_defaults: Vec<ParameterDefault>,
    pub params: Vec<Type>,
    pub effect_args: Vec<ActionArgKind>,
    // Indexed by selector position. Type selectors name a declared type parameter;
    // other kinds may have a label or an empty name (anonymous, not a type binding).
    pub selector_param_names: Vec<String>,
    pub selector_defaults: Vec<Option<EffectArg>>,
    pub output: Option<Type>,
    pub returns_never: bool,
    /// Presence declares a runtime default; an empty row is an explicit pure default.
    pub default_handler_effects: Option<EffectRow>,
    pub visibility: Visibility,
}

/// A declaration calling slot and its definition-owned expression revision.
/// This information is absent from first-class function types.
#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, etas_core::RetainedSize,
)]
pub struct ParameterDefault {
    #[serde(default)]
    pub binding: Option<ParameterBindingSummary>,
    pub slot: u32,
    pub reference: etas_code::descriptor::ParameterDefaultInfo,
    /// Checked callable payload of the default value in its declaration scope.
    /// None means no published payload evidence, never an empty callback.
    #[serde(default)]
    pub callable_value: Option<crate::CallableValueGraph>,
}

/// Conditional behavior of resolving one omitted parameter, separate from the
/// full-argument callable body contract.
#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, etas_core::RetainedSize,
)]
pub struct ParameterBindingSummary {
    pub behavior: crate::CallableValueBehavior,
    pub public_effects: EffectRow,
    pub requested_actions: EffectRow,
    pub handled_requested_actions: EffectRow,
    pub default_handler_effects: DefaultHandlerEffects,
    pub action_trace: ActionTrace,
    pub handler_requests: Option<RequestInstantiationTemplate>,
}

impl ParameterBindingSummary {
    pub fn as_effect_summary(&self) -> EffectSummary {
        EffectSummary {
            item: vec!["parameter_binding".into()],
            behavior: Some(self.behavior.clone()),
            public_effects: self.public_effects.clone(),
            requested_actions: self.requested_actions.clone(),
            handled_requested_actions: self.handled_requested_actions.clone(),
            default_handler_effects: Some(self.default_handler_effects.clone()),
            action_trace: self.action_trace.clone(),
            handler_requests: self.handler_requests.clone(),
            ..EffectSummary::default()
        }
    }
}

#[derive(
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    etas_core::RetainedSize,
)]
pub struct GenericParam {
    pub name: String,
    pub kind: GenericParamKind,
    pub bounds: Vec<SpecBound>,
    /// Set by the checker for type parameters of an executable declaration.
    /// Older artifacts do not carry an ownership contract.
    #[serde(default)]
    pub requires_copy: Option<bool>,
}

impl GenericParam {
    // Copy obligations belong to the method body using the owner's parameter.
    pub(crate) fn binder(&self) -> (&str, GenericParamKind, &[SpecBound]) {
        (&self.name, self.kind, &self.bounds)
    }
}

#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    etas_core::RetainedSize,
)]
pub enum GenericParamKind {
    #[default]
    Type,
    Effect,
}

pub type ActionGenericParam = GenericParam;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ActionArgKind {
    #[default]
    Type,
    MemoryPlace,
    StaticResourcePath {
        ty: String,
    },
    StringPattern,
}

#[derive(
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    etas_core::RetainedSize,
)]
pub struct Type {
    pub kind: TypeKind,
    pub agent_context: Option<etas_code::MethodId>,
    pub parameter: Option<GenericTypeParameter>,
    pub name: String,
    pub path: Vec<String>,
    pub children: Vec<Type>,
    pub fields: Vec<TypeField>,
    /// Source-declared getters on an opaque nominal, separate from storage layout.
    #[serde(default)]
    pub projected_fields: Vec<TypeField>,
    pub effects: Option<EffectRow>,
    pub produced_effects: Option<EffectRow>,
    pub bounds: Vec<SpecBound>,
}

#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, etas_core::RetainedSize,
)]
pub struct GenericTypeParameter {
    pub owner: etas_code::descriptor::GenericOwner,
    pub position: u32,
}

#[derive(
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    etas_core::RetainedSize,
)]
pub struct TypeField {
    pub name: String,
    pub ty: Type,
}

#[derive(
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    etas_core::RetainedSize,
)]
pub struct EffectRow {
    pub effects: Vec<EffectRef>,
    pub tail: Option<String>,
}

#[derive(
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    etas_core::RetainedSize,
)]
pub struct EffectRef {
    pub path: Vec<String>,
    pub args: Vec<EffectArg>,
}

#[derive(
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    etas_core::RetainedSize,
)]
pub struct EffectArg {
    pub kind: EffectArgKind,
    pub ty: Option<Type>,
    pub path: Vec<String>,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EffectMetadata {
    pub tags: Vec<EffectTag>,
    pub extensions: Vec<EffectExtension>,
}

impl EffectMetadata {
    pub fn is_empty(&self) -> bool {
        self.tags.is_empty() && self.extensions.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EffectSummary {
    /// Checked callable body, including invocation inputs and lexical bindings.
    /// Kept separately from the callable payload of the function's result.
    pub callable_body: Option<crate::CallableValueGraph>,
    /// Exact checked source declaration, including overload identity.
    pub definition: Option<etas_code::DefinitionKey>,
    pub residual_checks: Vec<etas_code::residual::identity::ResidualObligationRef>,
    pub behavior: Option<crate::CallableValueBehavior>,
    pub handler_requests: Option<RequestInstantiationTemplate>,
    pub default_handler_effects: Option<DefaultHandlerEffects>,
    pub item: Vec<String>,
    pub public_effects: EffectRow,
    pub requested_actions: EffectRow,
    pub handled_requested_actions: EffectRow,
    pub latent_flows: Vec<LatentFlowSummary>,
    /// Complete sources on every successful callable-bearing return.
    /// Absence means the return sources are unavailable, not known-pure.
    pub returned_callables: Option<crate::CallableValueGraph>,
    pub action_trace: ActionTrace,
}

#[derive(
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    etas_core::RetainedSize,
)]
pub struct RequestInstantiationTemplate {
    pub actions: Vec<ActionRequestTemplate>,
    pub parameters: Vec<ParameterRequestTemplate>,
}

#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, etas_core::RetainedSize,
)]
pub struct ActionRequestTemplate {
    pub injection_name: Option<String>,
    pub action: EffectRef,
    /// None means that the request is known, but its payload-generic ABI is not.
    pub type_bindings: Option<Vec<ActionTypeBinding>>,
    pub signature: Option<ActionRequestSignature>,
}

#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, etas_core::RetainedSize,
)]
pub struct ActionRequestSignature {
    pub params: Vec<Type>,
    pub output: Type,
}

#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, etas_core::RetainedSize,
)]
pub struct ActionTypeBinding {
    pub parameter: String,
    pub ty: Type,
}

#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, etas_core::RetainedSize,
)]
pub struct ParameterRequestTemplate {
    /// A checked callback binding or static spec-method evidence selection.
    pub parameter: crate::CallableRequestTarget,
    pub excluded: Vec<EffectRef>,
}

#[derive(
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    etas_core::RetainedSize,
)]
pub struct DefaultHandlerEffects {
    pub behavior: Option<DefaultBehavior>,
    pub direct_effects: EffectRow,
    pub default_actions: EffectRow,
    pub handlers: Vec<DefaultHandlerContribution>,
}

#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, etas_core::RetainedSize,
)]
pub struct DefaultBehavior {
    pub direct: EffectFootprint,
    pub guarded: Vec<GuardedEffectFootprint>,
}

impl DefaultBehavior {
    pub fn validate_resources(&self) -> Result<(), crate::MetadataArtifactError> {
        crate::proto::validate_default_behavior(self)
    }

    pub fn footprints(&self) -> impl Iterator<Item = &EffectFootprint> {
        std::iter::once(&self.direct).chain(self.guarded.iter().map(|entry| &entry.footprint))
    }

    pub fn fingerprint(&self) -> etas_code::CodeFingerprint {
        crate::proto::default_behavior_fingerprint(self)
    }
}

#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, etas_core::RetainedSize,
)]
pub struct GuardedEffectFootprint {
    pub guards: Vec<EffectRef>,
    pub footprint: EffectFootprint,
}

#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, etas_core::RetainedSize,
)]
pub struct EffectFootprint {
    pub escaping_effects: EffectRow,
    pub requested_actions: EffectRow,
    pub default_actions: EffectRow,
    pub handled_actions: EffectRow,
    /// Rights required by the native defaults contributing this footprint.
    #[serde(default)]
    pub required_authority: EffectRow,
    pub handler_requests: Option<RequestInstantiationTemplate>,
    pub residual_checks: Vec<etas_code::residual::identity::ResidualObligationRef>,
    pub behavior: crate::CallableValueBehavior,
    pub requirements: MethodRequirements,
}

#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, etas_core::RetainedSize,
)]
pub struct DefaultHandlerContribution {
    pub action: EffectRef,
    pub produced: EffectRow,
}

#[derive(
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    etas_core::RetainedSize,
)]
pub enum ActionTrace {
    #[default]
    Empty,
    Event(ActionTraceEvent),
    DefaultHandler {
        guards: Vec<EffectRef>,
        body: Box<ActionTrace>,
    },
    ParameterCall {
        parameter: crate::CallableRequestTarget,
    },
    Seq(Vec<ActionTrace>),
    Choice(Vec<ActionTrace>),
    Repeat(Box<ActionTrace>),
    Recursive {
        id: etas_code::CodeFingerprint,
        body: Option<Box<ActionTrace>>,
    },
    UnknownOrder(Vec<EffectRef>),
    Widened {
        actions: Vec<EffectRef>,
        parameter_calls: Vec<crate::CallableRequestTarget>,
    },
}

#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, etas_core::RetainedSize,
)]
pub struct ActionTraceEvent {
    pub action: EffectRef,
    pub source: ActionTraceEventSource,
}

#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    etas_core::RetainedSize,
)]
pub enum ActionTraceEventSource {
    Perform,
    StdIntrinsic,
    AgentCall,
    ExternalMetadata,
    Transfer,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LatentFlowSummary {
    pub residual_checks: Vec<etas_code::residual::identity::ResidualObligationRef>,
    pub declared_bound: EffectRow,
    pub inferred_effects: EffectRow,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EffectTag {
    pub path: Vec<String>,
    pub runtime_requirement: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EffectExtension {
    pub child: Vec<String>,
    pub parent: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActionSummary {
    pub action: Vec<String>,
    pub args: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpecSignature {
    pub path: Vec<String>,
    pub visibility: Visibility,
    pub kind: SpecKind,
    pub param_names: Vec<String>,
    pub generic_params: Vec<GenericParam>,
    pub callable: Option<CallableSignature>,
    pub methods: Vec<SpecMethod>,
    pub super_specs: Vec<SpecBound>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpecKind {
    #[default]
    Type,
    Callable,
    Trace,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpecMethod {
    pub name: String,
    pub path: Vec<String>,
    pub signature: Option<CallableSignature>,
    pub receiver_param: Option<u32>,
    pub updating_receiver: bool,
}

#[derive(
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    etas_core::RetainedSize,
)]
pub struct SpecBound {
    pub spec: Vec<String>,
    pub args: Vec<Type>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpecImpl {
    pub owner: Option<etas_code::ImplementationKey>,
    pub generic_params: Vec<GenericParam>,
    pub self_type: Type,
    pub spec: Vec<String>,
    pub args: Vec<Type>,
    pub methods: Vec<etas_code::MethodId>,
}

#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, etas_core::RetainedSize,
)]
pub struct PublishedMethod {
    pub identity: etas_code::MethodId,
    /// Compiler execution contract, unavailable to source method lookup.
    #[serde(default)]
    pub internal: bool,
    #[serde(default)]
    pub parameter_defaults: Vec<ParameterDefault>,
    pub self_type: Type,
    pub receiver: MethodReceiver,
    pub owner_params: Vec<GenericParam>,
    pub requirements: MethodRequirements,
    pub callable: crate::CallableValueGraph,
}

#[derive(
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    etas_core::RetainedSize,
)]
pub struct MethodRequirements {
    pub limits: Vec<MethodLimitRequirement>,
    pub trace_requirements: Vec<MethodTraceRequirement>,
    pub trace_obligations: Vec<MethodTraceRequirement>,
}

#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, etas_core::RetainedSize,
)]
pub enum MethodTraceRequirement {
    Clause(TraceSpecClause),
    Reference(String),
    Limit(u64),
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, etas_core::RetainedSize,
)]
pub enum MethodLimitKind {
    Iterations,
    Tokens,
    ContextTokens,
    Cost,
    WallTime,
    Attempts,
    Concurrency,
}

#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, etas_core::RetainedSize,
)]
pub struct MethodLimitRequirement {
    pub kind: MethodLimitKind,
    pub value: Option<MethodLimitValue>,
}

#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, etas_core::RetainedSize,
)]
pub enum MethodLimitValue {
    Count(u64),
    DurationMillis(u64),
    MoneyMicros { amount: u128, currency: String },
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, etas_core::RetainedSize,
)]
pub enum MethodReceiver {
    Value { slot: u32 },
    Associated,
    Component,
    Updating { slot: u32 },
}

impl PublishedMethod {
    pub fn root(&self) -> Result<&crate::CallableValueNode, crate::MetadataArtifactError> {
        let [crate::CallableValueSource::Value(index)] = self.callable.sources.as_slice() else {
            return Err(crate::MetadataArtifactError::invalid(
                crate::PACKAGE_METADATA_FILE,
                "published method requires one owned callable graph root",
            ));
        };
        self.callable
            .values
            .get(*index as usize)
            .filter(|node| node.parent_scope == crate::CallableValueScope::Root)
            .ok_or_else(|| {
                crate::MetadataArtifactError::invalid(
                    crate::PACKAGE_METADATA_FILE,
                    "published method has no valid root node",
                )
            })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TypeSpecSatisfaction {
    pub self_type: Type,
    pub spec: Vec<String>,
    pub args: Vec<Type>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallableSpecSatisfaction {
    pub item: crate::CallableContractTarget,
    pub spec: Vec<String>,
    pub args: Vec<Type>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraceSpecConformance {
    pub item: crate::CallableContractTarget,
    pub target: TraceSpecConformanceTarget,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum TraceSpecConformanceTarget {
    #[default]
    Inline,
    Named {
        spec: Vec<String>,
        definition: etas_code::DefinitionKey,
        args: Vec<Type>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolSchema {
    pub tool: Vec<String>,
    pub schema_json: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolBinding {
    pub tool: String,
    pub kind: String,
    pub provider: String,
    pub effect_row: Vec<String>,
    pub action_row: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraceSpecSummary {
    pub trace_spec: Vec<String>,
    pub definition: etas_code::DefinitionKey,
    pub alternatives: Vec<Vec<TraceSpecClause>>,
}

#[derive(
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    etas_core::RetainedSize,
)]
pub struct TraceSpecClause {
    pub kind: TraceSpecClauseKind,
    pub pattern: Option<EffectRow>,
    pub guard: Option<EffectRow>,
    pub target: Option<EffectRow>,
    pub obligation: Option<EffectRow>,
    pub selector_bounds: Vec<TraceSelectorBound>,
}

/// A checked type-spec constraint on one selector of one clause operand.
#[derive(
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    etas_core::RetainedSize,
)]
pub struct TraceSelectorBound {
    pub operand: TraceSelectorOperand,
    pub effect_path: Vec<String>,
    pub argument: u32,
    pub binding: String,
    pub spec_path: Vec<String>,
    pub spec_args: Vec<Type>,
}

#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    etas_core::RetainedSize,
)]
pub enum TraceSelectorOperand {
    #[default]
    Pattern,
    Guard,
    Target,
    Obligation,
}

#[derive(
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    etas_core::RetainedSize,
)]
pub enum TraceSpecClauseKind {
    #[default]
    Allow,
    Deny,
    RequireBefore,
    RequireAfter,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReExport {
    pub from: Vec<String>,
    pub exported: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PublicSymbols {
    pub symbols: Vec<PublicSymbol>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PublicSymbol {
    pub kind: String,
    pub path: Vec<String>,
    pub visibility: Visibility,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BinTarget {
    pub name: String,
    pub module: String,
    pub flow: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Visibility {
    #[default]
    Public,
    Private,
}

#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    etas_core::RetainedSize,
)]
pub enum TypeKind {
    AgentContext,
    Existential,
    #[default]
    Primitive,
    Var,
    Parameter,
    Named,
    Applied,
    Alias,
    Nominal,
    Enum,
    Array,
    List,
    Map,
    Set,
    Range,
    Slice,
    Option,
    Result,
    Record,
    Tuple,
    Function,
    Handler,
    Task,
    Trusted,
    Untrusted,
    Secret,
    Public,
    Sanitized,
    Prompt,
    PromptPart,
    Message,
    MemorySelection,
    Store,
    MemoryRegion,
    ResourceHandle,
}

#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    etas_core::RetainedSize,
)]
pub enum EffectArgKind {
    Type,
    Path,
    String,
    Int,
    #[default]
    Wildcard,
}

/// Definition-owned construction data. Field order is source declaration order,
/// independent of the canonical order used for structural record types.
#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, etas_core::RetainedSize,
)]
pub struct ConstructorContract {
    pub path: Vec<String>,
    pub generic_params: Vec<GenericParam>,
    pub agent: bool,
    pub fields: Vec<ConstructorField>,
}

#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, etas_core::RetainedSize,
)]
pub struct ConstructorField {
    /// A literal initializer, retained independently of the field type.
    #[serde(default)]
    pub default_bool: Option<bool>,
    pub public: bool,
    pub name: String,
    pub ty: Type,
    pub injection: Option<ConstructorInjection>,
}

#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, etas_core::RetainedSize,
)]
pub struct ConstructorInjection {
    /// Canonical, already resolved effect/action identity and static selectors.
    pub action: EffectRef,
    pub generic_args: Vec<ConstructorGenericArgument>,
}

#[derive(
    Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, etas_core::RetainedSize,
)]
#[allow(clippy::large_enum_variant)] // Preserve the inline constructor metadata API.
pub enum ConstructorGenericArgument {
    Type(Type),
    EffectRow(EffectRow),
    Infer,
}
