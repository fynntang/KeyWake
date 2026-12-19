use super::{Calculation, evaluate, evaluate_sheet};

fn value(text: &str) -> Option<Calculation> {
    Some(Calculation::Value(text.into()))
}

#[test]
fn precedence_and_signs() {
    for (expr, expected) in [
        ("2+3*4", "14"),
        ("20/5/2-1-2", "-1"),
        ("-(-2 + 3)*4", "-4"),
        (" １．５ × （２＋４）÷ −３ ＝", "-3"),
        ("3--2", "5"),
        ("-.5 * 4", "-2"),
    ] {
        assert_eq!(
            evaluate(expr),
            Some(Calculation::Value(expected.into())),
            "{expr}"
        );
    }
}

#[test]
fn decimals() {
    for (expr, expected) in [
        ("0.1+0.2", "0.3"),
        ("0.1+0.2-0.3", "0"),
        ("2/3", "0.666666666667"),
        ("1/3*3", "1"),
        ("-1/4", "-0.25"),
        ("1234567890123456.1 + 10", "1234567890123466.1"),
        ("1/10000000000000", "0.0000000000001"),
        ("1/30000000000000", "0.0000000000000333333333333"),
        (
            "0.12345678901234567890123456789 * 10",
            "1.2345678901234567890123456789",
        ),
        (
            "99999999999999999999999999.9999+0.0001",
            "100000000000000000000000000",
        ),
    ] {
        assert_eq!(
            evaluate(expr),
            Some(Calculation::Value(expected.into())),
            "{expr}"
        );
    }
}

#[test]
fn addition_and_multiplication_beyond_native_integer_range() {
    let nines = "9".repeat(100);
    assert_eq!(
        evaluate(&format!("{nines}+1")),
        value(&format!("1{}", "0".repeat(100)))
    );
    assert_eq!(
        evaluate(&format!("{nines}*{nines}")),
        value(&format!("{}8{}1", "9".repeat(99), "0".repeat(99)))
    );
}

#[test]
fn variables_recompute_in_order_without_reusing_displayed_rounding() {
    let sheet = "报价\r\n单价 ＝ １２８ # 元\r\n数量 = 3 // 件\n\n单价 * 数量\n";
    assert_eq!(
        evaluate_sheet(sheet),
        [None, value("128"), value("3"), None, value("384"), None]
    );
    assert_eq!(
        evaluate_sheet(&sheet.replace("１２８", "100"))[4],
        value("300")
    );
    assert_eq!(
        evaluate_sheet("x_1 = 1/3\n× 3\nx_1 = x_1*3\nx_1 + 1"),
        [value("0.333333333333"), value("1"), value("1"), value("2")]
    );
}

#[test]
fn broken_updates_invalidate_variables_and_chains() {
    for bad in [
        "",
        "1+",
        "unknown",
        "missing(4)",
        "2.3.4",
        "1/0",
        "1; command()",
    ] {
        let sheet = format!("x=5\nx={bad}\n+ 1\nx * 10\ny=x\ny\n5");
        let rows = evaluate_sheet(&sheet);
        assert_eq!(rows[0], value("5"));
        assert_eq!(
            rows[1],
            (bad == "1/0").then_some(Calculation::DivisionByZero)
        );
        assert!(rows[2..6].iter().all(Option::is_none));
        assert_eq!(rows[6], value("5"));
    }
    assert_eq!(
        evaluate_sheet("x+1\nx=10\nx+1"),
        [None, value("10"), value("11")]
    );
}

#[test]
fn vertical_operations_preserve_line_order_and_allow_negative_literals() {
    assert_eq!(
        evaluate_sheet("1250\n+ 38\n- 8\n× 2\n÷4\n-38\n100"),
        [
            value("1250"),
            value("1288"),
            value("1280"),
            value("2560"),
            value("640"),
            value("-38"),
            value("100")
        ]
    );
    assert_eq!(
        evaluate_sheet("1250\n＋\n38\n-\n8\n×\n2\n/\n0\n+ 1"),
        [
            value("1250"),
            None,
            value("1288"),
            None,
            value("1280"),
            None,
            value("2560"),
            None,
            Some(Calculation::DivisionByZero),
            None
        ]
    );
    for gap in ["", "备注", "// comment", "# note", "1+"] {
        assert_eq!(
            evaluate_sheet(&format!("10\n{gap}\n+ 2\n3")),
            [value("10"), None, None, value("3")]
        );
    }
}

#[test]
fn drafts_and_notes_are_ignored() {
    for expr in [
        "",
        " ",
        "1+",
        "2.",
        "1.2.3",
        "1 2",
        "1/0+",
        "(1/0",
        "2(3)",
        "1=2",
        "1 + 2 备注",
        "午餐 36 元",
        "missing(4)",
        "1;echo 2",
        "1+💡",
        "2^^3",
    ] {
        assert_eq!(evaluate(expr), None, "{expr}");
    }
}

#[test]
fn limits_and_errors() {
    assert_eq!(evaluate("2/(1-1)"), Some(Calculation::DivisionByZero));
    assert_eq!(
        evaluate(&format!("{}*{}", "9".repeat(800), "9".repeat(800))),
        Some(Calculation::Overflow)
    );
    assert_eq!(evaluate(&"1".repeat(4097)), None);
    assert_eq!(
        evaluate(&format!("{}1{}", "(".repeat(80), ")".repeat(80))),
        None
    );
    let sheet = format!("x=2\n{}x", "x=x*x\n".repeat(12));
    let values = evaluate_sheet(&sheet);
    assert_eq!(values[12], Some(Calculation::Overflow));
    assert_eq!(values[13], None);
    assert_eq!(
        evaluate_sheet(&format!("单价=42\n单价＝{}\n单价*2", "1".repeat(4097))),
        [value("42"), None, None]
    );
    let mut sheet = super::Sheet::new();
    sheet.budget = 2;
    assert_eq!(sheet.line("1"), value("1"));
    assert_eq!(sheet.line("2"), Some(Calculation::Overflow));
    assert_eq!(sheet.line("3"), None);
}
