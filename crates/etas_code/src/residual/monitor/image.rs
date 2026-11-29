//! Portable monitor rules. Checked constructors re-establish pattern and
//! template identities on load. Invocation state belongs to the interpreter.
use super::{
    AlternativeLimits, CompiledTraceAlternatives, SymbolicTraceAlternatives, SymbolicTraceRule,
    TraceAlternativesTemplate, TraceComponentMonitor,
};
use crate::{
    DefinitionKey,
    contract::CanonicalEffect,
    descriptor::{DescriptorLimits, EffectTargetInfo},
    residual::pattern::{
        ActionPattern, ActionPatternTemplate, ActionSelectorTemplate, PatternTemplateLimits,
    },
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Serialize, Deserialize)]
pub struct TraceMonitorImage(Rules);

#[derive(Serialize, Deserialize)]
enum Rules {
    Concrete {
        template: TraceAlternativesTemplate,
        patterns: Vec<(CanonicalEffect, Vec<DefinitionKey>)>,
    },
    Symbolic(Vec<Vec<SymbolicTraceRule<Pattern>>>),
}

#[derive(Serialize, Deserialize)]
struct Pattern {
    target: EffectTargetInfo,
    selectors: Vec<ActionSelectorTemplate>,
    family_members: Vec<DefinitionKey>,
}

impl From<&ActionPatternTemplate> for Pattern {
    fn from(value: &ActionPatternTemplate) -> Self {
        Self {
            target: value.target().clone(),
            selectors: value.selectors().to_vec(),
            family_members: value.family_members().to_vec(),
        }
    }
}

impl Pattern {
    fn restore(self, limits: PatternTemplateLimits) -> Option<ActionPatternTemplate> {
        ActionPatternTemplate::new(self.target, self.selectors, self.family_members, limits).ok()
    }
}

impl TraceMonitorImage {
    pub fn capture(monitor: &TraceComponentMonitor) -> Self {
        Self(match monitor {
            TraceComponentMonitor::Concrete(m) => Rules::Concrete {
                template: m.template().clone(),
                patterns: m
                    .patterns()
                    .values()
                    .map(|p| (p.effect().clone(), p.family_members().to_vec()))
                    .collect(),
            },
            TraceComponentMonitor::Symbolic(m) => Rules::Symbolic(
                m.alternatives()
                    .iter()
                    .map(|group| {
                        group
                            .iter()
                            .map(|rule| match rule {
                                SymbolicTraceRule::Allow(p) => SymbolicTraceRule::Allow(p.into()),
                                SymbolicTraceRule::Deny(p) => SymbolicTraceRule::Deny(p.into()),
                                SymbolicTraceRule::Before { guard, target } => {
                                    SymbolicTraceRule::Before {
                                        guard: guard.into(),
                                        target: target.into(),
                                    }
                                }
                            })
                            .collect()
                    })
                    .collect(),
            ),
        })
    }

    pub fn restore(
        self,
        limits: AlternativeLimits,
        descriptors: DescriptorLimits,
    ) -> Option<TraceComponentMonitor> {
        Some(match self.0 {
            Rules::Concrete { template, patterns } => {
                let mut resolved = BTreeMap::new();
                for (effect, members) in patterns {
                    let pattern = if members.is_empty() {
                        ActionPattern::new(effect, limits.evidence.pattern)
                    } else {
                        ActionPattern::from_effect_family(effect, members, limits.evidence.pattern)
                    }
                    .ok()?;
                    resolved.insert(pattern.id(), pattern);
                }
                TraceComponentMonitor::Concrete(Arc::new(
                    CompiledTraceAlternatives::from_template(&template, &resolved, limits).ok()?,
                ))
            }
            Rules::Symbolic(groups) => {
                let types = crate::residual::type_template::TypeTemplateLimits::default();
                let patterns = PatternTemplateLimits {
                    pattern: limits.evidence.pattern,
                    types,
                    descriptor: descriptors,
                    max_binding_steps: types.max_work,
                };
                let groups = groups
                    .into_iter()
                    .map(|group| {
                        group
                            .into_iter()
                            .map(|rule| {
                                Some(match rule {
                                    SymbolicTraceRule::Allow(p) => {
                                        SymbolicTraceRule::Allow(p.restore(patterns)?)
                                    }
                                    SymbolicTraceRule::Deny(p) => {
                                        SymbolicTraceRule::Deny(p.restore(patterns)?)
                                    }
                                    SymbolicTraceRule::Before { guard, target } => {
                                        SymbolicTraceRule::Before {
                                            guard: guard.restore(patterns)?,
                                            target: target.restore(patterns)?,
                                        }
                                    }
                                })
                            })
                            .collect::<Option<Vec<_>>>()
                    })
                    .collect::<Option<Vec<_>>>()?;
                TraceComponentMonitor::Symbolic(
                    SymbolicTraceAlternatives::new(groups, limits).ok()?,
                )
            }
        })
    }
}
