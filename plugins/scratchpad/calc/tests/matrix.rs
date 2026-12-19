use scratchpad_calc::{Calculation, evaluate, evaluate_sheet};

fn examples(cases: &[(&str, &str)]) {
    for &(formula, expected) in cases {
        assert_eq!(
            evaluate(formula),
            Some(Calculation::Value(expected.into())),
            "{formula}"
        );
    }
}

#[test]
fn row_column_and_block_concatenation() {
    examples(&[
        ("{1 2 3}", "{1,2,3}"),
        ("[1,2,3]", "[1,2,3]"),
        ("{1;2;3}", "[1,2,3]"),
        ("{1+2, max(2,3), 100}", "{3,3,100}"),
        ("[{1,2},{3,4}]", "{1,2;3,4}"),
        ("{[1,2],[3,4]}", "{1,3;2,4}"),
        ("{{1,2;3,4},[5,6];{7,8,9}}", "{1,2,5;3,4,6;7,8,9}"),
    ]);
    let rows = evaluate_sheet("a={1 2}\nb={3 4}\nA=[a b]\n{A,A;A,A}");
    assert_eq!(rows[2], Some(Calculation::Value("{1,2;3,4}".into())));
    assert_eq!(
        rows[3],
        Some(Calculation::Value(
            "{1,2,1,2;3,4,3,4;1,2,1,2;3,4,3,4}".into()
        ))
    );
    assert_eq!(evaluate("{1+2  max(2,3)  100}"), None);
}

#[test]
fn constructors_preserve_orientation_and_decimal_steps() {
    examples(&[
        ("eye(3)", "{1,0,0;0,1,0;0,0,1}"),
        ("zeros(2,3)", "{0,0,0;0,0,0}"),
        ("ones(2,1)", "[1,1]"),
        ("diag([1,2,3])", "{1,0,0;0,2,0;0,0,3}"),
        ("range(1,10,2)", "[1,3,5,7,9]"),
        ("range(2,4)", "[2,3,4]"),
        ("range(0.3,0,-0.1)", "[0.3,0.2,0.1,0]"),
        ("reshape({1,2,3,4,5,6},3,2)", "{1,2;3,4;5,6}"),
        ("repeat([1,2],3)", "[1,2,1,2,1,2]"),
        ("repeat({1,2},2)", "{1,2,1,2}"),
        ("floor(random(4))", "[0,0,0,0]"),
        ("floor(random(2,2))", "{0,0;0,0}"),
    ]);
}

#[test]
fn elementwise_and_matrix_operations_are_distinct() {
    examples(&[
        ("{1 2;3 4}+{5 6;7 8}", "{6,8;10,12}"),
        ("{1 2;3 4}-{5 6;7 8}", "{-4,-4;-4,-4}"),
        ("{1 2;3 4}*{5 6;7 8}", "{5,12;21,32}"),
        ("{1 2;3 4}@{5 6;7 8}", "{19,22;43,50}"),
        ("{1 2;3 4}/2", "{0.5,1;1.5,2}"),
        ("1/[1,2,4]", "[1,0.5,0.25]"),
        ("[2,3]**2", "[4,9]"),
        ("[2,3]**[3,2]", "[8,9]"),
        ("-[2,3]!", "[-2,-6]"),
        ("[1,2] @ {3,4,5}", "{3,4,5;6,8,10}"),
        ("transpose([2,3])", "{2,3}"),
        ("{1,2;3,4}.T", "{1,3;2,4}"),
        ("{1,2;3,4}.transpose", "{1,3;2,4}"),
    ]);
}

#[test]
fn reductions_and_scalar_functions() {
    examples(&[
        ("max({1,2;3,4})", "4"),
        ("min({1,2;3,4})", "1"),
        ("sum({1,2;3,4})", "10"),
        ("mean({1,2;3,4})", "2.5"),
        ("sort({3,1;4,2})", "{1,2;3,4}"),
        ("{-1,2;-3,4}.abs", "{1,2;3,4}"),
        ("sin([0,π/2,π])", "[0,1,0]"),
        ("ln([1,e])", "[0,1]"),
        ("clamp([1,5,9],2,8)", "[2,5,8]"),
    ]);
}

