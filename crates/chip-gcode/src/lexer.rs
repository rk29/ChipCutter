//! Whitespace-optional RS274NGC / GRBL / LinuxCNC / Fanuc / Haas G-code word tokenizer.

use crate::diagnostics::{ParseDiagnostic, ParseDiagnosticKind, ParseSeverity};

/// Single parsed address word on a G-code line (e.g. `G1`, `X10.5`, `Y-.25`, `F800`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Word {
    /// Uppercase ASCII address letter (`'G'`, `'M'`, `'X'`, `'Y'`, `'Z'`, `'I'`, `'J'`, `'K'`, `'R'`, `'F'`, `'S'`, `'T'`, `'P'`, `'Q'`, `'H'`, `'D'`, `'L'`, `'A'`, `'B'`, `'C'`, ...).
    pub letter: char,
    /// Parsed finite `f64` numeric operand.
    pub value: f64,
    /// 1-based byte column of the address letter on the raw line.
    pub column: usize,
}

/// Lexed representation of a single 1-based G-code source line.
#[derive(Debug, Clone)]
pub(crate) struct LexedLine {
    pub line_number: usize,
    pub block_number: Option<u32>,
    pub block_delete: bool,
    pub is_tape_marker: bool,
    pub program_number: Option<u32>,
    pub words: Vec<Word>,
    pub comments: Vec<String>,
    pub raw_line: String,
}

/// Normalizes a G or M numeric code value into `(major, optional_tenths)`.
///
/// Examples:
/// - `0.0` / `00` -> `Some((0, None))`
/// - `1.0` / `01` -> `Some((1, None))`
/// - `90.1` -> `Some((90, Some(1)))`
/// - `59.3` -> `Some((59, Some(3)))`
/// - `38.2` -> `Some((38, Some(2)))`
pub(crate) fn normalize_gm_code(value: f64) -> Option<(i32, Option<u8>)> {
    if !value.is_finite() || value < -0.5 || value > 9999.5 {
        return None;
    }
    let scaled_tenths = (value * 10.0).round();
    if (value * 10.0 - scaled_tenths).abs() > 1e-4 {
        return None;
    }
    let total_tenths = scaled_tenths as i64;
    if total_tenths < 0 {
        return None;
    }
    let major = (total_tenths / 10) as i32;
    let rem = (total_tenths % 10) as u8;
    let minor = if rem == 0 { None } else { Some(rem) };
    Some((major, minor))
}

