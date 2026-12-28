//! Our own clipboard history (Win+V), the pure part: what is kept and what is dropped.
//! The Windows side (listening, reading, pasting) lives in `rf-win::cliphist`. The history is
//! memory only, but for the pinned entries when the user wants them kept (`pins`, Settings → `clip_keep_pins`), and no function here logs an entry's content.

pub mod pins;
pub mod privacy;
pub mod store;

pub use privacy::{decide, Present, SkipReason, Verdict};
pub use store::{Entry, Kept, Limits, Store};
