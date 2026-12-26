use crate::{
    FlowDecl, IntrinsicDescriptor, IntrinsicDispatch, IntrinsicLatentEffect, IntrinsicMemoryAccess,
    IntrinsicPurity, IntrinsicRuntimeRequirement, LoweringHint, StdDecl, StdEffectRef,
    StdEffectRowExpr, StdGenericParam, StdIntrinsicId, StdRegistryBuilder, StdSymbolKind,
    StdTaskIntrinsic, StdType, intrinsic,
};

pub(super) fn register(builder: &mut StdRegistryBuilder, module: crate::StdModuleId) {
    register_flow(
        builder,
        module,
        FlowDecl {
            name: "run".into(),
            type_params: task_generics(),
            params: vec![StdType::Function {
                input: vec![scheduler_type()],
                output: Box::new(StdType::Var("T".into())),
                effects: StdEffectRowExpr::param("E"),
            }],
            output: StdType::Var("T".into()),
            public_effects: vec![],
            public_effect_tail: Some("E".into()),
            requested_actions: vec![],
            requested_action_tail: None,
            source_method: None,
        },
        intrinsic::task::RUN,
        StdTaskIntrinsic::Run,
        IntrinsicDispatch::Runtime,
        &["std", "task", "run"],
        "Run a structured scheduler scope and wait for all owned tasks to settle.",
    );

    register_flow(
        builder,
        module,
        FlowDecl {
            name: "start".into(),
            type_params: task_generics(),
            params: vec![StdType::Function {
                input: vec![],
                output: Box::new(StdType::Var("T".into())),
                effects: StdEffectRowExpr::param("E"),
            }],
            output: task_type(),
            public_effects: vec![],
            public_effect_tail: Some("E".into()),
            requested_actions: vec![],
            requested_action_tail: None,
            source_method: None,
        },
        intrinsic::task::START,
        StdTaskIntrinsic::Start,
        IntrinsicDispatch::Runtime,
        &["std", "task", "start"],
        "Start a task immediately in the scheduler scope and expose its full behavior.",
    );

    register_flow(
        builder,
        module,
        FlowDecl {
            name: "await".into(),
            type_params: task_generics(),
            params: vec![task_type()],
            output: StdType::Var("T".into()),
            public_effects: vec![StdEffectRef::new(&["Async"])],
            public_effect_tail: None,
            requested_actions: vec![StdEffectRef::new(&[
                "std", "task", "actions", "Async", "await",
            ])],
            requested_action_tail: None,
            source_method: None,
        },
        intrinsic::task::AWAIT,
        StdTaskIntrinsic::Await,
        IntrinsicDispatch::LoweringOnly,
        &["std", "task", "await"],
        "Perform Async.await so the active scheduler handler can intercept suspension.",
    );

    let scheduler = builder.module(
        &["std", "task", "scheduler"],
        "Compiler-facing scheduler continuation transfers.",
    );
    register_flow(
        builder,
        scheduler,
        FlowDecl {
            name: "requeue".into(),
            type_params: vec![StdGenericParam::new("T")],
            params: vec![
                scheduler_type(),
                continuation_type(StdType::Var("T".into())),
                StdType::Var("T".into()),
            ],
            output: StdType::parse("never"),
            public_effects: vec![],
            public_effect_tail: None,
            requested_actions: vec![],
            requested_action_tail: None,
            source_method: None,
        }
        .with_value_method("std.task.Scheduler", "requeue"),
        intrinsic::task::REQUEUE,
        StdTaskIntrinsic::Requeue,
        IntrinsicDispatch::LoweringOnly,
        &["std", "task", "scheduler", "requeue"],
        "Consume a yielded continuation and append it to the scheduler ready queue.",
    );
    register_flow(
        builder,
        scheduler,
        FlowDecl {
            name: "park".into(),
            type_params: task_generics(),
            params: vec![
                scheduler_type(),
                task_type(),
                continuation_type(StdType::Var("T".into())),
            ],
            output: StdType::parse("never"),
            public_effects: vec![],
            public_effect_tail: None,
            requested_actions: vec![],
            requested_action_tail: None,
            source_method: None,
        }
        .with_value_method("std.task.Scheduler", "park"),
        intrinsic::task::PARK,
        StdTaskIntrinsic::Park,
        IntrinsicDispatch::LoweringOnly,
        &["std", "task", "scheduler", "park"],
        "Atomically register a continuation as a task waiter or resume it from terminal state.",
    );

    register_combinators(builder, module);
}