#[test]
fn sorting_close_rationals_uses_exact_comparison() {
    // Consecutive ratios have many common continued-fraction terms. Their
    // rounded displays coincide, so check the order with an exact dot product.
    let mut a = num_bigint::BigInt::from(0);
    let mut b = num_bigint::BigInt::from(1);
    for _ in 0..2400 {
        (a, b) = (b.clone(), a + b);
    }
    let c = &a + &b;
    let code = format!("{{{b},-{c}}}@sort([{b}/{c},{a}/{b}])");
    assert_eq!(
        evaluate(&code),
        Some(Calculation::Value(format!("{{{}}}", a - b)))
    );
}

#[test]
fn exact_linear_algebra_with_pivoting() {
    examples(&[
        ("{1 2;3 4}.det", "-2"),
        ("det({0 1;2 3})", "-2"),
        ("det({1 2;2 4})", "0"),
        ("det({10000000000000000001,1;10000000000000000000,1})", "1"),
        ("{1 2;3 4}.inv", "{-2,1;1.5,-0.5}"),
        ("inv({0,1;2,3})", "{-1.5,0.5;1,0}"),
        ("solve({1 2;3 4},[5,6])", "[-4,4.5]"),
        ("solve({0,1;2,3},eye(2))", "{-1.5,0.5;1,0}"),
        ("solve({3,0;0,3},[1,2])*3", "[1,2]"),
    ]);
}

#[test]
fn generalized_inverse_handles_zero_dependent_and_rectangular_cases() {
    examples(&[
        ("inv(zeros(2,3))", "{0,0;0,0;0,0}"),
        ("inv({1,2;2,4})", "{0.04,0.08;0.08,0.16}"),
        ("inv({1,2})", "[0.2,0.4]"),
        ("inv([1,2])", "{0.2,0.4}"),
    ]);
    for a in ["{0,2;0,4;0,1}", "{1,2,3;4,5,6}", "{1,2;3,4;5,6}"] {
        let rows = evaluate_sheet(&format!(
            "A={a}\nB=inv(A)\nA@B@A\nB@A@B\nA@B\n(A@B).T\nB@A\n(B@A).T"
        ));
        assert!(
            rows.iter()
                .all(|v| matches!(v, Some(Calculation::Value(_)))),
            "{rows:?}"
        );
        for (i, j) in [(0, 2), (1, 3), (4, 5), (6, 7)] {
            assert_eq!(rows[i], rows[j], "{a}");
        }
    }
}

#[test]
fn real_spectra_are_vectors_and_complex_spectra_retain_both_parts() {
    examples(&[
        ("eigenvalues(eye(3))", "[1,1,1]"),
        (
            "roundfix(sort(eigenvalues({1 2;3 4})),8)",
            "[-0.37228132,5.37228132]",
        ),
        (
            "roundfix(sort(eigenvalues({2,1,0;1,2,1;0,1,2})),6)",
            "[0.585786,2,3.414214]",
        ),
    ]);
    let Some(Calculation::Value(z)) = evaluate("eigenvalues({0,-1;1,0})") else {
        panic!("rotation must have a conjugate pair")
    };
    assert!(matches!(z.as_str(), "[0+1i,0-1i]" | "[0-1i,0+1i]"), "{z}");
}

#[test]
fn shape_and_resource_checks() {
    for expr in [
        "{1,2;3}",
        "[[1,2],[3,4]]",
        "[{1,2;3,4}]",
        "{[1,2],3}",
        "{1,2}+[1,2]",
        "[1,2]@[1,2]",
        "solve(eye(2),[1,2,3])",
        "solve({1,2;2,4},[1,2])",
        "det([1,2])",
        "eigenvalues([1,2])",
        "eye(0)",
        "ones(2.5,3)",
        "diag(eye(2))",
        "repeat([2,3],-1)",
        "reshape(eye(2),2,3)",
        "range(1,10,0)",
        "range(1,4,-1)",
    ] {
        assert_eq!(evaluate(expr), Some(Calculation::Domain), "{expr}");
    }
    for expr in [
        "eye(33)",
        "ones(2**80,3)",
        "diag(range(1,33))",
        "range(1,9999999999)",
        "repeat([1,2],1000000)",
        "ones(1024,1)@ones(1,1024)",
        "repeat([2**4095],100)",
    ] {
        assert_eq!(evaluate(expr), Some(Calculation::Overflow), "{expr}");
    }
    assert_eq!(evaluate("1/[1,0]"), Some(Calculation::DivisionByZero));
}
