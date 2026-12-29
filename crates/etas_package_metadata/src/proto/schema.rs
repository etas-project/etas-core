use prost::Message;
mod callable_values;
pub(super) use callable_values::*;

#[derive(Clone, PartialEq, Message)]
pub struct ProtoPackageGraphSection {
    #[prost(uint32, tag = "1")]
    pub version: u32,
    #[prost(message, optional, tag = "2")]
    pub package: Option<ProtoPackageIdentity>,
    #[prost(message, repeated, tag = "3")]
    pub dependencies: Vec<ProtoResolvedDependency>,
    #[prost(message, repeated, tag = "4")]
    pub external_modules: Vec<ProtoExternalModule>,
    #[prost(message, optional, tag = "5")]
    pub public_metadata: Option<ProtoPublicMetadataSection>,
    #[prost(message, optional, tag = "6")]
    pub effect_metadata: Option<ProtoEffectMetadataSection>,
    #[prost(message, repeated, tag = "7")]
    pub tool_bindings: Vec<ProtoToolBinding>,
    #[prost(message, repeated, tag = "8")]
    pub bins: Vec<ProtoBinTarget>,
    #[prost(string, tag = "9")]
    pub std_compatibility: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoPackageIdentity {
    #[prost(string, tag = "1")]
    pub name: String,
    #[prost(string, tag = "2")]
    pub version: String,
    #[prost(string, tag = "3")]
    pub edition: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoResolvedDependency {
    #[prost(message, optional, tag = "1")]
    pub identity: Option<ProtoPackageIdentity>,
    #[prost(string, tag = "2")]
    pub import_root: String,
    #[prost(message, optional, tag = "3")]
    pub source: Option<ProtoResolvedSource>,
    #[prost(message, repeated, tag = "4")]
    pub dependencies: Vec<ProtoResolvedDependency>,
    #[prost(message, optional, tag = "5")]
    pub public_metadata: Option<ProtoPublicMetadataSection>,
    #[prost(message, optional, tag = "6")]
    pub effect_metadata: Option<ProtoEffectMetadataSection>,
    #[prost(message, repeated, tag = "7")]
    pub tool_bindings: Vec<ProtoToolBinding>,
    #[prost(string, tag = "8")]
    pub std_compatibility: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoResolvedSource {
    #[prost(string, tag = "1")]
    pub kind: String,
    #[prost(string, tag = "2")]
    pub registry: String,
    #[prost(string, tag = "3")]
    pub url: String,
    #[prost(string, tag = "4")]
    pub rev: String,
    #[prost(string, tag = "5")]
    pub path: String,
    #[prost(string, tag = "6")]
    pub checksum: String,
    #[prost(string, tag = "7")]
    pub store: String,
    #[prost(string, tag = "8")]
    pub asset_checksum: String,
    #[prost(bytes = "vec", optional, tag = "9")]
    pub definition_origin: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoExportsSection {
    #[prost(message, repeated, tag = "1")]
    pub modules: Vec<ProtoExternalModule>,
    #[prost(message, repeated, tag = "2")]
    pub re_exports: Vec<ProtoReExport>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoExternalModule {
    #[prost(message, optional, tag = "1")]
    pub package: Option<ProtoPackageOwner>,
    #[prost(uint32, tag = "2")]
    pub id: u32,
    #[prost(string, repeated, tag = "3")]
    pub path: Vec<String>,
    #[prost(message, repeated, tag = "4")]
    pub exports: Vec<ProtoExternalExport>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoPackageOwner {
    #[prost(message, optional, tag = "1")]
    pub identity: Option<ProtoPackageIdentity>,
    #[prost(string, tag = "2")]
    pub import_root: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoExternalExport {
    #[prost(uint32, tag = "1")]
    pub id: u32,
    #[prost(string, tag = "2")]
    pub name: String,
    #[prost(string, tag = "3")]
    pub visibility: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoPublicMetadataSection {
    #[prost(message, repeated, tag = "28")]
    pub constructor_contracts: Vec<ProtoConstructorContract>,
    #[prost(message, repeated, tag = "27")]
    pub scoped_callbacks: Vec<ProtoScopedCallbackContract>,
    #[prost(message, optional, tag = "25")]
    pub definition_descriptors: Option<super::descriptors::ProtoDescriptorGraph>,
    #[prost(message, optional, tag = "24")]
    pub definition_origins: Option<ProtoDefinitionOrigins>,
    #[prost(message, repeated, tag = "1")]
    pub modules: Vec<ProtoExternalModule>,
    #[prost(message, repeated, tag = "2")]
    pub types: Vec<ProtoNamedSignature>,
    #[prost(message, repeated, tag = "3")]
    pub enums: Vec<ProtoNamedSignature>,
    #[prost(message, repeated, tag = "4")]
    pub flows: Vec<ProtoCallableSignature>,
    #[prost(message, repeated, tag = "5")]
    pub agents: Vec<ProtoCallableSignature>,
    #[prost(message, repeated, tag = "6")]
    pub tools: Vec<ProtoCallableSignature>,
    #[prost(message, repeated, tag = "7")]
    pub effects: Vec<ProtoNamedSignature>,
    #[prost(message, repeated, tag = "8")]
    pub actions: Vec<ProtoActionSignature>,
    #[prost(message, repeated, tag = "9")]
    pub trace_specs: Vec<ProtoNamedSignature>,
    #[prost(message, repeated, tag = "10")]
    pub protocols: Vec<ProtoNamedSignature>,
    #[prost(message, repeated, tag = "11")]
    pub effect_summaries: Vec<ProtoEffectSummary>,
    #[prost(message, repeated, tag = "12")]
    pub action_summaries: Vec<ProtoActionSummary>,
    #[prost(message, repeated, tag = "13")]
    pub tool_schemas: Vec<ProtoToolSchema>,
    #[prost(message, repeated, tag = "14")]
    pub trace_spec_summaries: Vec<ProtoTraceSpecSummary>,
    #[prost(message, repeated, tag = "15")]
    pub re_exports: Vec<ProtoReExport>,
    #[prost(string, tag = "16")]
    pub fingerprint: String,
    #[prost(message, repeated, tag = "17")]
    pub values: Vec<ProtoNamedSignature>,
    #[prost(message, repeated, tag = "18")]
    pub annotations: Vec<ProtoAnnotationMetadata>,
    #[prost(message, repeated, tag = "19")]
    pub spec_signatures: Vec<ProtoSpecSignature>,
    #[prost(message, repeated, tag = "20")]
    pub spec_impls: Vec<ProtoSpecImpl>,
    #[prost(message, repeated, tag = "21")]
    pub type_spec_satisfactions: Vec<ProtoTypeSpecSatisfaction>,
    #[prost(message, repeated, tag = "22")]
    pub callable_spec_satisfactions: Vec<ProtoCallableSpecSatisfaction>,
    #[prost(message, repeated, tag = "23")]
    pub trace_spec_conformances: Vec<ProtoTraceSpecConformance>,
    #[prost(message, repeated, tag = "26")]
    pub methods: Vec<ProtoPublishedMethod>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoDefinitionOrigins {
    #[prost(uint32, tag = "1")]
    pub version: u32,
    #[prost(bytes = "vec", tag = "2")]
    pub package: Vec<u8>,
    #[prost(message, repeated, tag = "3")]
    pub modules: Vec<ProtoDefinitionModuleOrigin>,
    #[prost(message, repeated, tag = "4")]
    pub declarations: Vec<ProtoDefinitionBindingOrigin>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoDefinitionModuleOrigin {
    #[prost(string, repeated, tag = "1")]
    pub path: Vec<String>,
    #[prost(string, repeated, tag = "2")]
    pub canonical_path: Vec<String>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoDefinitionBindingOrigin {
    #[prost(string, repeated, tag = "1")]
    pub module: Vec<String>,
    #[prost(string, repeated, tag = "2")]
    pub declaration: Vec<String>,
    #[prost(message, optional, tag = "3")]
    pub definition: Option<ProtoDefinitionKey>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoDefinitionKey {
    #[prost(bytes = "vec", tag = "1")]
    pub package: Vec<u8>,
    #[prost(string, repeated, tag = "2")]
    pub module: Vec<String>,
    #[prost(string, repeated, tag = "3")]
    pub declaration: Vec<String>,
    #[prost(uint32, tag = "4")]
    pub kind: u32,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoAnnotationMetadata {
    #[prost(string, repeated, tag = "1")]
    pub item: Vec<String>,
    #[prost(string, repeated, tag = "2")]
    pub path: Vec<String>,
    #[prost(message, repeated, tag = "3")]
    pub args: Vec<ProtoAnnotationArgMetadata>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoAnnotationArgMetadata {
    #[prost(string, tag = "1")]
    pub name: String,
    #[prost(message, repeated, tag = "2")]
    pub value: Vec<ProtoAnnotationValueMetadata>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoAnnotationFieldMetadata {
    #[prost(string, tag = "1")]
    pub name: String,
    #[prost(message, repeated, tag = "2")]
    pub value: Vec<ProtoAnnotationValueMetadata>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoAnnotationValueMetadata {
    #[prost(string, tag = "1")]
    pub kind: String,
    #[prost(string, tag = "2")]
    pub value: String,
    #[prost(string, repeated, tag = "3")]
    pub path: Vec<String>,
    #[prost(message, repeated, tag = "4")]
    pub elements: Vec<ProtoAnnotationValueMetadata>,
    #[prost(message, repeated, tag = "5")]
    pub fields: Vec<ProtoAnnotationFieldMetadata>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoTypeContractsSection {
    #[prost(message, repeated, tag = "17")]
    pub scoped_callbacks: Vec<ProtoScopedCallbackContract>,
    #[prost(message, repeated, tag = "1")]
    pub types: Vec<ProtoNamedSignature>,
    #[prost(message, repeated, tag = "2")]
    pub enums: Vec<ProtoNamedSignature>,
    #[prost(message, repeated, tag = "3")]
    pub flows: Vec<ProtoCallableSignature>,
    #[prost(message, repeated, tag = "4")]
    pub agents: Vec<ProtoCallableSignature>,
    #[prost(message, repeated, tag = "5")]
    pub tools: Vec<ProtoCallableSignature>,
    #[prost(message, repeated, tag = "6")]
    pub effects: Vec<ProtoNamedSignature>,
    #[prost(message, repeated, tag = "7")]
    pub actions: Vec<ProtoActionSignature>,
    #[prost(message, repeated, tag = "8")]
    pub trace_specs: Vec<ProtoNamedSignature>,
    #[prost(message, repeated, tag = "9")]
    pub protocols: Vec<ProtoNamedSignature>,
    #[prost(message, repeated, tag = "10")]
    pub values: Vec<ProtoNamedSignature>,
    #[prost(message, repeated, tag = "11")]
    pub spec_signatures: Vec<ProtoSpecSignature>,
    #[prost(message, repeated, tag = "12")]
    pub spec_impls: Vec<ProtoSpecImpl>,
    #[prost(message, repeated, tag = "13")]
    pub type_spec_satisfactions: Vec<ProtoTypeSpecSatisfaction>,
    #[prost(message, repeated, tag = "14")]
    pub callable_spec_satisfactions: Vec<ProtoCallableSpecSatisfaction>,
    #[prost(message, repeated, tag = "15")]
    pub trace_spec_conformances: Vec<ProtoTraceSpecConformance>,
    #[prost(message, repeated, tag = "16")]
    pub methods: Vec<ProtoPublishedMethod>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoScopedCallbackContract {
    #[prost(message, optional, tag = "1")]
    pub target: Option<ProtoCallableContractTarget>,
    #[prost(uint32, repeated, tag = "2")]
    pub parameters: Vec<u32>,
    #[prost(uint32, repeated, tag = "3")]
    pub resource_boundaries: Vec<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoSpecSignature {
    #[prost(string, repeated, tag = "1")]
    pub path: Vec<String>,
    #[prost(string, tag = "2")]
    pub visibility: String,
    #[prost(string, tag = "3")]
    pub kind: String,
    #[prost(string, repeated, tag = "4")]
    pub param_names: Vec<String>,
    #[prost(message, optional, tag = "5")]
    pub callable: Option<ProtoCallableSignature>,
    #[prost(message, repeated, tag = "6")]
    pub methods: Vec<ProtoSpecMethod>,
    #[prost(message, repeated, tag = "7")]
    pub super_specs: Vec<ProtoSpecBound>,
    #[prost(message, repeated, tag = "8")]
    pub generic_params: Vec<ProtoActionGenericParam>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoSpecMethod {
    #[prost(string, tag = "1")]
    pub name: String,
    #[prost(string, repeated, tag = "2")]
    pub path: Vec<String>,
    #[prost(message, optional, tag = "3")]
    pub signature: Option<ProtoCallableSignature>,
    #[prost(uint32, optional, tag = "4")]
    pub receiver_param: Option<u32>,
    #[prost(bool, tag = "5")]
    pub updating_receiver: bool,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoSpecBound {
    #[prost(string, repeated, tag = "1")]
    pub spec: Vec<String>,
    #[prost(message, repeated, tag = "2")]
    pub args: Vec<ProtoType>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoSpecImpl {
    #[prost(message, optional, tag = "1")]
    pub self_type: Option<ProtoType>,
    #[prost(string, repeated, tag = "2")]
    pub spec: Vec<String>,
    #[prost(message, repeated, tag = "3")]
    pub args: Vec<ProtoType>,
    #[prost(message, repeated, tag = "4")]
    pub methods: Vec<super::descriptors::ProtoMethodIdentity>,
    #[prost(message, optional, tag = "5")]
    pub owner: Option<super::descriptors::ProtoGenericOwner>,
    #[prost(message, repeated, tag = "6")]
    pub generic_params: Vec<ProtoActionGenericParam>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoPublishedMethod {
    #[prost(bool, tag = "10")]
    pub internal: bool,
    #[prost(message, repeated, tag = "11")]
    pub parameter_defaults: Vec<ProtoParameterDefault>,
    #[prost(message, optional, tag = "1")]
    pub identity: Option<super::descriptors::ProtoMethodIdentity>,
    #[prost(message, optional, tag = "2")]
    pub callable: Option<ProtoCallableValueGraph>,
    #[prost(message, optional, tag = "3")]
    pub self_type: Option<ProtoType>,
    #[prost(string, tag = "4")]
    pub receiver: String,
    #[prost(uint32, optional, tag = "5")]
    pub receiver_slot: Option<u32>,
    #[prost(message, repeated, tag = "6")]
    pub owner_params: Vec<ProtoActionGenericParam>,
    #[prost(message, repeated, tag = "7")]
    pub limits: Vec<ProtoMethodLimitRequirement>,
    #[prost(message, repeated, tag = "8")]
    pub trace_requirements: Vec<ProtoMethodTraceRequirement>,
    #[prost(message, repeated, tag = "9")]
    pub trace_obligations: Vec<ProtoMethodTraceRequirement>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoMethodTraceRequirement {
    #[prost(message, optional, tag = "1")]
    pub clause: Option<ProtoTraceSpecClause>,
    #[prost(string, optional, tag = "2")]
    pub reference: Option<String>,
    #[prost(uint64, optional, tag = "3")]
    pub limit: Option<u64>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoMethodLimitRequirement {
    #[prost(string, tag = "1")]
    pub kind: String,
    #[prost(string, tag = "2")]
    pub value_kind: String,
    #[prost(string, tag = "3")]
    pub amount: String,
    #[prost(string, tag = "4")]
    pub currency: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoTypeSpecSatisfaction {
    #[prost(message, optional, tag = "1")]
    pub self_type: Option<ProtoType>,
    #[prost(string, repeated, tag = "2")]
    pub spec: Vec<String>,
    #[prost(message, repeated, tag = "3")]
    pub args: Vec<ProtoType>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoCallableSpecSatisfaction {
    #[prost(message, optional, tag = "1")]
    pub item: Option<ProtoCallableContractTarget>,
    #[prost(string, repeated, tag = "2")]
    pub spec: Vec<String>,
    #[prost(message, repeated, tag = "3")]
    pub args: Vec<ProtoType>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoTraceSpecConformance {
    #[prost(message, optional, tag = "1")]
    pub item: Option<ProtoCallableContractTarget>,
    #[prost(string, tag = "2")]
    pub target_kind: String,
    #[prost(string, repeated, tag = "3")]
    pub spec: Vec<String>,
    #[prost(message, repeated, tag = "4")]
    pub args: Vec<ProtoType>,
    #[prost(message, optional, tag = "5")]
    pub definition: Option<ProtoDefinitionKey>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoCallableContractTarget {
    #[prost(string, repeated, tag = "1")]
    pub path: Vec<String>,
    #[prost(message, optional, tag = "2")]
    pub method: Option<super::descriptors::ProtoMethodIdentity>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoNamedSignature {
    #[prost(string, repeated, tag = "1")]
    pub path: Vec<String>,
    #[prost(string, tag = "2")]
    pub visibility: String,
    #[prost(message, optional, tag = "3")]
    pub ty: Option<ProtoType>,
    #[prost(message, repeated, tag = "4")]
    pub generic_params: Vec<ProtoActionGenericParam>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoCallableSignature {
    #[prost(message, optional, tag = "9")]
    pub definition: Option<ProtoDefinitionKey>,
    #[prost(string, repeated, tag = "1")]
    pub path: Vec<String>,
    #[prost(message, repeated, tag = "2")]
    pub input: Vec<ProtoType>,
    #[prost(message, optional, tag = "3")]
    pub output: Option<ProtoType>,
    #[prost(message, optional, tag = "4")]
    pub effects: Option<ProtoEffectRow>,
    #[prost(string, tag = "5")]
    pub visibility: String,
    #[prost(string, repeated, tag = "6")]
    pub param_names: Vec<String>,
    #[prost(message, repeated, tag = "7")]
    pub generic_params: Vec<ProtoActionGenericParam>,
    #[prost(message, repeated, tag = "8")]
    pub parameter_defaults: Vec<ProtoParameterDefault>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoActionSignature {
    #[prost(bool, tag = "13")]
    pub selects_by_owner: bool,
    #[prost(string, repeated, tag = "1")]
    pub path: Vec<String>,
    #[prost(message, repeated, tag = "2")]
    pub params: Vec<ProtoType>,
    #[prost(message, optional, tag = "3")]
    pub output: Option<ProtoType>,
    #[prost(bool, tag = "4")]
    pub returns_never: bool,
    #[prost(string, tag = "5")]
    pub visibility: String,
    #[prost(message, repeated, tag = "6")]
    pub effect_args: Vec<ProtoActionArgKind>,
    #[prost(string, repeated, tag = "7")]
    pub selector_param_names: Vec<String>,
    #[prost(message, repeated, tag = "8")]
    pub selector_defaults: Vec<ProtoOptionalEffectArg>,
    #[prost(message, repeated, tag = "9")]
    pub generic_params: Vec<ProtoActionGenericParam>,
    #[prost(string, repeated, tag = "10")]
    pub param_names: Vec<String>,
    #[prost(message, repeated, tag = "11")]
    pub parameter_defaults: Vec<ProtoParameterDefault>,
    #[prost(message, optional, tag = "12")]
    pub default_handler_effects: Option<ProtoEffectRow>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoParameterDefault {
    #[prost(message, optional, tag = "4")]
    pub binding: Option<ProtoEffectSummary>,
    #[prost(uint32, tag = "1")]
    pub slot: u32,
    #[prost(message, optional, tag = "2")]
    pub reference: Option<super::descriptors::ProtoParameterDefaultReference>,
    #[prost(message, optional, tag = "3")]
    pub callable_value: Option<ProtoCallableValueGraph>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoActionGenericParam {
    #[prost(string, tag = "1")]
    pub name: String,
    #[prost(message, repeated, tag = "2")]
    pub bounds: Vec<ProtoSpecBound>,
    #[prost(string, tag = "3")]
    pub kind: String,
    #[prost(bool, optional, tag = "4")]
    pub requires_copy: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoActionArgKind {
    #[prost(string, tag = "1")]
    pub kind: String,
    #[prost(string, tag = "2")]
    pub ty: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoOptionalEffectArg {
    #[prost(bool, tag = "1")]
    pub has_value: bool,
    #[prost(message, optional, tag = "2")]
    pub value: Option<ProtoEffectArg>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoType {
    #[prost(message, optional, tag = "11")]
    pub agent_context: Option<super::descriptors::ProtoMethodIdentity>,
    #[prost(string, tag = "1")]
    pub kind: String,
    #[prost(string, tag = "2")]
    pub name: String,
    #[prost(string, repeated, tag = "3")]
    pub path: Vec<String>,
    #[prost(message, repeated, tag = "4")]
    pub children: Vec<ProtoType>,
    #[prost(message, repeated, tag = "5")]
    pub fields: Vec<ProtoTypeField>,
    #[prost(message, optional, tag = "6")]
    pub effects: Option<ProtoEffectRow>,
    #[prost(message, optional, tag = "7")]
    pub produced_effects: Option<ProtoEffectRow>,
    #[prost(message, repeated, tag = "8")]
    pub bounds: Vec<ProtoSpecBound>,
    #[prost(message, optional, tag = "9")]
    pub parameter: Option<ProtoGenericTypeParameter>,
    #[prost(message, repeated, tag = "10")]
    pub projected_fields: Vec<ProtoTypeField>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoGenericTypeParameter {
    #[prost(message, optional, tag = "1")]
    pub owner: Option<super::descriptors::ProtoGenericOwner>,
    #[prost(uint32, tag = "2")]
    pub position: u32,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoTypeField {
    #[prost(string, tag = "1")]
    pub name: String,
    #[prost(message, optional, tag = "2")]
    pub ty: Option<ProtoType>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoEffectRow {
    #[prost(message, repeated, tag = "1")]
    pub effects: Vec<ProtoEffectRef>,
    #[prost(string, optional, tag = "2")]
    pub tail: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoEffectRef {
    #[prost(string, repeated, tag = "1")]
    pub path: Vec<String>,
    #[prost(message, repeated, tag = "2")]
    pub args: Vec<ProtoEffectArg>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoEffectArg {
    #[prost(string, tag = "1")]
    pub kind: String,
    #[prost(message, optional, tag = "2")]
    pub ty: Option<ProtoType>,
    #[prost(string, repeated, tag = "3")]
    pub path: Vec<String>,
    #[prost(string, tag = "4")]
    pub value: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoEffectContractsSection {
    #[prost(message, repeated, tag = "1")]
    pub summaries: Vec<ProtoEffectSummary>,
    #[prost(message, repeated, tag = "2")]
    pub tags: Vec<ProtoEffectTag>,
    #[prost(message, repeated, tag = "3")]
    pub extensions: Vec<ProtoEffectExtension>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoEffectMetadataSection {
    #[prost(message, repeated, tag = "1")]
    pub tags: Vec<ProtoEffectTag>,
    #[prost(message, repeated, tag = "2")]
    pub extensions: Vec<ProtoEffectExtension>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoEffectSummary {
    #[prost(message, optional, tag = "13")]
    pub callable_body: Option<ProtoCallableValueGraph>,
    #[prost(message, optional, tag = "12")]
    pub definition: Option<ProtoDefinitionKey>,
    #[prost(message, optional, tag = "11")]
    pub residual_checks: Option<ProtoResidualReferenceSet>,
    #[prost(message, optional, tag = "10")]
    pub behavior: Option<ProtoCallableValueBehavior>,
    #[prost(message, optional, tag = "9")]
    pub handler_requests: Option<ProtoRequestInstantiationTemplate>,
    #[prost(message, optional, tag = "8")]
    pub returned_callables: Option<ProtoCallableValueGraph>,
    #[prost(message, optional, tag = "7")]
    pub default_handler_effects: Option<ProtoDefaultHandlerEffects>,
    #[prost(string, repeated, tag = "1")]
    pub item: Vec<String>,
    #[prost(message, optional, tag = "2")]
    pub public_effects: Option<ProtoEffectRow>,
    #[prost(message, optional, tag = "3")]
    pub requested_actions: Option<ProtoEffectRow>,
    #[prost(message, repeated, tag = "4")]
    pub latent_flows: Vec<ProtoLatentFlowSummary>,
    #[prost(message, optional, tag = "5")]
    pub handled_requested_actions: Option<ProtoEffectRow>,
    #[prost(message, optional, tag = "6")]
    pub action_trace: Option<ProtoActionTrace>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoRequestInstantiationTemplate {
    #[prost(message, repeated, tag = "1")]
    pub actions: Vec<ProtoActionRequestTemplate>,
    #[prost(message, repeated, tag = "2")]
    pub parameters: Vec<ProtoParameterRequestTemplate>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoActionRequestTemplate {
    #[prost(string, optional, tag = "4")]
    pub injection_name: Option<String>,
    #[prost(message, optional, tag = "1")]
    pub action: Option<ProtoEffectRef>,
    #[prost(message, optional, tag = "2")]
    pub type_bindings: Option<ProtoActionTypeBindings>,
    #[prost(message, optional, tag = "3")]
    pub signature: Option<ProtoActionRequestSignature>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoActionRequestSignature {
    #[prost(message, repeated, tag = "1")]
    pub params: Vec<ProtoType>,
    #[prost(message, optional, tag = "2")]
    pub output: Option<ProtoType>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoActionTypeBindings {
    #[prost(message, repeated, tag = "1")]
    pub bindings: Vec<ProtoTypeField>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoParameterRequestTemplate {
    #[prost(message, optional, tag = "1")]
    pub parameter: Option<ProtoCallableRequestTarget>,
    #[prost(message, repeated, tag = "2")]
    pub excluded: Vec<ProtoEffectRef>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoDefaultHandlerEffects {
    #[prost(message, optional, tag = "4")]
    pub behavior: Option<ProtoDefaultBehavior>,
    #[prost(message, optional, tag = "1")]
    pub direct_effects: Option<ProtoEffectRow>,
    #[prost(message, optional, tag = "2")]
    pub default_actions: Option<ProtoEffectRow>,
    #[prost(message, repeated, tag = "3")]
    pub handlers: Vec<ProtoDefaultHandlerContribution>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoDefaultBehavior {
    #[prost(message, optional, tag = "1")]
    pub direct: Option<ProtoEffectFootprint>,
    #[prost(message, repeated, tag = "2")]
    pub guarded: Vec<ProtoGuardedEffectFootprint>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoGuardedEffectFootprint {
    #[prost(message, repeated, tag = "1")]
    pub guards: Vec<ProtoEffectRef>,
    #[prost(message, optional, tag = "2")]
    pub footprint: Option<ProtoEffectFootprint>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoEffectFootprint {
    #[prost(message, optional, tag = "1")]
    pub escaping_effects: Option<ProtoEffectRow>,
    #[prost(message, optional, tag = "2")]
    pub requested_actions: Option<ProtoEffectRow>,
    #[prost(message, optional, tag = "3")]
    pub default_actions: Option<ProtoEffectRow>,
    #[prost(message, optional, tag = "4")]
    pub handled_actions: Option<ProtoEffectRow>,
    #[prost(message, optional, tag = "5")]
    pub handler_requests: Option<ProtoRequestInstantiationTemplate>,
    #[prost(message, optional, tag = "6")]
    pub residual_checks: Option<ProtoResidualReferenceSet>,
    #[prost(message, optional, tag = "7")]
    pub behavior: Option<ProtoCallableValueBehavior>,
    #[prost(message, repeated, tag = "8")]
    pub limits: Vec<ProtoMethodLimitRequirement>,
    #[prost(message, repeated, tag = "9")]
    pub trace_requirements: Vec<ProtoMethodTraceRequirement>,
    #[prost(message, repeated, tag = "10")]
    pub trace_obligations: Vec<ProtoMethodTraceRequirement>,
    #[prost(message, optional, tag = "11")]
    pub required_authority: Option<ProtoEffectRow>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoDefaultHandlerContribution {
    #[prost(message, optional, tag = "1")]
    pub action: Option<ProtoEffectRef>,
    #[prost(message, optional, tag = "2")]
    pub produced: Option<ProtoEffectRow>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoActionTrace {
    #[prost(enumeration = "ProtoActionTraceKind", tag = "1")]
    pub kind: i32,
    #[prost(message, optional, tag = "2")]
    pub event: Option<ProtoActionTraceEvent>,
    #[prost(message, optional, tag = "3")]
    pub parameter: Option<ProtoCallableRequestTarget>,
    #[prost(message, repeated, tag = "4")]
    pub children: Vec<ProtoActionTrace>,
    #[prost(message, repeated, tag = "5")]
    pub actions: Vec<ProtoEffectRef>,
    #[prost(message, repeated, tag = "6")]
    pub parameter_calls: Vec<ProtoCallableRequestTarget>,
    #[prost(bytes = "vec", optional, tag = "7")]
    pub recursion_id: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoCallableRequestTarget {
    #[prost(oneof = "proto_callable_request_target::Target", tags = "1, 2, 3, 4")]
    pub target: Option<proto_callable_request_target::Target>,
}

pub mod proto_callable_request_target {
    #[derive(Clone, PartialEq, prost::Oneof)]
    pub enum Target {
        #[prost(string, tag = "1")]
        Parameter(String),
        #[prost(message, boxed, tag = "2")]
        SpecMethod(Box<super::ProtoSpecMethodInvocation>),
        #[prost(message, boxed, tag = "3")]
        AgentTools(Box<super::ProtoType>),
        #[prost(message, tag = "4")]
        ParameterProjection(super::ProtoParameterRequestProjection),
    }
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoParameterRequestProjection {
    #[prost(string, tag = "1")]
    pub parameter: String,
    #[prost(message, repeated, tag = "2")]
    pub path: Vec<super::descriptors::ProtoValueProjectionStep>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoSpecMethodInvocation {
    #[prost(message, optional, tag = "1")]
    pub receiver: Option<ProtoType>,
    #[prost(string, repeated, tag = "2")]
    pub spec: Vec<String>,
    #[prost(message, repeated, tag = "3")]
    pub spec_args: Vec<ProtoType>,
    #[prost(string, tag = "4")]
    pub method: String,
    #[prost(uint32, tag = "5")]
    pub arity: u32,
    #[prost(message, repeated, tag = "6")]
    pub generic_arguments: Vec<ProtoSpecMethodGenericArgument>,
    #[prost(message, repeated, tag = "7")]
    pub callable_arguments: Vec<ProtoSpecMethodCallableArgument>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoSpecMethodGenericArgument {
    #[prost(oneof = "proto_spec_method_generic_argument::Argument", tags = "1, 2")]
    pub argument: Option<proto_spec_method_generic_argument::Argument>,
}

pub mod proto_spec_method_generic_argument {
    #[derive(Clone, PartialEq, prost::Oneof)]
    pub enum Argument {
        #[prost(message, boxed, tag = "1")]
        Type(Box<super::ProtoType>),
        #[prost(message, tag = "2")]
        EffectRow(super::ProtoEffectRow),
    }
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoSpecMethodCallableArgument {
    #[prost(uint32, tag = "1")]
    pub position: u32,
    #[prost(message, optional, tag = "2")]
    pub sources: Option<ProtoCallableValueGraph>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoActionTraceEvent {
    #[prost(message, optional, tag = "1")]
    pub action: Option<ProtoEffectRef>,
    #[prost(enumeration = "ProtoActionTraceEventSource", tag = "2")]
    pub source: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, prost::Enumeration)]
#[repr(i32)]
pub enum ProtoActionTraceKind {
    Empty = 0,
    Event = 1,
    ParameterCall = 2,
    Seq = 3,
    Choice = 4,
    Repeat = 5,
    UnknownOrder = 6,
    Widened = 7,
    DefaultHandler = 8,
    Recursive = 9,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, prost::Enumeration)]
#[repr(i32)]
pub enum ProtoActionTraceEventSource {
    Unknown = 0,
    Perform = 1,
    StdIntrinsic = 2,
    AgentCall = 3,
    ExternalMetadata = 4,
    Transfer = 5,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoLatentFlowSummary {
    #[prost(message, optional, tag = "3")]
    pub residual_checks: Option<ProtoResidualReferenceSet>,
    #[prost(message, optional, tag = "1")]
    pub declared_bound: Option<ProtoEffectRow>,
    #[prost(message, optional, tag = "2")]
    pub inferred_effects: Option<ProtoEffectRow>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoEffectTag {
    #[prost(string, repeated, tag = "1")]
    pub path: Vec<String>,
    #[prost(string, tag = "2")]
    pub runtime_requirement: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoEffectExtension {
    #[prost(string, repeated, tag = "1")]
    pub child: Vec<String>,
    #[prost(string, repeated, tag = "2")]
    pub parent: Vec<String>,
}

#[allow(dead_code)]
#[derive(Clone, PartialEq, Message)]
pub struct ProtoActionContractsSection {
    #[prost(message, repeated, tag = "1")]
    pub summaries: Vec<ProtoActionSummary>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoActionSummary {
    #[prost(string, repeated, tag = "1")]
    pub action: Vec<String>,
    #[prost(string, repeated, tag = "2")]
    pub args: Vec<String>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoToolContractsSection {
    #[prost(message, repeated, tag = "1")]
    pub signatures: Vec<ProtoCallableSignature>,
    #[prost(message, repeated, tag = "2")]
    pub schemas: Vec<ProtoToolSchema>,
    #[prost(message, repeated, tag = "3")]
    pub bindings: Vec<ProtoToolBinding>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoToolSchema {
    #[prost(string, repeated, tag = "1")]
    pub tool: Vec<String>,
    #[prost(string, tag = "2")]
    pub schema_json: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoToolBinding {
    #[prost(string, tag = "1")]
    pub tool: String,
    #[prost(string, tag = "2")]
    pub kind: String,
    #[prost(string, tag = "3")]
    pub provider: String,
    #[prost(string, repeated, tag = "4")]
    pub effect_row: Vec<String>,
    #[prost(string, repeated, tag = "5")]
    pub action_row: Vec<String>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoTraceSpecContractsSection {
    #[prost(message, repeated, tag = "1")]
    pub trace_specs: Vec<ProtoNamedSignature>,
    #[prost(message, repeated, tag = "2")]
    pub summaries: Vec<ProtoTraceSpecSummary>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoTraceSpecSummary {
    #[prost(string, repeated, tag = "1")]
    pub trace_spec: Vec<String>,
    #[prost(message, repeated, tag = "3")]
    pub alternatives: Vec<ProtoTraceSpecAlternative>,
    #[prost(message, optional, tag = "4")]
    pub definition: Option<ProtoDefinitionKey>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoTraceSpecAlternative {
    #[prost(message, repeated, tag = "1")]
    pub clauses: Vec<ProtoTraceSpecClause>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoTraceSpecClause {
    #[prost(string, tag = "1")]
    pub kind: String,
    #[prost(message, optional, tag = "2")]
    pub pattern: Option<ProtoEffectRow>,
    #[prost(message, optional, tag = "3")]
    pub guard: Option<ProtoEffectRow>,
    #[prost(message, optional, tag = "4")]
    pub target: Option<ProtoEffectRow>,
    #[prost(message, optional, tag = "5")]
    pub obligation: Option<ProtoEffectRow>,
    #[prost(message, repeated, tag = "6")]
    pub selector_bounds: Vec<ProtoTraceSelectorBound>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoTraceSelectorBound {
    #[prost(string, tag = "1")]
    pub operand: String,
    #[prost(string, repeated, tag = "2")]
    pub effect_path: Vec<String>,
    #[prost(uint32, tag = "3")]
    pub argument: u32,
    #[prost(string, tag = "4")]
    pub binding: String,
    #[prost(string, repeated, tag = "5")]
    pub spec_path: Vec<String>,
    #[prost(message, repeated, tag = "6")]
    pub spec_args: Vec<ProtoType>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoReExport {
    #[prost(string, repeated, tag = "1")]
    pub from: Vec<String>,
    #[prost(string, repeated, tag = "2")]
    pub exported: Vec<String>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoPublicSymbolsSection {
    #[prost(message, repeated, tag = "1")]
    pub symbols: Vec<ProtoPublicSymbol>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoPublicSymbol {
    #[prost(string, tag = "1")]
    pub kind: String,
    #[prost(string, repeated, tag = "2")]
    pub path: Vec<String>,
    #[prost(string, tag = "3")]
    pub visibility: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoBinTarget {
    #[prost(string, tag = "1")]
    pub name: String,
    #[prost(string, tag = "2")]
    pub module: String,
    #[prost(string, tag = "3")]
    pub flow: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoConstructorContract {
    #[prost(string, repeated, tag = "1")]
    pub path: Vec<String>,
    #[prost(message, repeated, tag = "2")]
    pub generic_params: Vec<ProtoActionGenericParam>,
    #[prost(bool, tag = "3")]
    pub agent: bool,
    #[prost(message, repeated, tag = "4")]
    pub fields: Vec<ProtoConstructorField>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoConstructorField {
    #[prost(bool, optional, tag = "5")]
    pub default_bool: Option<bool>,
    #[prost(bool, tag = "4")]
    pub public: bool,
    #[prost(string, tag = "1")]
    pub name: String,
    #[prost(message, optional, tag = "2")]
    pub ty: Option<ProtoType>,
    #[prost(message, optional, tag = "3")]
    pub injection: Option<ProtoConstructorInjection>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoConstructorInjection {
    #[prost(message, optional, tag = "1")]
    pub action: Option<ProtoEffectRef>,
    #[prost(message, repeated, tag = "2")]
    pub generic_args: Vec<ProtoConstructorGenericArgument>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProtoConstructorGenericArgument {
    #[prost(oneof = "proto_constructor_generic_argument::Value", tags = "1, 2, 3")]
    pub value: Option<proto_constructor_generic_argument::Value>,
}

pub mod proto_constructor_generic_argument {
    #[derive(Clone, PartialEq, prost::Oneof)]
    #[allow(clippy::large_enum_variant)] // Match the existing inline protobuf type arguments.
    pub enum Value {
        #[prost(message, tag = "1")]
        Type(super::ProtoType),
        #[prost(message, tag = "2")]
        EffectRow(super::ProtoEffectRow),
        #[prost(bool, tag = "3")]
        Infer(bool),
    }
}