fn register_combinators(builder: &mut StdRegistryBuilder, module: crate::StdModuleId) {
    let join = register_flow(
        builder,
        module,
        tuple_decl("join", &["A", "B"]),
        intrinsic::task::JOIN_TUPLE,
        StdTaskIntrinsic::JoinTuple,
        IntrinsicDispatch::Runtime,
        &["std", "task", "join"],
        "Run fixed or homogeneous jobs concurrently and preserve source result order.",
    );
    register_overload(builder, join, join_array_decl());

    let try_join = register_flow(
        builder,
        module,
        error_array_decl(
            "try_join",
            StdType::Result {
                ok: Box::new(StdType::Array(Box::new(StdType::Var("T".into())))),
                err: Box::new(StdType::Var("X".into())),
            },
        ),
        intrinsic::task::TRY_JOIN,
        StdTaskIntrinsic::TryJoin,
        IntrinsicDispatch::Runtime,
        &["std", "task", "try_join"],
        "Run homogeneous jobs fail-fast and return the primary typed error as Result.",
    );
    let collect = register_flow(
        builder,
        module,
        error_array_decl(
            "collect",
            StdType::Array(Box::new(StdType::Result {
                ok: Box::new(StdType::Var("T".into())),
                err: Box::new(StdType::Var("X".into())),
            })),
        ),
        intrinsic::task::COLLECT,
        StdTaskIntrinsic::Collect,
        IntrinsicDispatch::Runtime,
        &["std", "task", "collect"],
        "Run every homogeneous job and retain an input-ordered Result for each branch.",
    );

    for (name, symbol) in [("join", join), ("try_join", try_join), ("collect", collect)] {
        for arity in [0, 2, 3, 4] {
            if symbol != join || arity != 2 {
                register_overload(
                    builder,
                    symbol,
                    tuple_decl(name, &["A", "B", "C", "D"][..arity]),
                );
            }
        }
    }

    let mut race = error_array_decl("race", StdType::Var("T".into()));
    race.public_effects.push(error_effect());
    let race = register_flow(
        builder,
        module,
        race,
        intrinsic::task::RACE,
        StdTaskIntrinsic::Race,
        IntrinsicDispatch::Runtime,
        &["std", "task", "race"],
        "Return the first successful branch and propagate a deterministic error if all fail.",
    );

    let mut pure = join_array_decl();
    pure.name = "race".into();
    pure.type_params = vec![StdGenericParam::new("T")];
    pure.params = vec![StdType::Array(Box::new(job_type(
        StdType::Var("T".into()),
        StdEffectRowExpr::closed(vec![]),
    )))];
    pure.output = StdType::Var("T".into());
    pure.public_effect_tail = None;
    register_overload(builder, race, pure);

    register_flow(
        builder,
        module,
        map_decl(false),
        intrinsic::task::MAP_CONCURRENT,
        StdTaskIntrinsic::MapConcurrent,
        IntrinsicDispatch::Runtime,
        &["std", "task", "map_concurrent"],
        "Map an array concurrently with stable input-to-output ordering.",
    );
    register_flow(
        builder,
        module,
        map_decl(true),
        intrinsic::task::MAP_CONCURRENT_COLLECT,
        StdTaskIntrinsic::MapConcurrentCollect,
        IntrinsicDispatch::Runtime,
        &["std", "task", "map_concurrent_collect"],
        "Map an array concurrently and retain an input-ordered Result for every item.",
    );
}

