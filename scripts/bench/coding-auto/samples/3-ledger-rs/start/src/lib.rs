mod ledger;
mod parse;

pub use ledger::Ledger;
pub use parse::parse;

/// Money in hundredths.
pub type Cents = i64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// year, month, day
    pub date: (u16, u8, u8),
    pub from: String,
    pub to: String,
    pub amount: Cents,
    /// Line in the file, from 1.
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Syntax { line: usize },
    Date { line: usize },
    Amount { line: usize },
    Overdrawn { account: String, line: usize },
}
