use scratchpad_calc::{Calculation, evaluate, evaluate_sheet};

fn value(text: &str) -> Option<Calculation> {
    Some(Calculation::Value(text.to_owned()))
}

fn examples(cases: &[(&str, &str)]) {
    for &(code, expected) in cases {
        assert_eq!(evaluate(code), value(expected), "{code}");
    }
}

#[test]
fn radix_literals_are_numbers_and_conversions_are_strings() {
    examples(&[
        ("0b11", "3"),
        ("0o222", "146"),
        ("0x2E0", "736"),
        ("0b11 + 0o222", "149"),
        ("0b11 + 0x2E0", "739"),
        ("0B11 + 0O12 + 0Xa", "23"),
        ("bin(3)", "0b11"),
        ("oct(146)", "0o222"),
        ("hex(736)", "0x2E0"),
        ("bin(3)+oct(146)", "0b110o222"),
        ("num(bin(3))+num(oct(146))", "149"),
        ("3.bin + 146.oct()", "0b110o222"),
        ("736.hex.lower", "0x2e0"),
        ("(-15).hex", "-0xF"),
        ("num('-0xF')+num('+0b101')", "-10"),
        ("num(hex(2**100))+1", "1267650600228229401496703205377"),
        ("0xffffffffffffffff + 1", "18446744073709551616"),
    ]);
}

#[test]
fn strings_functions_and_properties_share_a_value() {
    examples(&[
        (r#""hello""#, "hello"),
        ("'hello'", "hello"),
        ("`hello`", "hello"),
        ("str('world')", "world"),
        ("str(3.75) + 2", "3.752"),
        ("num(' 1.25e2 ') + 1", "126"),
        ("upper('hello')", "HELLO"),
        ("lower('HELLO')", "hello"),
        ("length('hello')", "5"),
        ("base64('hello')", "aGVsbG8="),
        ("unbase64('aGVsbG8=')", "hello"),
        ("'hello'.upper", "HELLO"),
        ("'HELLO'.lower()", "hello"),
        ("'hello'.length", "5"),
        ("'hello'.base64", "aGVsbG8="),
        ("'aGVsbG8='.unbase64().upper.lower()", "hello"),
        ("''.length", "0"),
        ("'A'.lower().upper().base64.unbase64.length", "1"),
    ]);
    assert_eq!(
        evaluate_sheet("a='hello'\na.upper()\nb=str(\"world\")\nb.upper()\na+b"),
        ["hello", "HELLO", "world", "WORLD", "helloworld"].map(value),
    );
}

#[test]
fn utf8_and_full_width_syntax_preserve_quoted_text() {
    examples(&[
        ("'你好'.base64", "5L2g5aW9"),
        ("'5L2g5aW9'.unbase64", "你好"),
        ("'轻唤🙂'.length", "3"),
        ("'中文aß'.upper", "中文ASS"),
        ("'Ａ＋２×３÷４＃５' ＋ '！'", "Ａ＋２×３÷４＃５！"),
        ("ｈｅｘ（０ｂ１０１０＋５）", "0xF"),
        (
            "'https://example.invalid?a=1#b' // 网址",
            "https://example.invalid?a=1#b",
        ),
        (r#""a\"b\\c#//" # 备注"#, r#"a"b\c#//"#),
    ]);
    assert_eq!(
        evaluate_sheet("姓名＝'轻唤'\n姓名 ＋＝ '测试'\n姓名.length\n姓名.base64.unbase64"),
        ["轻唤", "轻唤测试", "4", "轻唤测试"].map(value),
    );
}

#[test]
fn malformed_input_is_not_executed_or_partially_converted() {
    for code in [
        "0b",
        "0o8",
        "0xZ",
        "0b102",
        "0xFZ",
        "'unfinished",
        "1; command()",
        "unknown(1)",
        "1+💡",
    ] {
        assert_eq!(evaluate(code), None, "{code}");
    }
    // Unknown calls must never yield a value, including via property syntax.
    for code in ["'text'.unknown()", "eval('1+2')", "import('file')"] {
        assert!(
            matches!(evaluate(code), None | Some(Calculation::Domain)),
            "{code}"
        );
    }
    for code in [
        "num('1+2')",
        "num('0b12')",
        "num('0x')",
        "num('42 # note')",
        "num('')",
        "num('1e')",
        "num('NaN')",
        "num('Infinity')",
        "num('1; command()')",
        "base64(5)",
        "unbase64(0)",
        "unbase64('invalid!?')",
        "unbase64('/w==')",
        "bin(0.5)",
        "upper(1)",
    ] {
        assert_eq!(evaluate(code), Some(Calculation::Domain), "{code}");
    }
    assert_eq!(evaluate("`1+2`"), value("1+2"));
    assert_eq!(evaluate("num('1e1234')"), Some(Calculation::Overflow));
    assert_eq!(
        evaluate_sheet("a=1\na=num('oops')\na+1\n2+3"),
        [value("1"), Some(Calculation::Domain), None, value("5")],
    );
}

#[test]
fn text_expansion_is_bounded_and_invalidates_an_oversized_assignment() {
    let code = format!("a='x'\n{}a\n1+1", "a+=a\n".repeat(15));
    let rows = evaluate_sheet(&code);
    assert_eq!(rows[14], value(&"x".repeat(16 * 1024)));
    assert_eq!(rows[15], Some(Calculation::Overflow));
    assert_eq!(rows[16], None);
    assert_eq!(rows[17], value("2"));
}

#[test]
fn length_counts_unicode_and_formatted_numbers() {
    examples(&[
        ("LEN(12345)", "5"),
        (r#"LEN("0012")"#, "4"),
        (r#"LEN("轻唤🙂")"#, "3"),
        ("LEN(12+3)", "2"),
        (r#"LEN("")"#, "0"),
        ("len(-12.30)", "5"),
        ("length('abc')", "3"),
        ("length(0012)", "2"),
        ("2**3", "8"),
        ("2^3", "1"),
    ]);
}
