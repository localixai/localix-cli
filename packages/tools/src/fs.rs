//! Files as the tools change and read them: [`PatchTool`] (`apply_patch`) carries out a patch:
//! files changed, created, deleted or moved, through a [`Workspace`](crate::workspace::Workspace),
//! the gate asked first (ARCHITECTURE.md B1, B5). [`named_paths`] says which files a patch names,
//! [`operations`] what it does to each.

mod atomic;
mod diff;
mod patch;

pub(crate) use atomic::write as write_whole;
pub use patch::PatchTool;
pub use patch::paths as named_paths;
pub use patch::{Operation, operations};
