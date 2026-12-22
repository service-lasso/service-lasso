//! Disposable interoperability proofs; never accepts an existing workspace.
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::Rehearsal;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::Rehearsal;