fn register_overload(
    builder: &mut StdRegistryBuilder,
    symbol: crate::StdSymbolId,
    declaration: FlowDecl,
) {
    builder
        .flow_overload(symbol, with_limits(declaration.clone()))
        .expect("task combinator accepts explicit limits");
    builder
        .flow_overload(symbol, declaration)
        .expect("task overload preserves its registered identity");
}

// The bootstrap registry expresses default arguments as arity overloads.
fn with_limits(mut declaration: FlowDecl) -> FlowDecl {
    declaration
        .params
        .push(StdType::Array(Box::new(StdType::Named(
            "std.runtime.limits.Limit".into(),
        ))));
    declaration
}

fn group_errors() -> Vec<StdEffectRef> {
    ["std.task.TaskError", "std.runtime.error.BudgetExceeded"]
        .into_iter()
        .map(|ty| StdEffectRef::typed(&["Error"], StdType::Named(ty.into())))
        .collect()
}

fn tuple_decl(name: &str, outputs: &[&str]) -> FlowDecl {
    let mut type_params = outputs
        .iter()
        .map(|name| StdGenericParam::new(name))
        .collect::<Vec<_>>();
    if name == "try_join" || (name == "collect" && !outputs.is_empty()) {
        type_params.push(StdGenericParam::new("X"));
    }
    if !outputs.is_empty() {
        type_params.push(StdGenericParam::effect_row("E"));
    }
    let wrap = |ty| StdType::Result {
        ok: Box::new(ty),
        err: Box::new(StdType::Var("X".into())),
    };
    let mut branches = Vec::new();
    let mut results = Vec::new();
    for ty in outputs {
        let ty = StdType::Var((*ty).into());
        let effects = if name == "join" {
            StdEffectRowExpr::param("E")
        } else {
            StdEffectRowExpr::with_tail(vec![error_effect()], "E")
        };
        branches.push(job_type(ty.clone(), effects));
        results.push(if name == "collect" { wrap(ty) } else { ty });
    }
    let tuple = |items: Vec<StdType>| {
        if items.is_empty() {
            StdType::parse("unit")
        } else {
            StdType::Tuple(items)
        }
    };
    let output = tuple(results);
    FlowDecl {
        name: name.into(),
        type_params,
        params: vec![tuple(branches)],
        output: if name == "try_join" {
            wrap(output)
        } else {
            output
        },
        public_effects: group_errors(),
        public_effect_tail: (!outputs.is_empty()).then(|| "E".into()),
        requested_actions: vec![],
        requested_action_tail: None,
        source_method: None,
    }
}

fn join_array_decl() -> FlowDecl {
    FlowDecl {
        name: "join".into(),
        type_params: task_generics(),
        params: vec![StdType::Array(Box::new(job_type(
            StdType::Var("T".into()),
            StdEffectRowExpr::param("E"),
        )))],
        output: StdType::Array(Box::new(StdType::Var("T".into()))),
        public_effects: group_errors(),
        public_effect_tail: Some("E".into()),
        requested_actions: vec![],
        requested_action_tail: None,
        source_method: None,
    }
}

fn error_array_decl(name: &str, output: StdType) -> FlowDecl {
    FlowDecl {
        name: name.into(),
        type_params: vec![
            StdGenericParam::new("T"),
            StdGenericParam::new("X"),
            StdGenericParam::effect_row("E"),
        ],
        params: vec![StdType::Array(Box::new(job_type(
            StdType::Var("T".into()),
            StdEffectRowExpr::with_tail(vec![error_effect()], "E"),
        )))],
        output,
        public_effects: group_errors(),
        public_effect_tail: Some("E".into()),
        requested_actions: vec![],
        requested_action_tail: None,
        source_method: None,
    }
}

