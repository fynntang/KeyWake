use scratchpad_calc::{Calculation, evaluate, evaluate_sheet};

fn value(text: &str) -> Option<Calculation> {
    Some(Calculation::Value(text.into()))
}

#[test]
fn annotations_do_not_break_vertical_operators_or_assignments() {
    for note in [
        "# 元",
        "// 件",
        "// 20 件起运",
        "// 1个",
        "// 20% 折扣",
        "// (预估)",
        "// 预估(未税)",
        "// shipping",
        "// (rough estimate)",
    ] {
        let sheet = format!("单价 = 6 {note}\n单价 * 3\n＋ {note}\n2\n× {note}\n4");
        assert_eq!(
            evaluate_sheet(&sheet),
            [
                value("6"),
                value("18"),
                None,
                value("20"),
                None,
                value("80")
            ],
            "{note}"
        );
    }
    assert_eq!(
        evaluate_sheet("@2019-01-10\n+ #5m")[1],
        value("1560096000000")
    );
    assert_eq!(evaluate_sheet("8\n// 2\n+ 2"), [value("8"), None, None]);
    assert_eq!(evaluate_sheet("8\n# 20 件\n+ 2"), [value("8"), None, None]);
}

#[test]
fn division_does_not_fall_back_to_the_numerator_when_the_divisor_is_edited() {
    for op in ["//", " // ", "／／"] {
        let sheet = format!(
            "数量=4\n金额=100{op}数量\n数量=\n金额=100{op}数量\n金额*2\n数量=2\n100{op}数量"
        );
        assert_eq!(
            evaluate_sheet(&sheet),
            [
                value("4"),
                value("25"),
                None,
                None,
                None,
                value("2"),
                value("50")
            ],
            "{op}"
        );
    }
    for expr in [
        "100//",
        "100//未知",
        "100//-未知",
        "100//(2+",
        "100 // missing(2)",
        "100 // 2+",
    ] {
        assert_eq!(evaluate(expr), None, "{expr}");
    }
    for (expr, expected) in [
        ("10 // 2", "5"),
        ("10 // 0b10", "5"),
        ("10 // 0x02", "5"),
        ("10 // 2e0", "5"),
        ("10 // 0.5", "20"),
        ("10 // (2+1)", "3"),
        ("10 // sqrt(4)", "5"),
        ("10 // not 2", "-3"),
        ("10//-2", "-5"),
        ("10 // 2 x 3", "15"),
        ("10 // 2 // 备注", "5"),
        ("10 // 2 // 2", "2"),
        ("10 // 2%3", "2"),
        ("'https://local/#1h'", "https://local/#1h"),
    ] {
        assert_eq!(evaluate(expr), value(expected), "{expr}");
    }
    assert_eq!(evaluate("10 // 0"), Some(Calculation::DivisionByZero));
}

#[test]
fn invalid_assignments_shadow_builtins_until_the_variable_is_repaired() {
    for name in ["e", "E", "π", "pi", "PI", "not"] {
        let sheet = format!("{name}=5\n{name}*3\n{name}=\n{name}*3\n{name}=2\n{name}*3");
        assert_eq!(
            evaluate_sheet(&sheet),
            [value("5"), value("15"), None, None, value("2"), value("6")],
            "{name}"
        );
    }
    let sheet = format!("e=5\ne={}\ne*3", "1".repeat(4097));
    assert_eq!(evaluate_sheet(&sheet), [value("5"), None, None]);
    assert_eq!(evaluate("not 3"), value("-4"));
}

#[test]
fn signed_cells_and_suffixes_stay_unambiguous() {
    for (expr, result) in [
        ("[1 -2 -3]", "[1,-2,-3]"),
        ("{-1 +2; -3 -4}", "{-1,2;-3,-4}"),
        ("[1 - 2,3+4]", "[-1,7]"),
        ("100%.hex", "0x1"),
        ("100%.hex.num", "1"),
        ("1%.5", "0"),
    ] {
        assert_eq!(evaluate(expr), value(result), "{expr}");
    }
    assert_eq!(evaluate_sheet("x1=4\n[1 x1 -3]")[1], value("[1,4,-3]"));
}

#[test]
fn completed_exponents_and_nul_characters_fail_explicitly() {
    for expr in [
        "1e1234",
        "1e-1234",
        "1e9999999999999999999999",
        "num('1e1234')",
    ] {
        assert_eq!(evaluate(expr), Some(Calculation::Overflow), "{expr}");
    }
    for expr in ["1e", "1e+", "1e-", "1e1234+"] {
        assert_eq!(evaluate(expr), None, "{expr}");
    }
    for expr in ["'a\0b'", "unbase64('YQBi')"] {
        assert_eq!(evaluate(expr), Some(Calculation::Domain), "{expr}");
    }
    assert_eq!(evaluate("unbase64('YQpi')"), value("a\nb"));
}

#[test]
fn nesting_limits_apply_to_all_recursive_syntax_including_unfinished_input() {
    for (left, right) in [
        ("(", ")"),
        ("[", "]"),
        ("{1,", "}"),
        ("-", ""),
        ("~", ""),
        ("2**", ""),
        ("sqrt(", ")"),
        ("max(1,", ")"),
        ("#(", ")d"),
    ] {
        let expression = format!("{}1{}", left.repeat(256), right.repeat(256));
        let draft = left.repeat(256);
        assert_eq!(evaluate(&expression), None, "{left} ... {right}");
        assert_eq!(evaluate(&draft), None, "{left} ...");
    }
}
