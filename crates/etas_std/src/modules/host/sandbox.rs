use crate::{StdDecl, StdRegistryBuilder, StdSymbolKind, TypeDecl, TypeDeclKind, ValueDecl};

pub fn register(builder: &mut StdRegistryBuilder) {
    let module = builder.module(&["std", "host", "sandbox"], "Command sandbox support.");
    builder.symbol(
        module,
        "SandboxProfile",
        StdSymbolKind::Type,
        StdDecl::Type(TypeDecl::generic(
            "SandboxProfile",
            &[],
            TypeDeclKind::Support,
        )),
        "Compiler-known support type for command sandbox profiles.",
    );

    builder.symbol(
        module,
        "DefaultCommandSandbox",
        StdSymbolKind::Value,
        StdDecl::Value(ValueDecl::runtime(
            crate::StdValueRole::DefaultCommandSandbox,
        )),
        "Default command sandbox descriptor.",
    );
}
