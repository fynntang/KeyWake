use scratchpad_calc::{Calculation, evaluate, evaluate_sheet};

fn examples(cases: &[(&str, &str)]) {
    for &(code, expected) in cases {
        assert_eq!(
            evaluate(code),
            Some(Calculation::Value(expected.into())),
            "{code}"
        );
    }
}

#[test]
fn arithmetic_and_percentages() {
    examples(&[
        ("9 x 7", "63"),
        ("-7 // 2", "-3"),
        ("-7 % 2", "-1"),
        ("7 % 2.5", "2"),
        ("5! + 0!", "121"),
        ("200 * 15%", "30"),
        ("80 * 15‰", "1.2"),
        ("(-2)**3", "-8"),
        ("-2**2", "-4"),
        ("(2/3)**-3", "3.375"),
        ("pow(2,100)", "1267650600228229401496703205376"),
        ("pow(81,0.5)", "9"),
        ("pow(32,0.2)", "2"),
        ("sqrt(1/9) * 3", "1"),
        ("sqrt(10**1000) / 10**500", "1"),
    ]);
}

#[test]
fn integer_operations_and_assignment() {
    examples(&[
        ("6 & 3", "2"),
        ("6 and 3", "2"),
        ("6 | 3", "7"),
        ("6 or 3", "7"),
        ("6 ^ 3", "5"),
        ("~1", "-2"),
        ("not 1", "-2"),
        ("(1<<100)>>99", "2"),
        ("-5 >> 1", "-3"),
        ("-1 >>> 1", "2147483647"),
        ("1+3<<1", "7"),
        ("1<<2*3", "64"),
    ]);
    let rows =
        evaluate_sheet("n=4\nn+=3\nn-=2\nn*=8\nn/=2\nn&=15\nn|=3\nn^=5\nn<<=2\nn>>=1\nn>>>=2");
    let expected = [4, 7, 5, 40, 20, 4, 7, 2, 8, 4, 1];
    assert_eq!(
        rows,
        expected.map(|v| Some(Calculation::Value(v.to_string())))
    );
}

#[test]
fn precision_and_decimal_rounding() {
    examples(&[
        ("abs(-4.5)", "4.5"),
        ("min(50,1/3,0.334)*3", "1"),
        ("max(-3,0,1,1000000000000000001)", "1000000000000000001"),
        ("round(-1.5)", "-2"),
        ("roundfix(1.005,2)", "1.01"),
        ("roundfix(12345,-1)", "12350"),
        ("roundfix(-1.234567890123456789,16)", "-1.2345678901234568"),
        (
            "roundfix(99999999999999999999.95,1)",
            "100000000000000000000",
        ),
        ("ceil(-1.1)", "-1"),
        ("floor(-1.1)", "-2"),
        ("clamp(10, 2, 5)", "5"),
        ("clamp(1/3,0,1)*3", "1"),
    ]);
}

#[test]
fn comparing_nearby_ratios_does_not_recurse_on_each_continued_fraction_term() {
    use num_bigint::BigInt;

    let (mut a, mut b) = (BigInt::from(0), BigInt::from(1));
    for _ in 1..5500 {
        let next = &a + &b;
        (a, b) = (b, next);
    }
    // F(5499)*F(5501) - F(5500)² = 1, so a/b is just above b/(a+b).
    let rows = evaluate_sheet(&format!(
        "a={a}\nb={b}\nu=a/b\nv=b/(a+b)\nmax(u,v)-u\nmin(u,v)-v\nclamp(0,v,u)-v"
    ));
    assert!(
        rows[4..]
            .iter()
            .all(|r| r == &Some(Calculation::Value("0".into())))
    );
}

#[test]
fn constants_angles_and_scientific_functions() {
    examples(&[
        ("pi-π+PI-pi", "0"),
        ("e-E", "0"),
        ("ln(e)", "1"),
        ("lg(1000)", "3"),
        ("lb(256)", "8"),
        ("log(3,81)", "4"),
        ("log(10,1000)", "3"),
        ("log(5,0.008)", "-3"),
        ("deg(π)", "180"),
        ("deg(rad(90))", "90"),
        ("deg(asin(0.5))", "30"),
        ("deg(acos(-0.5))", "120"),
        ("deg(atan(-1))", "-45"),
        ("sin(30°)", "0.5"),
        ("sin(π)", "0"),
        ("cos(π/2)", "0"),
        ("tan(rad(-45))", "-1"),
        ("roundfix(sqrt(2),9)", "1.414213562"),
        ("roundfix(exp(1),9)", "2.718281828"),
        ("roundfix(asin(1),9)", "1.570796327"),
        ("roundfix(acos(0),9)", "1.570796327"),
        ("roundfix(atan(1),9)", "0.785398163"),
        ("roundfix(sinh(1),9)", "1.175201194"),
        ("roundfix(cosh(1),9)", "1.543080635"),
        ("roundfix(tanh(1),9)", "0.761594156"),
    ]);
    let Some(Calculation::Value(value)) = evaluate("random()") else {
        panic!("expected a number");
    };
    assert!((0.0..1.0).contains(&value.parse::<f64>().unwrap()));
}

#[test]
fn domain_and_resource_limits() {
    for code in [
        "log(1,4)",
        "ln(0)",
        "lg(-1)",
        "sqrt(-1)",
        "asin(2)",
        "acos(-2)",
        "tan(90°)",
        "(-1)!",
        "3.5!",
        "clamp(0,2,1)",
        "roundfix(1,1.1)",
        "0.5 & 1",
        "1<<-1",
    ] {
        assert_eq!(evaluate(code), Some(Calculation::Domain), "{code}");
    }
    for code in [
        "2**4096",
        "2**-4096",
        "2**(2**100)",
        "537!",
        "1<<999999999",
        "roundfix(1,999999999)",
        "exp(5000)",
    ] {
        assert_eq!(evaluate(code), Some(Calculation::Overflow), "{code}");
    }
    for code in ["1//0", "10%0", "0**-1"] {
        assert_eq!(evaluate(code), Some(Calculation::DivisionByZero), "{code}");
    }
}
