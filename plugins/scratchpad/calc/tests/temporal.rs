use scratchpad_calc::{Calculation, Units, evaluate, evaluate_sheet, evaluate_with_units};

fn value(text: &str) -> Option<Calculation> {
    Some(Calculation::Value(text.into()))
}

fn check(cases: &[(&str, &str)]) {
    for &(code, expected) in cases {
        assert_eq!(evaluate(code), value(expected), "{code}");
    }
}

#[test]
fn elapsed_and_calendar_units() {
    check(&[
        // 1,562 minutes is 93,720 seconds, as in the unit conversions below.
        ("#1d2h2mm", "93720000ms"),
        ("#1d2h2mm > #", "1天 2小时 2分钟 0秒"),
        ("#1d2h2mm > #w", "0.15周"),
        ("#1d2h2mm > #d", "1.08天"),
        ("#1d2h2mm > #h", "26.03小时"),
        ("#1d2h2mm > #m", "1562.00分钟"),
        ("#1d2h2mm > #s", "93720.00秒"),
        ("#1y2m1d2h2mm > #d", "1年2月+1.08天"),
        ("#1y2m1d2h2mm", "1年2月+93720000ms"),
        ("#1d2h3s - #6mm > #m", "1554.05分钟"),
        ("#1y2m3d - #3w5h", "1年2月-1573200000ms"),
        ("#1.5mm + #0.25s", "90250ms"),
        ("#-1h + #30mm > #m", "-30.00分钟"),
        (
            "#1day2hours3minutes4seconds5milliseconds > #",
            "1天 2小时 3分钟 4秒 5毫秒",
        ),
        ("#2years1month3weeks + #2months > #w", "2年3月+3.00周"),
        (
            "#1year1week1hour1minute1second1millisecond",
            "1年+608461001ms",
        ),
        ("#2days + #1w > #d", "9.00天"),
        ("#(2-1)y(max(1,2)+1)m(1-6)s", "1年3月-5000ms"),
        ("#(min(10,9+1.5)-1)days3ms", "777600003ms"),
        ("#(length(')'))s", "1000ms"),
        ("#2:10:10 + #1:20:20 > #", "3小时 30分钟 30秒"),
        ("#10:10:10 - #10:10", "10000ms"),
        ("#-0:01:00.004", "-60004ms"),
        ("93780000 > #m", "1563.00分钟"),
    ]);
}

#[test]
fn beijing_timestamps_and_calendar_shifts() {
    check(&[
        ("@1970-01-01 08:00:00", "0"),
        ("@1970", "-28800000"),
        ("0 > @", "1970-01-01 08:00:00"),
        ("-1 > @", "1970-01-01 07:59:59.999"),
        ("@1999-1-11 10:11 > @", "1999-01-11 10:11:00"),
        ("@2019-01-10 + #5m", "1560096000000"),
        ("1560096000000 > @", "2019-06-10"),
        ("@2077 - @1990-3-16", "2739139200000ms"),
        ("@2077 - @1990-3-16 > #d", "31703.00天"),
        ("@2024-03 - #1d > @", "2024-02-29"),
        ("@2024-02-29 + #1y > @", "2025-02-28"),
        ("@2024-1-31 + #1m1d > @", "2024-03-01"),
        ("@2025-03-31 01:02:03.09-#1m > @", "2025-02-28 01:02:03.090"),
        ("@2025-@2024 > #d", "366.00天"),
        ("@2024-03-01 - #1ms > @", "2024-02-29 23:59:59.999"),
        ("@now - @now", "0ms"),
        ("@today - @today", "0ms"),
        ("@2-1 01:10:11 - @2-1 01:10", "11000ms"),
        ("@2-1 - @1-1 > #d", "31.00天"),
    ]);
}

#[test]
fn date_variables_and_temporal_notes() {
    let rows = evaluate_sheet(
        "起点=@2019-1-10 # 起始日\n期限=#5m // 月份\n终点=起点+期限\n终点 > @\n终点-起点 > #d\n# 普通备注\n3 # 3小时",
    );
    assert_eq!(rows[2], value("1560096000000"));
    assert_eq!(rows[3], value("2019-06-10"));
    assert_eq!(rows[4], value("151.00天"));
    assert_eq!(rows[5], None);
    assert_eq!(rows[6], value("3"));
}

#[test]
fn units_are_provided_by_the_host() {
    let units = Units {
        year: "y",
        month: "mo",
        week: "w",
        day: "d",
        hour: "h",
        minute: "min",
        second: "s",
        millisecond: "ms",
    };
    assert_eq!(
        evaluate_with_units("#1y2m1d2h2mm3s4ms > #\n#2m3mm > #m", &units),
        [value("1y2mo+1d 2h 2min 3s 4ms"), value("2mo+3.00min")]
    );
}

#[test]
fn invalid_temporal_values_do_not_compute() {
    for code in [
        "@2023-02-29",
        "@2024-13",
        "@2024-01-01 24:00",
        "@2024-01-01 10:60",
        "@2000 + @2020",
        "#1h + @today",
        "#1+2d",
        "#3:99",
        "#3:00:60",
        "#(3):30",
        "#0.1ms",
        "#1m > @",
        "#1ms > #ms",
        "#(1d",
        "#(1+2",
        "#(1+)d",
    ] {
        assert!(
            !matches!(evaluate(code), Some(Calculation::Value(_))),
            "{code}"
        );
    }
    for code in [
        "@9999-12-31 + #1d",
        "@0001 - #1ms",
        "#9223372036854775807ms + #1ms",
        "#9223372036854775807y",
        "@2000 + #9223372036854775807m",
        "#9223372036854775807:00",
        "9223372036854775807 > @",
    ] {
        assert_eq!(evaluate(code), Some(Calculation::Overflow), "{code}");
    }
    check(&[
        ("#-9223372036854775808ms", "-9223372036854775808ms"),
        ("#9223372036854775807ms > #s", "9223372036854775.81秒"),
    ]);
}

#[test]
fn nested_fields_share_the_depth_limit_and_error_handling() {
    let nested = format!("{}1{}", "#(".repeat(128), ")d".repeat(128));
    assert_eq!(evaluate(&nested), None);
    let rows = evaluate_sheet("次数=2\n时长=#(次数*3)h\n时长 > #m\n时长=#(1/0)h\n时长 > #m\n#1s");
    assert_eq!(rows[2], value("360.00分钟"));
    assert_eq!(rows[3], Some(Calculation::DivisionByZero));
    assert_eq!(rows[4], None);
    assert_eq!(rows[5], value("1000ms"));
}
