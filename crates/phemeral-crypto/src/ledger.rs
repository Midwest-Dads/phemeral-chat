use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Direction {
    ToBob,
    ToAlice,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub generation: u64,
    pub direction: Direction,
    pub index: u16,
}
#[derive(Serialize, Deserialize)]
pub struct Ledger {
    generation: u64,
    direction: Direction,
    limit: u16,
    next: u16,
}
impl Ledger {
    pub fn new(generation: u64, direction: Direction, limit: u16) -> Self {
        Self {
            generation,
            direction,
            limit,
            next: 0,
        }
    }
    pub fn valid(&self, g: u64, d: Direction, n: u16) -> bool {
        self.generation == g && self.direction == d && self.limit == n && self.next <= n
    }
    pub fn remaining(&self) -> u16 {
        self.limit - self.next
    }
    pub fn reserve(&mut self) -> Option<Slot> {
        if self.remaining() == 0 {
            return None;
        }
        let index = self.next;
        self.next += 1;
        Some(Slot {
            generation: self.generation,
            direction: self.direction,
            index,
        })
    }
}
#[test]
fn cancellation_cannot_refund_a_slot() {
    let mut alice = Ledger::new(1, Direction::ToBob, 2);
    let mut bob = Ledger::new(1, Direction::ToAlice, 1);
    let canceled = alice.reserve().unwrap();
    assert_eq!(canceled.index, 0);
    assert_eq!(alice.reserve().unwrap().index, 1);
    assert_eq!(alice.reserve(), None);
    assert_eq!(bob.remaining(), 1);
    assert_ne!(bob.reserve().unwrap(), canceled);
}
