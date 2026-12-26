use super::*;
use regex::Regex;
use std::sync::LazyLock;

/// Translate math only. Never evaluate TeX source as Typst markup.
/// MiTeX emits library helper names for a few TeX environments.
pub fn convert(input: &str) -> Result<String> {
    ensure!(
        !input.trim().is_empty() && input.len() <= 32768,
        "公式为空或长度超过 32 KiB"
    );
    ensure!(
        !input.contains(['#', '$', '\0'])
            && ![
                "\\def",
                "\\newcommand",
                "\\input",
                "\\include",
                "\\write",
                "\\html",
                "\\href",
                "\\usepackage",
                "\\catcode",
                "\\csname"
            ]
            .iter()
            .any(|s| input.contains(s)),
        "不支持外部指令或自定义宏"
    );
    let mut depth = 0usize;
    let mut escape = false;
    for c in input.chars() {
        if escape {
            escape = false;
            continue;
        }
        match c {
            '\\' => escape = true,
            '{' => {
                depth += 1;
                ensure!(depth < 80, "公式嵌套过深");
            }
            '}' => depth = depth.checked_sub(1).context("公式括号不匹配")?,
            _ => {}
        }
    }
    ensure!(depth == 0, "公式括号不匹配");
    let value = mitex::convert_math_no_macro(input, None).map_err(|e| anyhow!(e))?;
    // The only code escape we introduce is the constant literal #none for a
    // delimiter-free matrix. No input data may contribute a code escape.
    ensure!(
        value.len() < 128 * 1024
            && !value.contains(['#', '$', '\0'])
            && !value.contains("//")
            && !value.contains("/*"),
        "不安全的数学表达式"
    );
    static TOKEN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\bzws\b|\b(?:mitexsqrt|[pbBvV]?matrix)\(").unwrap());
    let body = TOKEN
        .replace_all(&value, |c: &regex::Captures| match &c[0] {
            "zws" => "",
            "mitexsqrt(" => "sqrt(",
            "pmatrix(" => "mat(",
            "bmatrix(" => "mat(delim: \"[\", ",
            "Bmatrix(" => "mat(delim: \"{\", ",
            "vmatrix(" => "mat(delim: \"|\", ",
            "Vmatrix(" => "mat(delim: \"‖\", ",
            "matrix(" => "mat(delim: #none, ",
            _ => unreachable!(),
        })
        .into_owned();
    let tree = typst_syntax::parse_math(&body);
    ensure!(
        tree.errors_and_warnings().0.is_empty(),
        "不支持的数学排版语法"
    );
    Ok(body)
}
#[test]
fn reject_code_and_macro() {
    for bad in [
        r"\notARealCommand{x}",
        r"#read(../a)",
        r"\input{file}",
        r"\def\x{A}",
        "$$",
        r"\frac{",
    ] {
        assert!(convert(bad).is_err(), "{bad}");
    }
}
#[test]
fn matrices_and_fraction() {
    for expr in [
        r"\frac{a^2}{b}",
        r"\begin{pmatrix}1&2\\3&4\end{pmatrix}",
        r"\sqrt{\pi}",
        r"\sum_{k=1}^n k",
    ] {
        let body = convert(expr).unwrap();
        assert!(
            super::compile(format!("$ {body} $"), vec![]).is_ok(),
            "{expr} => {body}"
        );
    }
}

#[test]
fn matrix_conversions() {
    for kind in [
        "matrix", "pmatrix", "bmatrix", "Bmatrix", "vmatrix", "Vmatrix",
    ] {
        let expr = format!(r"\begin{{{kind}}}a&b\\c&d\end{{{kind}}}");
        let body = convert(&expr).unwrap();
        super::compile(format!("$ {body} $"), vec![])
            .unwrap_or_else(|e| panic!("{kind} {body}: {e}"));
    }
}

#[test]
fn separate_delimiters_and_literal_braces() {
    let math = convert(r"\begin{bmatrix}a&b\end{bmatrix}+\begin{vmatrix}c&d\end{vmatrix}").unwrap();
    assert!(
        math.contains("delim: \"[\"") && math.contains("delim: \"|\""),
        "{math}"
    );
    assert!(convert(r"\left\{ x \right.").is_ok());
    assert!(convert("}{").is_err());
}
