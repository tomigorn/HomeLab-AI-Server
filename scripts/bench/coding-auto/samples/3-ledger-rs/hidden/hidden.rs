use ledger::{Error, Ledger, parse};

#[test]
fn reads_entries() {
    let e = parse("# start\n\n2026-01-02 bank -> me 12.5 # pay\n2026-01-03 me -> shop_1 12\n").unwrap();
    assert_eq!((e.len(), e[0].date, e[0].amount, e[0].line, e[1].to.as_str(), e[1].amount), (2, (2026, 1, 2), 1250, 3, "shop_1", 1200));
}

#[test]
fn amounts() {
    for (t, want) in [("0.01", Some(1)), ("12.50", Some(1250)), ("7", Some(700)), ("0", None), ("0.00", None), ("-1", None), ("1.234", None), ("1.", None), (".5", None), ("1,5", None), ("+3", None), ("99999999999999999999", None), ("92233720368547758.08", None)] {
        let r = parse(&format!("2026-01-01 a -> b {t}"));
        match want {
            Some(c) => assert_eq!(r.unwrap()[0].amount, c, "{t}"),
            None => assert_eq!(r, Err(Error::Amount { line: 1 }), "{t}"),
        }
    }
}

#[test]
fn dates() {
    for (d, ok) in [("2024-02-29", true), ("2026-02-29", false), ("2000-02-29", true), ("1900-02-29", false), ("2026-04-31", false), ("2026-13-01", false), ("2026-00-10", false), ("2026-01-00", false)] {
        assert_eq!(parse(&format!("\n{d} a -> b 1")).map(|_| ()), if ok { Ok(()) } else { Err(Error::Date { line: 2 }) }, "{d}");
    }
}

#[test]
fn syntax() {
    for t in ["2026-01-01 a b 1", "2026-01-01 a -> 1", "2026-01-01 a! -> b 1", "2026-01-01 a -> b 1 extra", "hello"] {
        assert_eq!(parse(&format!("2026-01-01 bank -> b 1\n{t}\n")), Err(Error::Syntax { line: 2 }), "{t}");
    }
}

#[test]
fn applies_in_order_of_date_then_file() {
    let mut l = Ledger::new();
    l.apply(&parse("2026-01-05 me -> shop 10\n2026-01-01 bank -> me 10\n").unwrap()).unwrap();
    assert_eq!((l.balance("bank"), l.balance("me"), l.balance("shop"), l.balance("nobody")), (-1000, 0, 1000, 0));
    assert_eq!(l.accounts(), ["bank", "me", "shop"]);
    let mut l = Ledger::new();
    assert_eq!(l.apply(&parse("2026-01-01 me -> shop 10\n2026-01-01 bank -> me 10\n").unwrap()), Err(Error::Overdrawn { account: "me".into(), line: 1 }));
}

#[test]
fn all_or_nothing() {
    let mut l = Ledger::new();
    l.apply(&parse("2026-01-01 bank-1 -> me 5\n").unwrap()).unwrap();
    assert_eq!(l.apply(&parse("2026-02-01 me -> x 3\n2026-02-02 me -> y 3\n").unwrap()), Err(Error::Overdrawn { account: "me".into(), line: 2 }));
    assert_eq!((l.balance("me"), l.balance("x"), l.accounts()), (500, 0, vec!["bank-1".to_string(), "me".to_string()]));
}

#[test]
fn to_oneself() {
    let mut l = Ledger::new();
    l.apply(&parse("2026-01-01 bank -> me 5\n2026-01-02 me -> me 5\n").unwrap()).unwrap();
    assert_eq!(l.balance("me"), 500);
}