/// Lexes a single source line into address words, comments, block numbers, and diagnostics.
pub(crate) fn lex_line(
    line_number: usize,
    raw_line: &str,
    diagnostics: &mut Vec<ParseDiagnostic>,
) -> LexedLine {
    let trimmed_raw = raw_line.trim_end_matches(['\r', '\n']);
    let mut out = LexedLine {
        line_number,
        block_number: None,
        block_delete: false,
        is_tape_marker: false,
        program_number: None,
        words: Vec::new(),
        comments: Vec::new(),
        raw_line: trimmed_raw.trim().to_string(),
    };

    let bytes = trimmed_raw.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;

    // Skip leading whitespace
    while i < len && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if i >= len {
        return out;
    }

    // Tape delimiter `%`
    if bytes[i] == b'%' {
        out.is_tape_marker = true;
        return out;
    }

    // Optional block-delete `/` prefix (supports `/`, `/1`, `/2`, etc.)
    if bytes[i] == b'/' {
        out.block_delete = true;
        i += 1;
        while i < len && bytes[i].is_ascii_digit() {
            i += 1;
        }
    }

    // Strip inline `( ... )` and `; ...` comments into a clean code stream with original byte indices
    let mut code_chars: Vec<(usize, u8)> = Vec::with_capacity(len.saturating_sub(i));
    let mut pos = i;
    while pos < len {
        let b = bytes[pos];
        if b == b';' {
            let comment = trimmed_raw[pos + 1..].trim().to_string();
            if !comment.is_empty() {
                out.comments.push(comment);
            }
            break;
        }
        if b == b'(' {
            let start_col = pos + 1;
            pos += 1;
            let comment_start = pos;
            let mut depth = 1usize;
            while pos < len && depth > 0 {
                if bytes[pos] == b'(' {
                    depth += 1;
                } else if bytes[pos] == b')' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                pos += 1;
            }
            let comment = trimmed_raw[comment_start..pos].trim().to_string();
            if !comment.is_empty() {
                out.comments.push(comment);
            }
            if depth == 0 {
                pos += 1;
            } else {
                diagnostics.push(ParseDiagnostic::new(
                    line_number,
                    Some(start_col),
                    ParseSeverity::Warning,
                    ParseDiagnosticKind::UnclosedComment,
                    None,
                    "unclosed parenthesized comment '(' extends to end of line",
                    trimmed_raw,
                ));
            }
            continue;
        }
        if b == b')' {
            diagnostics.push(ParseDiagnostic::new(
                line_number,
                Some(pos + 1),
                ParseSeverity::Warning,
                ParseDiagnosticKind::SyntaxError,
                None,
                "unexpected closing parenthesis ')' without matching '('",
                trimmed_raw,
            ));
            pos += 1;
            continue;
        }
        code_chars.push((pos, b));
        pos += 1;
    }

    // Detect `#` macro variables, `[...]` bracket expressions, or RS274NGC `O-word` subprogram/control flow
    if let Some((col, kind_msg, code_str)) = detect_macro_or_osub(&code_chars) {
        diagnostics.push(ParseDiagnostic::new(
            line_number,
            Some(col + 1),
            ParseSeverity::Error,
            ParseDiagnosticKind::UnsupportedCode,
            Some(code_str),
            kind_msg,
            trimmed_raw,
        ));
        return out;
    }

    // Parse address words (whitespace-optional, e.g. `G01X10.5Y-.25F800`)
    let mut ci = 0usize;
    let clen = code_chars.len();
    while ci < clen {
        let (orig_col, b) = code_chars[ci];
        if b.is_ascii_whitespace() {
            ci += 1;
            continue;
        }
        if !b.is_ascii_alphabetic() {
            let ch = b as char;
            diagnostics.push(ParseDiagnostic::new(
                line_number,
                Some(orig_col + 1),
                ParseSeverity::Error,
                ParseDiagnosticKind::SyntaxError,
                None,
                format!("unexpected character '{ch}' outside G-code word or comment"),
                trimmed_raw,
            ));
            ci += 1;
            continue;
        }

        let letter = (b as char).to_ascii_uppercase();
        ci += 1;

        // Skip optional whitespace between letter and numeric operand
        while ci < clen && code_chars[ci].1.is_ascii_whitespace() {
            ci += 1;
        }

        // Check for explicit non-finite literal tokens like `NaN` or `Inf` attached to an address
        if ci < clen && code_chars[ci].1.is_ascii_alphabetic() {
            let mut alpha_buf = String::new();
            let save_ci = ci;
            while ci < clen && code_chars[ci].1.is_ascii_alphabetic() {
                alpha_buf.push((code_chars[ci].1 as char).to_ascii_lowercase());
                ci += 1;
            }
            if matches!(alpha_buf.as_str(), "nan" | "inf" | "infinity") {
                diagnostics.push(ParseDiagnostic::new(
                    line_number,
                    Some(orig_col + 1),
                    ParseSeverity::Error,
                    ParseDiagnosticKind::NonFiniteNumber,
                    Some(format!("{letter}{alpha_buf}")),
                    format!("non-finite numeric literal '{alpha_buf}' on address '{letter}'"),
                    trimmed_raw,
                ));
                continue;
            }
            // Otherwise restore so the next letter is parsed as its own word and report missing number
            ci = save_ci;
            diagnostics.push(ParseDiagnostic::new(
                line_number,
                Some(orig_col + 1),
                ParseSeverity::Error,
                ParseDiagnosticKind::SyntaxError,
                Some(letter.to_string()),
                format!("address letter '{letter}' is missing a numeric value"),
                trimmed_raw,
            ));
            continue;
        }

        // Collect numeric operand: optional sign, digits, optional decimal point + digits
        let mut num_buf = String::new();
        let mut has_digit = false;
        let mut has_dot = false;

        if ci < clen && (code_chars[ci].1 == b'+' || code_chars[ci].1 == b'-') {
            num_buf.push(code_chars[ci].1 as char);
            ci += 1;
            // Handle `-nan` / `+inf`
            if ci < clen && code_chars[ci].1.is_ascii_alphabetic() {
                let save_ci = ci;
                let mut alpha_buf = String::new();
                while ci < clen && code_chars[ci].1.is_ascii_alphabetic() {
                    alpha_buf.push((code_chars[ci].1 as char).to_ascii_lowercase());
                    ci += 1;
                }
                if matches!(alpha_buf.as_str(), "nan" | "inf" | "infinity") {
                    diagnostics.push(ParseDiagnostic::new(
                        line_number,
                        Some(orig_col + 1),
                        ParseSeverity::Error,
                        ParseDiagnosticKind::NonFiniteNumber,
                        Some(format!("{letter}{num_buf}{alpha_buf}")),
                        format!(
                            "non-finite numeric literal '{num_buf}{alpha_buf}' on address '{letter}'"
                        ),
                        trimmed_raw,
                    ));
                    continue;
                }
                ci = save_ci;
            }
        }

        while ci < clen {
            let nb = code_chars[ci].1;
            if nb.is_ascii_digit() {
                has_digit = true;
                num_buf.push(nb as char);
                ci += 1;
            } else if nb == b'.' && !has_dot {
                has_dot = true;
                num_buf.push('.');
                ci += 1;
            } else {
                break;
            }
        }

        if !has_digit {
            diagnostics.push(ParseDiagnostic::new(
                line_number,
                Some(orig_col + 1),
                ParseSeverity::Error,
                ParseDiagnosticKind::SyntaxError,
                Some(letter.to_string()),
                format!("address letter '{letter}' has no numeric digits"),
                trimmed_raw,
            ));
            continue;
        }

        match num_buf.parse::<f64>() {
            Ok(val) if val.is_finite() => match letter {
                'N' => {
                    if val >= 0.0 && val <= f64::from(u32::MAX) {
                        out.block_number = Some(val.round() as u32);
                    }
                }
                'O' => {
                    if val >= 0.0 && val <= f64::from(u32::MAX) {
                        out.program_number = Some(val.round() as u32);
                    }
                }
                _ => {
                    out.words.push(Word {
                        letter,
                        value: val,
                        column: orig_col + 1,
                    });
                }
            },
            _ => {
                diagnostics.push(ParseDiagnostic::new(
                    line_number,
                    Some(orig_col + 1),
                    ParseSeverity::Error,
                    ParseDiagnosticKind::NonFiniteNumber,
                    Some(format!("{letter}{num_buf}")),
                    format!(
                        "invalid or non-finite numeric value '{num_buf}' on address '{letter}'"
                    ),
                    trimmed_raw,
                ));
            }
        }
    }

    out
}

