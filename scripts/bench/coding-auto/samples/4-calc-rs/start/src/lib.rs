#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Syntax,
    UnknownName,
    WrongArguments,
    DivisionByZero,
    TooDeep,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub line: usize,
    pub column: usize,
    pub kind: Kind,
}

pub fn run(_source: &str) -> Result<Vec<f64>, Failure> {
    todo!()
}
