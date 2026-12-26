mod bootstrap;
pub use bootstrap::{compiler_contract_identity, compiler_contract_registry};
mod source_role;
mod storage;
mod value_equality;
pub use source_role::StdSourceRole;
pub use storage::{
    SOURCE_STORAGE_BUILD, SOURCE_STORAGE_VIEW, source_storage_method, source_storage_owner,
};
pub use value_equality::{SOURCE_VALUE_EQUALITY_METHOD, source_value_equality_owner};
mod execution_role;
pub use execution_role::{StdExecutionRole, StreamCursorOp};
mod collection;
mod completion;
pub use collection::{StdCollectionIntrinsic, StdCollectionKind, StdCollectionOperation};
pub mod id;
pub use completion::{IntrinsicCompletionSemantics, intrinsic_completion_semantics};
pub mod lowering;
pub mod pure;
pub mod runtime;
pub mod signature;
pub mod static_string;
pub mod task;

pub use id::StdIntrinsicId;
pub use lowering::{LoweringHint, StdActionReducer, StdTaskIntrinsic};
pub use signature::{
    IntrinsicDescriptor, IntrinsicDispatch, IntrinsicLatentEffect, IntrinsicMemoryAccess,
    IntrinsicPurity, IntrinsicRuntimeRequirement,
};
pub use static_string::{
    IntrinsicStaticStringSemantics, StaticStringTransform, intrinsic_static_string_semantics,
};
