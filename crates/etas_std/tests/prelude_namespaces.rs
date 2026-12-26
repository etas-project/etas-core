use etas_std::{
    StdDecl, StdNamespace, StdPrelude, StdRegistryBuilder, StdRegistryVersion, StdSymbolId,
    StdSymbolKind, TypeDecl, TypeDeclKind, standard_registry,
};

#[test]
fn prelude_only_exports_the_secret_effect() {
    let registry = standard_registry();
    assert_eq!(
        registry.lookup_prelude("Secret").unwrap().kind,
        StdSymbolKind::Effect
    );
    assert!(
        registry
            .lookup_prelude_in_namespace("Secret", StdNamespace::Type)
            .is_none()
    );
    assert_eq!(
        registry
            .lookup_qualified(&["std", "security", "trust", "Secret"])
            .unwrap()
            .kind,
        StdSymbolKind::Type
    );
    assert_eq!(
        registry
            .lookup_prelude_in_namespace("Secret", StdNamespace::Effect)
            .unwrap()
            .qualified_path,
        ["std", "effects", "Secret"],
    );
}

#[test]
fn standard_prelude_matches_the_language_inventory() {
    let registry = standard_registry();
    let mut actual = registry
        .prelude()
        .symbols()
        .map(|binding| binding.name.as_str())
        .collect::<Vec<_>>();
    let mut expected = "
        bool bytes char f32 f64 i128 i16 i32 i64 i8 isize never string u128 u16 u32 u64 u8 unit usize
        Option Some None Result Ok Err Array List Map Set Range Slice Iter Index assert abort
        Active Autonomous Prompt PromptEncode Message Schema Trusted Untrusted Public Sanitized
        Agentic Network FileIO Command Memory Secret Time Human Error Approval Console Inject Async
        Limit Iterations Tokens ContextTokens Cost WallTime Attempts Concurrency
        join try_join collect race map_concurrent map_concurrent_collect BudgetExceeded IndexError IOError
    ".split_whitespace().collect::<Vec<_>>();
    actual.sort_unstable();
    expected.sort_unstable();
    assert_eq!(actual, expected);
}

#[test]
fn ambiguous_prelude_lookup_never_uses_registration_order() {
    for ids in [
        [StdSymbolId(3), StdSymbolId(7)],
        [StdSymbolId(7), StdSymbolId(3)],
    ] {
        let mut prelude = StdPrelude::default();
        for id in ids {
            prelude.insert("Shared", id);
        }
        assert!(prelude.lookup("Shared").is_none());
        assert_eq!(prelude.candidates("Shared").count(), 2);
        prelude.insert("Shared", ids[0]);
        assert_eq!(prelude.candidates("Shared").count(), 2);
    }
}

#[test]
fn registry_rejects_conflicting_bindings_in_one_prelude_namespace() {
    let mut builder = StdRegistryBuilder::new(StdRegistryVersion::phase1());
    for module in ["first", "second"] {
        let module = builder.module(&["std", module], "test");
        let symbol = builder.symbol(
            module,
            "Shared",
            StdSymbolKind::Type,
            StdDecl::Type(TypeDecl::generic("Shared", &[], TypeDeclKind::Struct)),
            "test",
        );
        builder.prelude("Shared", symbol);
    }
    let error = builder.try_finish().expect_err("ambiguous type prelude");
    assert_eq!(error.symbol, "Shared");
    assert!(error.reason.contains("same namespace"), "{error}");
}

#[test]
fn registry_rejects_unregistered_prelude_symbols() {
    let mut builder = StdRegistryBuilder::new(StdRegistryVersion::phase1());
    builder.prelude("Missing", StdSymbolId(27));
    let error = builder.try_finish().expect_err("missing prelude target");
    assert!(error.reason.contains("unregistered symbol"), "{error}");
}