fn map_decl(collect: bool) -> FlowDecl {
    let mut type_params = vec![StdGenericParam::new("A"), StdGenericParam::new("B")];
    if collect {
        type_params.push(StdGenericParam::new("X"));
    }
    type_params.push(StdGenericParam::effect_row("E"));
    let effects = if collect {
        StdEffectRowExpr::with_tail(vec![error_effect()], "E")
    } else {
        StdEffectRowExpr::param("E")
    };
    let output = if collect {
        StdType::Result {
            ok: Box::new(StdType::Var("B".into())),
            err: Box::new(StdType::Var("X".into())),
        }
    } else {
        StdType::Var("B".into())
    };
    FlowDecl {
        name: if collect {
            "map_concurrent_collect".into()
        } else {
            "map_concurrent".into()
        },
        type_params,
        params: vec![
            StdType::Array(Box::new(StdType::Var("A".into()))),
            job_type_with_input(StdType::Var("A".into()), StdType::Var("B".into()), effects),
        ],
        output: StdType::Array(Box::new(output)),
        public_effects: group_errors(),
        public_effect_tail: Some("E".into()),
        requested_actions: vec![],
        requested_action_tail: None,
        source_method: None,
    }
}

fn job_type(output: StdType, effects: StdEffectRowExpr) -> StdType {
    StdType::Function {
        input: vec![],
        output: Box::new(output),
        effects,
    }
}

fn job_type_with_input(input: StdType, output: StdType, effects: StdEffectRowExpr) -> StdType {
    StdType::Function {
        input: vec![input],
        output: Box::new(output),
        effects,
    }
}

fn error_effect() -> StdEffectRef {
    StdEffectRef::typed(&["Error"], StdType::Var("X".into()))
}

#[allow(clippy::too_many_arguments)]
fn register_flow(
    builder: &mut StdRegistryBuilder,
    module: crate::StdModuleId,
    declaration: FlowDecl,
    id: u32,
    operation: StdTaskIntrinsic,
    dispatch: IntrinsicDispatch,
    path: &[&str],
    docs: &str,
) -> crate::StdSymbolId {
    let name = declaration.name.clone();
    let symbol = builder.symbol_with_intrinsic(
        module,
        &name,
        StdSymbolKind::Flow,
        StdDecl::Flow(declaration.clone()),
        docs,
        Some(IntrinsicDescriptor {
            id: StdIntrinsicId(id),
            qualified_path: path.iter().map(|segment| (*segment).to_owned()).collect(),
            purity: IntrinsicPurity::Runtime,
            dispatch,
            lowering: LoweringHint::Task(operation),
            latent_effect: IntrinsicLatentEffect::None,
            memory_access: IntrinsicMemoryAccess::None,
            runtime_requirement: IntrinsicRuntimeRequirement::TaskScheduler,
        }),
    );
    if matches!(
        operation,
        StdTaskIntrinsic::JoinTuple
            | StdTaskIntrinsic::TryJoin
            | StdTaskIntrinsic::Collect
            | StdTaskIntrinsic::Race
            | StdTaskIntrinsic::MapConcurrent
            | StdTaskIntrinsic::MapConcurrentCollect
    ) {
        builder
            .flow_overload(symbol, with_limits(declaration))
            .expect("task combinator accepts explicit limits");
        builder.prelude(&name, symbol);
    }
    symbol
}

fn task_generics() -> Vec<StdGenericParam> {
    vec![StdGenericParam::new("T"), StdGenericParam::effect_row("E")]
}

fn task_type() -> StdType {
    StdType::Task {
        output: Box::new(StdType::Var("T".into())),
        effects: StdEffectRowExpr::param("E"),
    }
}

fn scheduler_type() -> StdType {
    StdType::Named("std.task.Scheduler".into())
}

fn continuation_type(output: StdType) -> StdType {
    StdType::NamedApplied {
        name: "std.task.Continuation".into(),
        args: vec![output],
    }
}
