//! Mobile integration candidate. Qualification gates remain in docs/production-protocol.md.
mod mobile;
pub use mobile::*;
use phemeral_crypto::ledger::{Direction, Ledger};
uniffi::setup_scaffolding!();

#[derive(Debug, PartialEq, Eq, uniffi::Record)]
pub struct DemoCapacity {
    pub alice: u16,
    pub bob: u16,
}

#[uniffi::export]
pub fn fixture_capacity() -> DemoCapacity {
    DemoCapacity {
        alice: Ledger::new(1, Direction::ToBob, 2).remaining(),
        bob: Ledger::new(1, Direction::ToAlice, 1).remaining(),
    }
}

#[uniffi::export]
pub fn core_version() -> String {
    env!("CARGO_PKG_VERSION").into()
}

#[test]
fn fixture_uses_shared_directional_ledger() {
    assert_eq!(fixture_capacity(), DemoCapacity { alice: 2, bob: 1 });
}
