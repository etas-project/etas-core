use crate::{
    EffectActionArgKind, EffectActionDecl, StdDecl, StdGenericParam, StdRecordField,
    StdRegistryBuilder, StdSymbolKind, StdType, TypeDecl, TypeDeclKind,
};

pub fn register(builder: &mut StdRegistryBuilder) {
    let module = builder.module(
        &["std", "runtime", "error"],
        "Runtime error effect support declarations.",
    );
    builder.symbol(
        module,
        "raise",
        StdSymbolKind::EffectAction,
        StdDecl::EffectAction(
            EffectActionDecl::local("Error", "raise", &["E"], "never")
                .with_effect_args(&[EffectActionArgKind::Type])
                .with_type_params(&[StdGenericParam::new("E")])
                .with_selector_param_names(&["E"])
                .with_stable_id(33),
        ),
        "Raise a typed error effect.",
    );
    for name in [
        "IndexError",
        "IOError",
        "SchemaError",
        "ValidationError",
        "ToolError",
        "ToolTimeout",
        "ToolDenied",
        "PolicyViolation",
        "PolicyDenied",
        "EffectBoundaryViolation",
        "SandboxViolation",
        "PromptInjectionRisk",
        "MissingCitation",
        "ModelFailure",
        "BudgetExceeded",
        "ProtocolViolation",
        "HumanRejected",
    ] {
        let mut declaration = TypeDecl::generic(name, &[], TypeDeclKind::Support);
        declaration.representation = match name {
            "ModelFailure" => Some(StdType::Record(vec![
                StdRecordField::new("category", StdType::parse("string")),
                StdRecordField::new(
                    "http_status",
                    StdType::Option(Box::new(StdType::parse("u16"))),
                ),
                StdRecordField::new("summary", StdType::parse("string")),
            ])),
            "BudgetExceeded" => Some(StdType::Record(vec![
                StdRecordField::new("resource", StdType::parse("string")),
                StdRecordField::new("limit", StdType::parse("u128")),
                StdRecordField::new("consumed", StdType::parse("u128")),
                StdRecordField::new(
                    "model_failure",
                    StdType::Option(Box::new(StdType::Named("ModelFailure".into()))),
                ),
            ])),
            _ => None,
        };
        let symbol = builder.symbol(
            module,
            name,
            StdSymbolKind::Type,
            StdDecl::Type(declaration),
            "Standard runtime error support type.",
        );
        if matches!(name, "BudgetExceeded" | "IndexError") {
            builder.prelude(name, symbol);
        }
    }
}
