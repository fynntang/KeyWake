//! A preview process handles exactly one expression and never opens an editor.
use crate::{receive, send};
use std::ffi::OsStr;
use std::io::{self, BufRead, Write};

pub const ARG: &str = "--keywake-preview-v1";

/// Only arithmetic characters may leave the search box. The plugin owns parsing.
pub fn accepts(query: &str) -> bool {
    if query.len() > 512 {
        return false;
    }
    let text = query.trim_end_matches([' ', '　']);
    let expression = text.strip_suffix(['=', '＝']).unwrap_or(text);
    let (mut digit, mut operator) = (false, false);
    for ch in expression.chars() {
        match ch {
            '0'..='9' | '０'..='９' => digit = true,
            '+' | '-' | '*' | '/' | '＋' | '－' | '＊' | '／' | '×' | '÷' | '−' => {
                operator = true
            }
            '(' | ')' | '.' | '（' | '）' | '．' | ' ' | '　' => {}
            _ => return false,
        }
    }
    digit && operator
}

pub fn valid_result(value: &str) -> bool {
    value.len() <= 256 && !value.trim().is_empty() && !value.chars().any(char::is_control)
}

pub fn serve(evaluate: impl FnOnce(&str) -> Option<String>) -> bool {
    if std::env::args_os().nth(1).as_deref() != Some(OsStr::new(ARG)) {
        return false;
    }
    let _ = respond(io::stdin().lock(), io::stdout().lock(), evaluate);
    true
}

fn respond(
    mut input: impl BufRead,
    output: impl Write,
    evaluate: impl FnOnce(&str) -> Option<String>,
) -> io::Result<()> {
    let query: String = receive(&mut input)?;
    let answer = if accepts(&query) {
        evaluate(&query).filter(|value| valid_result(value))
    } else {
        None
    };
    send(output, answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_search_text_control_characters_and_long_inputs() {
        for line in [
            "1+2",
            "（３．５＋６）× 2 ÷ ３＝",
            "−.5 * (4 - 1) =",
            "３＊４／２－１",
        ] {
            assert!(accepts(line));
        }
        for line in [
            "",
            "hello",
            "计算",
            "123",
            "１２３",
            "1+2元",
            "1\n+2",
            "2+3;4",
            "1=2+3",
            "(+)",
        ] {
            assert!(!accepts(line));
        }
        assert!(!accepts(&"1+".repeat(257)));
    }

    #[test]
    fn one_versioned_exchange_and_no_evaluation_of_non_arithmetic_queries() {
        let mut bytes = Vec::new();
        send(&mut bytes, "1+2").unwrap();
        send(&mut bytes, "a note").unwrap();
        let mut input = &bytes[..];
        let mut output = Vec::new();
        respond(&mut input, &mut output, |q| {
            assert_eq!(q, "1+2");
            Some("3".into())
        })
        .unwrap();
        respond(&mut input, &mut output, |_| panic!("unexpected evaluation")).unwrap();
        let mut replies = &output[..];
        assert_eq!(
            receive::<Option<String>>(&mut replies).unwrap().as_deref(),
            Some("3")
        );
        assert_eq!(receive::<Option<String>>(&mut replies).unwrap(), None);
        assert!(replies.is_empty());
    }

    #[test]
    fn malformed_or_oversize_frames_do_not_reach_the_plugin() {
        for data in [
            r#"{"version":0,"message":"1+2"}"#.to_owned(),
            "1+".repeat(4096),
        ] {
            let input = format!("{data}\n");
            assert!(
                respond(input.as_bytes(), io::sink(), |_| panic!(
                    "unexpected evaluation"
                ))
                .is_err()
            );
        }
        assert!(!valid_result("1\n2"));
        assert!(!valid_result(&"1".repeat(257)));
    }
}
