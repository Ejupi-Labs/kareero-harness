pub(crate) mod contract;
// First inspection authority is issued only to the controlled native writers in tests.
#[cfg(any(test, all(target_os = "linux", feature = "cv-inspection-workspace")))]
pub(crate) mod native_custody;
pub(crate) mod plain_content;
#[cfg(any(
    all(test, unix),
    all(target_os = "linux", feature = "cv-inspection-workspace")
))]
pub(crate) mod role_evidence;
pub(crate) mod saved_file;

#[cfg(all(test, target_os = "linux", target_arch = "aarch64"))]
pub(crate) mod controlled_render;

#[cfg(all(test, target_os = "linux"))]
mod installed_toolchain_tests;

#[cfg(all(
    target_os = "linux",
    any(
        test,
        all(target_arch = "aarch64", feature = "cv-inspection-workspace")
    )
))]
pub(crate) mod installed_toolchain;

#[cfg(all(
    target_os = "linux",
    target_arch = "aarch64",
    any(test, feature = "cv-inspection-workspace")
))]
mod recorded_artifacts;
