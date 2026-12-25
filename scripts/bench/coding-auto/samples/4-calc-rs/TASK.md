Write the calculator behind `pub fn run(source: &str) -> Result<Vec<f64>, Failure>` in src/lib.rs. It runs a small language and returns the value of every line that is an expression, in order.

- Numbers (`2`, `3.5`, `.5`, `1e3`), `+ - * / % ^`, parentheses, unary minus. `^` binds tightest and to the right, `-2^2` is -4, `2^-1` is 0.5.
- Comparison `< <= > >= == !=` gives 1 or 0 and binds weakest; it cannot be chained (`1 < 2 < 3` is a syntax error).
- `name = expression` sets a variable and returns nothing. Names are letters, digits, `_`, not starting with a digit.
- `def name(a, b) = expression` defines a function and returns nothing. Functions can call others and themselves; arguments hide variables of the same name; other variables are looked up when the function is called.
- `if(c, a, b)` works out only the chosen branch. Built in: `sqrt min max abs`, `min` and `max` take one or more arguments.
- `#` starts a comment, blank lines are ignored.
- The first problem ends the run: `Failure { line, column, kind }`, line and column from 1, column in characters where the problem starts. Kinds: `Syntax`, `UnknownName` (variable or function), `WrongArguments` (count), `DivisionByZero` (also `%`), `TooDeep` (more than 200 nested calls; must never crash, neither may deeply nested parentheses).

No crates, no unsafe. Add tests. `cargo test` must pass and `cargo clippy` must be clean.
