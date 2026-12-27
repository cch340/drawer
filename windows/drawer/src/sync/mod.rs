//! Sync: the same snippets and settings on all of a person's devices, through a hidden folder
//! in their Google Drive. How it works, and the format, is in `docs/modules/sync.md`; the Mac
//! app has the same rules, and both run `shared/sync-cases.json`.
//!
//! - `doc`: what's synced, as every device keeps it, and how two copies become one. Pure
//! - `engine`: what changed here since last time, and what has to change here. Pure
//! - `backup`: the copies kept before sync changes anything

pub mod backup;
#[cfg(test)]
mod cases;
pub mod doc;
pub mod engine;
