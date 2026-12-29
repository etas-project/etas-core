use super::{StdGenericParam, StdType};

#[derive(
    serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq, etas_core::RetainedSize,
)]
pub struct EffectDecl {
    pub name: String,
    pub params: Vec<StdGenericParam>,
    pub extends: Vec<String>,
    pub core: bool,
    pub stable_id: Option<u32>,
    pub runtime_requirement: Option<StdRuntimeRequirement>,
    pub high_impact_ack: bool,
}

impl EffectDecl {
    pub fn core(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            params: Vec::new(),
            extends: Vec::new(),
            core: true,
            stable_id: None,
            runtime_requirement: None,
            high_impact_ack: false,
        }
    }

    pub fn generic_core(name: &str, params: &[&str]) -> Self {
        Self {
            name: name.to_owned(),
            params: params
                .iter()
                .map(|param| StdGenericParam::new(param))
                .collect(),
            extends: Vec::new(),
            core: true,
            stable_id: None,
            runtime_requirement: None,
            high_impact_ack: false,
        }
    }

    pub fn standard(name: &str, extends: &[&str]) -> Self {
        Self {
            name: name.to_owned(),
            params: Vec::new(),
            extends: extends.iter().map(|effect| (*effect).to_owned()).collect(),
            core: false,
            stable_id: None,
            runtime_requirement: None,
            high_impact_ack: false,
        }
    }

    pub fn with_stable_id(mut self, stable_id: u32) -> Self {
        self.stable_id = Some(stable_id);
        self
    }

    pub fn with_runtime_requirement(mut self, requirement: StdRuntimeRequirement) -> Self {
        self.runtime_requirement = Some(requirement);
        self
    }

    pub fn with_high_impact_ack(mut self) -> Self {
        self.high_impact_ack = true;
        self
    }
}

#[derive(
    serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq, etas_core::RetainedSize,
)]
pub struct EffectActionDecl {
    pub owner: String,
    pub name: String,
    pub type_params: Vec<StdGenericParam>,
    pub params: Vec<StdType>,
    pub effect_args: Vec<EffectActionArgKind>,
    pub selector_param_names: Vec<String>,
    pub output: StdType,
    pub stable_id: Option<u32>,
    pub runtime_requirement: Option<StdRuntimeRequirement>,
    pub high_impact_ack: bool,
    pub compiler_role: Option<CompilerActionRole>,
    /// None means no standard handler. An explicit empty row means a handler
    /// exists and produces no escaping effects.
    pub default_handler_effects: Option<Vec<super::StdEffectRef>>,
    /// Open tail produced by the default handler, naming an `effect` binder.
    pub default_handler_effect_tail: Option<String>,
}

#[derive(
    serde::Serialize,
    serde::Deserialize,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    etas_core::RetainedSize,
)]
pub enum CompilerActionRole {
    AgentInference,
    AgentStep,
    TaskYield,
    TaskAwait,
}

#[derive(
    serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq, etas_core::RetainedSize,
)]
pub enum EffectActionArgKind {
    Type,
    MemoryPlace,
    StaticResourcePath { ty: std::borrow::Cow<'static, str> },
    StringPattern,
}

#[derive(
    serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq, etas_core::RetainedSize,
)]
pub enum StdRuntimeRequirement {
    Agentic,
    ToolCall,
    HostAuthority,
    DurableMemory,
    Approval,
    Checkpoint,
    Time,
    Network,
    Tcp,
    Stream,
    Tls,
    Browser,
    Console,
    FileIO,
    Command,
    SecretAccess,
    Compiler,
    RuntimeHandler,
    TaskScheduler,
    Clipboard,
    Ui,
    Notification,
}

impl EffectActionDecl {
    pub fn new(owner: &str, name: &str, params: &[&str], output: &str) -> Self {
        Self::typed(
            owner,
            name,
            params.iter().map(|param| StdType::parse(param)).collect(),
            StdType::parse(output),
        )
    }

    pub fn typed(owner: &str, name: &str, params: Vec<StdType>, output: StdType) -> Self {
        Self {
            owner: owner.to_owned(),
            name: name.to_owned(),
            type_params: Vec::new(),
            params,
            effect_args: Vec::new(),
            selector_param_names: Vec::new(),
            output,
            stable_id: None,
            runtime_requirement: None,
            high_impact_ack: false,
            compiler_role: None,
            default_handler_effects: None,
            default_handler_effect_tail: None,
        }
    }

    pub fn local(owner: &str, name: &str, params: &[&str], output: &str) -> Self {
        Self::new(owner, name, params, output)
    }

    pub fn with_compiler_role(mut self, role: CompilerActionRole) -> Self {
        self.compiler_role = Some(role);
        self
    }

    pub fn with_default_handler_effects(mut self, effects: Vec<super::StdEffectRef>) -> Self {
        self.default_handler_effects = Some(effects);
        self
    }

    pub fn with_default_handler_effect_tail(mut self, name: &str) -> Self {
        self.default_handler_effects.get_or_insert_with(Vec::new);
        self.default_handler_effect_tail = Some(name.to_owned());
        self
    }

    pub fn with_effect_args(mut self, effect_args: &[EffectActionArgKind]) -> Self {
        self.effect_args = effect_args.to_vec();
        // Non-Type selectors may be anonymous. Type selectors must subsequently
        // name a declared type parameter; registry validation enforces this.
        self.selector_param_names = vec![String::new(); effect_args.len()];
        self
    }

    pub fn with_type_params(mut self, type_params: &[StdGenericParam]) -> Self {
        self.type_params = type_params.to_vec();
        self
    }

    pub fn with_selector_param_names(mut self, names: &[&str]) -> Self {
        self.selector_param_names = names.iter().map(|name| (*name).to_owned()).collect();
        self
    }

    pub fn with_stable_id(mut self, stable_id: u32) -> Self {
        self.stable_id = Some(stable_id);
        self
    }

    pub fn with_runtime_requirement(mut self, requirement: StdRuntimeRequirement) -> Self {
        self.runtime_requirement = Some(requirement);
        self
    }

    pub fn with_high_impact_ack(mut self) -> Self {
        self.high_impact_ack = true;
        self
    }
}
