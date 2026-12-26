use crate::{
    FlowDecl, StdDecl, StdRegistryBuilder, StdSymbolKind, TypeDecl, TypeDeclKind, ValueDecl,
};

pub fn register(builder: &mut StdRegistryBuilder) {
    let module = builder.module(&["std", "runtime", "trace"], "Trace metadata declarations.");
    for name in ["TraceLabel", "TraceRedaction", "TraceExport"] {
        builder.symbol(
            module,
            name,
            StdSymbolKind::Type,
            StdDecl::Type(TypeDecl::generic(name, &[], TypeDeclKind::Support)),
            "Trace support type.",
        );
    }
    builder.symbol(
        module,
        "Logical",
        StdSymbolKind::Value,
        StdDecl::Value(ValueDecl::runtime(crate::StdValueRole::LogicalTraceLabel)),
        "Logical trace stage label.",
    );

    builder.symbol(
        module,
        "VirtualStages",
        StdSymbolKind::Flow,
        StdDecl::Flow(FlowDecl::pure(
            "VirtualStages",
            &["Array[TraceLabel]"],
            "TraceLabel",
        )),
        "Trace label for a fused agent with virtual logical stages.",
    );
}
