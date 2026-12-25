use crate::{Cents, Entry, Error};

#[derive(Debug, Default)]
pub struct Ledger {}

impl Ledger {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn apply(&mut self, _entries: &[Entry]) -> Result<(), Error> {
        todo!()
    }

    pub fn balance(&self, _account: &str) -> Cents {
        todo!()
    }

    pub fn accounts(&self) -> Vec<String> {
        todo!()
    }
}
