//! Single relationship per store. Synthetic data only.
#[cfg(feature = "headless")]
mod conversation;
#[cfg(feature = "headless")]
mod pairing;
#[cfg(feature = "headless")]
mod storage;
#[cfg(feature = "headless")]
pub use conversation::{Conversation, Status};
#[cfg(feature = "headless")]
pub use pairing::Progress;
pub mod mobile;
pub use phemeral_protocol::Id;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Storage,
    Invalid,
    NotPaired,
    Exhausted,
    Rejected,
    UnsupportedOpticalVersion,
    Random,
    Pending,
    Limit,
}
pub type Result<T> = std::result::Result<T, Error>;
