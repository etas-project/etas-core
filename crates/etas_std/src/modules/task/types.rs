use crate::{
    FlowDecl, RuntimeTypeRole, StdDecl, StdGenericParam, StdRegistryBuilder, StdSymbolKind,
    TypeDecl, TypeDeclKind,
};

pub(super) fn register(builder: &mut StdRegistryBuilder, module: crate::StdModuleId) {
    let owner = builder.symbol(
        module,
        "TaskError",
        StdSymbolKind::Type,
        StdDecl::Type(TypeDecl::generic("TaskError", &[], TypeDeclKind::Enum)),
        "Recoverable task admission errors and the empty race outcome.",
    );
    for name in ["EmptyRace", "InvalidConcurrency", "InvalidLimit"] {
        builder
            .enum_constructor(
                owner,
                FlowDecl::pure(name, &[], "std.task.TaskError"),
                "A recoverable task group failure.",
            )
            .expect("TaskError owner is registered");
    }
    for (name, params, role, docs) in [
        (
            "Task",
            vec![StdGenericParam::new("T"), StdGenericParam::effect_row("E")],
            RuntimeTypeRole::Task,
            "Opaque handle to a task owned by the surrounding scheduler scope.",
        ),
        (
            "Scheduler",
            vec![],
            RuntimeTypeRole::Scheduler,
            "Opaque scheduler handle valid only inside its run scope.",
        ),
        (
            "Continuation",
            vec![StdGenericParam::new("T")],
            RuntimeTypeRole::Continuation,
            "Affine continuation token consumed by a scheduler transfer.",
        ),
    ] {
        builder.symbol(
            module,
            name,
            StdSymbolKind::Type,
            StdDecl::Type(
                TypeDecl::generic_params(name, params, TypeDeclKind::Support)
                    .runtime_role(role)
                    .intrinsic_only(),
            ),
            docs,
        );
    }
}
