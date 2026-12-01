//! Patch an AdvantageScope installation to load the embedded ASPL runtime.

mod core;
mod discovery;
mod process;

pub use core::codesign::{AdHocSigner, Signer};
pub use core::fuses::{FuseError, disable_asar_fuses};
pub use core::layout::{InstallInfo, validate_install};
pub use core::transaction::{
    IoFailure, PatchError, PatchFailure, PatchOutcome, Rollback, patch, patch_with_signer,
};
pub use discovery::{DiscoveredInstall, discover_in_roots, discover_installations};
pub use process::{ProcessStatus, check_running_policy, is_advantagescope_running};
