use super::*;

pub(super) fn register(builder: &mut StdRegistryBuilder, module: crate::StdModuleId) {
    for (name, params, kind, representation) in [
        (
            "MemoryWriteIntent",
            &["K", "V"][..],
            TypeDeclKind::Support,
            None,
        ),
        (
            "StorageOperationRef",
            &[][..],
            TypeDeclKind::Support,
            Some(StdType::Record(vec![
                StdRecordField::new("key", StdType::parse("string")),
                StdRecordField::new("fingerprint", StdType::parse("string")),
            ])),
        ),
        (
            "StorageError",
            &[][..],
            TypeDeclKind::Support,
            Some(StdType::Record(vec![
                StdRecordField::new("code", StdType::parse("string")),
                StdRecordField::new("message", StdType::parse("string")),
                StdRecordField::new(
                    "operation",
                    StdType::Option(Box::new(StdType::Named("StorageOperationRef".into()))),
                ),
            ])),
        ),
    ] {
        let mut decl = TypeDecl::generic(name, params, kind);
        decl.representation = representation;
        if name == "MemoryWriteIntent" {
            decl = decl.runtime_role(crate::RuntimeTypeRole::MemoryWriteIntent);
        }
        builder.symbol(
            module,
            name,
            StdSymbolKind::Type,
            StdDecl::Type(decl),
            "Storage preparation contract.",
        );
    }
    let condition = builder.symbol(
        module,
        "WriteCondition",
        StdSymbolKind::Type,
        StdDecl::Type(TypeDecl::generic("WriteCondition", &[], TypeDeclKind::Enum)),
        "Conditional mutation requirement.",
    );
    for name in ["Any", "Missing", "Exists"] {
        builder
            .enum_constructor(
                condition,
                FlowDecl::pure(name, &[], "std.memory.WriteCondition"),
                "Conditional mutation requirement.",
            )
            .expect("WriteCondition owner is registered");
        builder.symbol(
            module,
            name,
            StdSymbolKind::Value,
            StdDecl::Value(crate::ValueDecl::new(name, "WriteCondition")),
            "Conditional mutation requirement.",
        );
    }
    let match_constructor = builder
        .enum_constructor(
            condition,
            FlowDecl::pure("Match", &["MemoryVersion"], "std.memory.WriteCondition"),
            "Require the exact backend-issued version.",
        )
        .expect("WriteCondition owner is registered");
    builder
        .re_export(module, "Match", match_constructor)
        .expect("Match module export is unique");
    for (name, params, output, id, fallible) in [
        (
            "prepare_put",
            vec![
                store_type(),
                var("K"),
                var("V"),
                StdType::Named("WriteCondition".into()),
            ],
            applied("MemoryWriteIntent"),
            intrinsic::runtime::MEMORY_PREPARE_PUT,
            true,
        ),
        (
            "prepare_delete",
            vec![
                store_type(),
                var("K"),
                StdType::Named("WriteCondition".into()),
            ],
            applied("MemoryWriteIntent"),
            intrinsic::runtime::MEMORY_PREPARE_DELETE,
            true,
        ),
        (
            "operation_ref",
            vec![applied("MemoryWriteIntent")],
            StdType::Named("StorageOperationRef".into()),
            intrinsic::runtime::MEMORY_OPERATION_REF,
            false,
        ),
    ] {
        let symbol = builder.symbol_with_intrinsic(
            module,
            name,
            StdSymbolKind::Flow,
            StdDecl::Flow(FlowDecl {
                name: name.into(),
                type_params: vec![
                    crate::StdGenericParam::new("K"),
                    crate::StdGenericParam::new("V"),
                ],
                params,
                output,
                public_effects: if fallible {
                    vec![StdEffectRef::with_args(
                        &["Error"],
                        vec![StdStaticArg::Type(StdType::Named("StorageError".into()))],
                    )]
                } else {
                    Vec::new()
                },
                public_effect_tail: None,
                requested_action_tail: None,
                requested_actions: Vec::new(),
                source_method: None,
            }),
            "Prepare immutable write data or inspect its identity without accessing storage.",
            Some(IntrinsicDescriptor {
                id: StdIntrinsicId(id),
                qualified_path: vec!["std".into(), "memory".into(), name.into()],
                purity: IntrinsicPurity::Runtime,
                dispatch: IntrinsicDispatch::Runtime,
                lowering: LoweringHint::RuntimeCall,
                latent_effect: crate::IntrinsicLatentEffect::None,
                memory_access: IntrinsicMemoryAccess::None,
                runtime_requirement: crate::IntrinsicRuntimeRequirement::None,
            }),
        );
        if fallible {
            builder
                .memory_place_result(symbol, 0)
                .expect("memory preparation preserves its Store argument");
        }
    }
}

fn var(name: &str) -> StdType {
    StdType::Var(name.into())
}
fn applied(name: &str) -> StdType {
    StdType::NamedApplied {
        name: name.into(),
        args: vec![var("K"), var("V")],
    }
}
