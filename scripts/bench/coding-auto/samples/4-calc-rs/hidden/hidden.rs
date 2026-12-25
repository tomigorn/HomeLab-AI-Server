use calc::{Kind, run};

fn one(s: &str) -> f64 {
    *run(s).unwrap_or_else(|e| panic!("{s}: {e:?}")).last().unwrap()
}
fn kind(s: &str) -> Kind {
    run(s).expect_err(s).kind
}
fn at(s: &str) -> (usize, usize, Kind) {
    let f = run(s).expect_err(s);
    (f.line, f.column, f.kind)
}

#[test]
fn arithmetic() {
    for (s, v) in [("2+3*4", 14.0), ("(2+3)*4", 20.0), ("-2^2", -4.0), ("2^-1", 0.5), ("2^3^2", 512.0), ("10-3-2", 5.0), ("7%4", 3.0), (".5+1e3", 1000.5), ("--3", 3.0), ("2*-3", -6.0), ("1.5e-1", 0.15), ("8/4/2", 1.0)] {
        assert!((one(s) - v).abs() < 1e-9, "{s} gave {}", one(s));
    }
}
#[test]
fn comparisons() {
    assert_eq!((one("1+1==2"), one("3<2"), one("2>=2"), one("1!=1")), (1.0, 0.0, 1.0, 0.0));
    assert_eq!(kind("1 < 2 < 3"), Kind::Syntax);
    assert_eq!(one("(1<2)<3"), 1.0);
}
#[test]
fn variables_and_lines() {
    assert_eq!(run("x = 3 # three\n\nx*2\n# only this\nx = x + 1\nx").unwrap(), [6.0, 4.0]);
}
#[test]
fn functions() {
    assert_eq!(one("def f(n) = if(n < 2, 1, n * f(n-1))\nf(5)"), 120.0);
    assert_eq!(one("def even(n) = if(n==0, 1, odd(n-1))\ndef odd(n) = if(n==0, 0, even(n-1))\neven(10)"), 1.0);
    assert_eq!(one("k = 1\ndef g(a) = a + k\nk = 10\ng(1)"), 11.0);
    assert_eq!(one("a = 5\ndef h(a) = a*2\nh(1) + a"), 7.0);
    assert_eq!(kind("def f(a) = g(a)\ndef g(b) = a\nf(1)"), Kind::UnknownName);
}
#[test]
fn built_in() {
    assert_eq!((one("sqrt(9)"), one("min(3,1,2)"), one("max(4)"), one("abs(-2)"), one("if(0, 1/0, 7)")), (3.0, 1.0, 4.0, 2.0, 7.0));
}
#[test]
fn kinds() {
    for (s, k) in [("y", Kind::UnknownName), ("f(1)", Kind::UnknownName), ("sqrt(1,2)", Kind::WrongArguments), ("min()", Kind::WrongArguments), ("def f(a) = a\nf()", Kind::WrongArguments), ("1/0", Kind::DivisionByZero), ("1%0", Kind::DivisionByZero), ("1 +", Kind::Syntax), ("(1", Kind::Syntax), ("1 2", Kind::Syntax), ("$", Kind::Syntax), ("1..2", Kind::Syntax), ("2x", Kind::Syntax)] {
        assert_eq!(kind(s), k, "{s}");
    }
}
#[test]
fn positions() {
    assert_eq!(at("1\n  2 + nope"), (2, 7, Kind::UnknownName));
    assert_eq!(at("1 + $"), (1, 5, Kind::Syntax));
    assert_eq!(at("x = 1\nx x"), (2, 3, Kind::Syntax));
}
#[test]
fn deep_never_crashes() {
    assert_eq!(kind("def f(n) = f(n+1)\nf(0)"), Kind::TooDeep);
    assert_eq!(one("def f(n) = if(n==0, 0, f(n-1))\nf(150)"), 0.0);
    let deep = format!("{}1{}", "(".repeat(100_000), ")".repeat(100_000));
    let _ = run(&deep);
    let _ = run(&"-".repeat(100_000));
    let _ = run(&vec!["2"; 50_000].join("^"));
}