/// Detects macro variables (`#100`, `#<x>`), bracketed expressions (`[1+2]`), or LinuxCNC
/// `O-word` subprogram/control-flow directives (`O100 sub`, `O100 call`, `O100 if`, `O100 while`,
/// `O100 do`, `O100 endsub`, etc.) while allowing simple Fanuc/Haas program numbers like `O1234`.
fn detect_macro_or_osub(code_chars: &[(usize, u8)]) -> Option<(usize, String, String)> {
    for &(col, b) in code_chars {
        if b == b'#' {
            return Some((
                col,
                "macro variables/parameters ('#') are not supported in offline backplot"
                    .to_string(),
                "#".to_string(),
            ));
        }
        if b == b'[' || b == b']' || b == b'=' {
            return Some((
                col,
                "macro expression syntax ('[...]' / '=') is not supported in offline backplot"
                    .to_string(),
                (b as char).to_string(),
            ));
        }
    }

    let s: String = code_chars.iter().map(|&(_, b)| b as char).collect();
    let trimmed = s.trim();
    if trimmed.len() >= 2
        && (trimmed.starts_with('O') || trimmed.starts_with('o'))
        && let Some(first_col) = code_chars
            .iter()
            .find(|&&(_, b)| !b.is_ascii_whitespace())
            .map(|&(c, _)| c)
    {
        let lower = trimmed.to_ascii_lowercase();
        let rest = lower[1..].trim_start();
        // Named O-subroutine (`O<name> sub` / `O<name> call`)
        if rest.starts_with('<') {
            return Some((
                first_col,
                "O-word named subroutine/control flow is not supported in offline backplot"
                    .to_string(),
                "O-sub".to_string(),
            ));
        }
        // Numeric O-word followed by a keyword (`sub`, `endsub`, `call`, `if`, `else`, `elseif`, `endif`, `while`, `endwhile`, `do`, `repeat`, `endrepeat`, `return`, `break`, `continue`)
        let mut tokens = lower.split_whitespace();
        let _o_tok = tokens.next();
        if let Some(kw) = tokens.next()
            && matches!(
                kw,
                "sub"
                    | "endsub"
                    | "call"
                    | "if"
                    | "else"
                    | "elseif"
                    | "endif"
                    | "while"
                    | "endwhile"
                    | "do"
                    | "repeat"
                    | "endrepeat"
                    | "return"
                    | "break"
                    | "continue"
            )
        {
            return Some((
                first_col,
                format!(
                    "O-word control flow / subroutine ('{kw}') is not supported in offline backplot"
                ),
                format!("O-{kw}"),
            ));
        }
    }

    None
}
