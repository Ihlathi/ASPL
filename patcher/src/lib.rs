//! Patch an AdvantageScope installation to load the embedded ASPL runtime.

mod core;

pub use core::codesign::{AdHocSigner, Signer};
pub use core::fuses::{FuseError, disable_asar_fuses};
pub use core::transaction::{
    IoFailure, PatchError, PatchFailure, PatchOutcome, Rollback, patch, patch_with_signer,
};
