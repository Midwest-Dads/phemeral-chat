//! Single relationship per store. Synthetic data only.
mod conversation;
mod pairing;
mod storage;
pub use conversation::{Conversation, Status};
pub use pairing::Progress;
pub use phemeral_protocol::Id;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Storage,
    Invalid,
    NotPaired,
    Exhausted,
    Rejected,
    Random,
    Pending,
    Limit,
}
type Result<T> = std::result::Result<T, Error>;
