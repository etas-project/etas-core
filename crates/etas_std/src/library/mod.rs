use crate::StdLibrarySourceId;
use std::sync::LazyLock;

/// Maintainer tooling can copy the source package from its Cargo checkout.
/// Installed compilers locate their SDK through the verified installation
/// manifest instead; this path is never a runtime library fallback.
pub fn source_checkout_manifest() -> &'static std::path::Path {
    std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/etas.toml"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StdLibrarySource {
    pub id: StdLibrarySourceId,
    pub virtual_path: &'static str,
    /// Legacy provider namespace for the embedded implementation. Source builds
    /// use the module declared in the .es file instead.
    pub module_path: &'static [&'static str],
    pub source: &'static str,
    pub dependencies: &'static [StdLibrarySourceId],
    pub implementations: &'static [&'static str],
}

const TEXT_ASSEMBLY_IMPLEMENTATIONS: &[&str] = &[
    "concat",
    "join",
    "repeat",
    "pad_start",
    "pad_end",
    "reverse_chars",
];
const TEXT_FORMAT_IMPLEMENTATIONS: &[&str] = &["format"];

// The embedded provider has its own private module. Include the same
// TextBuilder and usize methods as the source SDK, keeping one module header
// and one digest for the entire provider.
static TEXT_ASSEMBLY: LazyLock<String> = LazyLock::new(|| {
    let assembly = include_str!("../../library/std/text/assembly.es");
    let builder = include_str!("../../library/std/text/builder.es")
        .strip_prefix("module std.text;")
        .expect("builder belongs to std.text");
    let primitives = include_str!("../../library/std/core/primitives.es")
        .strip_prefix("module std.core;")
        .expect("primitive methods belong to std.core");
    format!("{assembly}{builder}{primitives}")
});

static SOURCES: LazyLock<[StdLibrarySource; 2]> = LazyLock::new(|| {
    [
        StdLibrarySource {
            id: StdLibrarySourceId::TextAssembly,
            virtual_path: "etas-std://library/std/text/assembly.es",
            module_path: &["__etas_std", "text", "assembly"],
            source: &TEXT_ASSEMBLY,
            dependencies: &[],
            implementations: TEXT_ASSEMBLY_IMPLEMENTATIONS,
        },
        StdLibrarySource {
            id: StdLibrarySourceId::TextFormat,
            virtual_path: "etas-std://library/std/text/format.es",
            module_path: &["__etas_std", "text", "format"],
            source: include_str!("../../library/std/text/format.es"),
            dependencies: &[],
            implementations: TEXT_FORMAT_IMPLEMENTATIONS,
        },
    ]
});

pub fn standard_library_sources() -> &'static [StdLibrarySource] {
    &*SOURCES
}

pub fn standard_library_source(id: StdLibrarySourceId) -> &'static StdLibrarySource {
    SOURCES
        .iter()
        .find(|source| source.id == id)
        .expect("every typed standard library source id has a bundled source asset")
}
