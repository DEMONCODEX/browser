use super::{calc, shorthand::canonical_factor, syntax::*, tables::*};
use crate::primitives::normalize_css_numbers;

fn family(v: &str) -> String {
    let mut parts = vec![];
    for fam in split(v, |c| c == ',') {
        if fam.is_empty() {
            continue;
        }
        if fam.starts_with(['\'', '"']) {
            let Some(body) = quoted(fam).filter(|q| q.len() + 2 == fam.len()) else {
                return String::new();
            };
            let body = unescape(body);
            let ident = body.split(' ').all(|w| {
                let s = w.strip_prefix('-').unwrap_or(w);
                s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            });
            let lower = body.to_ascii_lowercase();
            parts.push(
                if ident
                    && !wide(&lower)
                    && lower != "default"
                    && !GENERIC_FONT_FAMILIES.contains(&lower.as_str())
                {
                    body
                } else {
                    quote(&body)
                },
            );
        } else {
            parts.push(fam.split_whitespace().collect::<Vec<_>>().join(" "))
        }
    }
    parts.join(", ")
}
fn strings(mut s: &str) -> String {
    let mut out = String::new();
    while let Some(i) = s.find(['\'', '"']) {
        out.push_str(&s[..i]);
        s = &s[i..];
        let Some(body) = quoted(s) else { break };
        out.push('"');
        out.push_str(&body.replace('"', "\\\""));
        out.push('"');
        s = &s[body.len() + 2..];
    }
    out.push_str(s);
    out
}
fn format_lab_number(num: f64) -> String {
    let num = if num == 0.0 { 0.0 } else { num };
    let rounded = format!("{num:.11e}").parse::<f64>().unwrap_or(num);
    let s = if rounded == 0.0 {
        "0".to_string()
    } else {
        format!("{rounded}")
    };
    if s == "-0" {
        "0".to_string()
    } else {
        s
    }
}
fn parse_lab_component(
    tok: &str,
    pct_divisor: f64,
    pct_scale: f64,
    min_val: Option<f64>,
    max_val: Option<f64>,
) -> Option<String> {
    let t = tok.trim();
    if t.eq_ignore_ascii_case("none") {
        return Some("none".to_string());
    }
    if t.len() >= 5 && t[..5].eq_ignore_ascii_case("calc(") {
        return calc::valid(t).then(|| t.to_string());
    }
    let (num_str, is_pct) = match t.strip_suffix('%') {
        Some(rest) => (rest, true),
        None => (t, false),
    };
    if num_str.is_empty() || num_str.ends_with('.') || num_str.contains('%') {
        return None;
    }
    let mut num = number(num_str)?;
    if !num.is_finite() {
        return None;
    }
    if is_pct {
        num = (num * pct_scale) / pct_divisor;
    }
    if let Some(min) = min_val {
        if num < min {
            num = min;
        }
    }
    if let Some(max) = max_val {
        if num > max {
            num = max;
        }
    }
    Some(format_lab_number(num))
}
pub(super) fn normalize_lab_color(val: &str) -> Option<String> {
    let trimmed = val.trim();
    if trimmed.len() < 5 || !trimmed[..4].eq_ignore_ascii_case("lab(") || !trimmed.ends_with(')') {
        return None;
    }
    let inner = trimmed[4..trimmed.len() - 1].trim();
    let parts = split(inner, |c| c == '/');
    if parts.len() > 2 {
        return None;
    }
    let main = parts[0].trim();
    let alpha_part = if parts.len() == 2 {
        let a = parts[1].trim();
        if a.is_empty() || split(a, |c| c == ',').len() > 1 {
            return None;
        }
        Some(a)
    } else {
        None
    };
    if split(main, |c| c == ',').len() > 1 {
        return None;
    }
    let toks = words(main);
    if toks.len() != 3 {
        return None;
    }
    let l = parse_lab_component(toks[0], 1.0, 1.0, Some(0.0), Some(100.0))?;
    let a = parse_lab_component(toks[1], 1.0, 1.25, None, None)?;
    let b = parse_lab_component(toks[2], 1.0, 1.25, None, None)?;
    let Some(alpha_part) = alpha_part else {
        return Some(format!("lab({l} {a} {b})"));
    };
    let alpha_toks = words(alpha_part);
    if alpha_toks.len() != 1 {
        return None;
    }
    let alpha = parse_lab_component(alpha_toks[0], 100.0, 1.0, Some(0.0), Some(1.0))?;
    if alpha == "1" {
        Some(format!("lab({l} {a} {b})"))
    } else {
        Some(format!("lab({l} {a} {b} / {alpha})"))
    }
}
fn normalize_lab_functions(v: &str) -> String {
    if !v.to_ascii_lowercase().contains("lab(") {
        return v.to_string();
    }
    let bytes = v.as_bytes();
    let mut out = String::with_capacity(v.len());
    let mut i = 0;
    while i < bytes.len() {
        let ch = bytes[i];
        if ch == b'"' || ch == b'\'' {
            let start = i;
            i += 1;
            while i < bytes.len() && bytes[i] != ch {
                if bytes[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
            out.push_str(&v[start..i]);
            continue;
        }
        let at_ident = i == 0
            || !(bytes[i - 1].is_ascii_alphanumeric() || matches!(bytes[i - 1], b'_' | b'-'));
        if at_ident
            && v.get(i..i + 4)
                .is_some_and(|s| s.eq_ignore_ascii_case("lab("))
        {
            let mut depth = 1usize;
            let mut j = i + 4;
            while j < bytes.len() && depth > 0 {
                match bytes[j] {
                    b'(' => depth += 1,
                    b')' => depth -= 1,
                    _ => {}
                }
                j += 1;
            }
            if depth == 0 {
                if let Some(canon) = normalize_lab_color(&v[i..j]) {
                    out.push_str(&canon);
                    i = j;
                    continue;
                }
            }
        }
        let ch_str = v[i..].chars().next().unwrap();
        out.push(ch_str);
        i += ch_str.len_utf8();
    }
    out
}
pub(super) fn normalize(v: &str) -> String {
    let lower = v.to_ascii_lowercase();
    if !lower.contains("url(") && !lower.contains("counter(") {
        return normalize_css_numbers(&normalize_lab_functions(v));
    }
    let mut start = 0;
    let mut out = String::new();
    for (i, _) in lower.match_indices('(') {
        if i < start {
            continue;
        }
        let Some(prefix) = lower.get(..i) else {
            continue;
        };
        let url = prefix.ends_with("url");
        if !url && !prefix.ends_with("counter") {
            continue;
        }
        let begin = i - if url { 3 } else { 7 };
        if begin < start {
            continue;
        }
        let tail = &v[i + 1..];
        let Some(end) = find(tail, ')') else { break };
        let body = tail[..end].trim();
        out.push_str(&v[start..begin]);
        if url {
            let body = quoted(body).unwrap_or(body);
            out.push_str(&format!("url(\"{body}\")"));
        } else if let Some((name, style)) = body
            .split_once(',')
            .filter(|(_, style)| style.trim().eq_ignore_ascii_case("decimal"))
        {
            let _ = style;
            out.push_str(&format!("counter({})", name.trim()));
        } else {
            out.push_str(&v[begin..i + 2 + end]);
        }
        start = i + 2 + end;
    }
    out.push_str(&v[start..]);
    normalize_css_numbers(&normalize_lab_functions(&out))
}
fn spacing(s: &str) -> String {
    if let Some(expr) = s.strip_prefix("calc(").and_then(|s| s.strip_suffix(')')) {
        let t = words(expr);
        if let [a, op @ ("+" | "-"), b] = t.as_slice() {
            if let Some(n) = b.strip_suffix('%').and_then(number) {
                if let Some(m) = a.strip_suffix('%').and_then(number) {
                    return format!("{}%", if *op == "+" { m + n } else { m - n });
                }
                if *op == "-" {
                    return format!("calc(-{n}% + {a})");
                }
            }
        }
    }
    s.into()
}
pub(super) fn value(name: &str, v: &str) -> String {
    let s = normalize(v);
    if wide(&s) || substitutions(&s) {
        return s;
    }
    let ordered = |order: &str| {
        order
            .split_whitespace()
            .filter(|&t| s.split_whitespace().any(|x| x == t))
            .collect::<Vec<_>>()
            .join(" ")
    };
    match name {
        "font-family" => family(&s),
        "content" | "quotes" => strings(&s),
        "font" => s.split('/').map(str::trim).collect::<Vec<_>>().join(" / "),
        "flex-grow" | "flex-shrink" => {
            if let Some(n) = number(&s) {
                n.to_string()
            } else {
                canonical_factor(&s, true)
            }
        }
        "flex-basis" => canonical_factor(&s, false),
        "align-self" | "justify-self" | "align-content"
            if s.eq_ignore_ascii_case("first baseline") =>
        {
            "baseline".into()
        }
        "hyphenate-character" if s.starts_with('"') => quoted(&s)
            .map(|q| format!("\"{}\"", unescape(q)))
            .unwrap_or(s),
        "hyphenate-limit-chars" => {
            let mut t: Vec<_> = words(&s)
                .into_iter()
                .map(|v| {
                    v.strip_prefix("calc(")
                        .and_then(|x| x.strip_suffix(')'))
                        .and_then(number)
                        .map_or_else(|| v.to_string(), |n| n.floor().to_string())
                })
                .collect();
            while t.len() > 1 && t.last() == t.get(t.len() - 2) {
                t.pop();
            }
            t.join(" ")
        }
        "text-transform" if !matches!(s.as_str(), "none" | "math-auto") => {
            ordered("capitalize uppercase lowercase full-width full-size-kana")
        }
        "text-autospace" if !matches!(s.as_str(), "normal" | "auto" | "no-autospace") => {
            ordered("ideograph-alpha ideograph-numeric punctuation insert replace")
        }
        "text-justify" if s == "distribute" => "inter-character".into(),
        "text-wrap" => {
            let o = ordered("nowrap balance stable pretty");
            if o.is_empty() {
                "wrap".into()
            } else {
                o
            }
        }
        "letter-spacing" | "word-spacing" => spacing(&s),
        "text-indent" => {
            let mut parts = words(&s);
            parts.sort_by_key(|t| match *t {
                "hanging" => 1,
                "each-line" => 2,
                _ => 0,
            });
            parts.join(" ")
        }
        "text-spacing" if !matches!(s.as_str(), "none" | "auto") => {
            let o = ordered("trim-start space-all no-autospace");
            match o.as_str() {
                "" => "normal".into(),
                "space-all no-autospace" => "none".into(),
                _ => o,
            }
        }
        _ => s,
    }
}
pub(super) fn stored(name: &str, v: String) -> String {
    if LENGTH_VALUED.contains(&name) && number(&v) == Some(0.) {
        return "0px".into();
    }
    if OPACITY_VALUED.contains(&name) {
        if let Some(n) = v.strip_suffix('%').and_then(number) {
            return (n / 100.).to_string();
        }
    }
    if name == "paint-order" && !wide(&v) && !substitutions(&v) {
        return crate::svg_interfaces::members::presentation::paint_order(&v.to_ascii_lowercase());
    }
    if matches!(
        name,
        "stroke-width" | "stroke-dashoffset" | "stroke-dasharray"
    ) {
        return dash(&v)
            .into_iter()
            .map(|t| {
                if let Some(n) = calc::fold(t) {
                    return n;
                }
                if let Some((_, u)) = numeric(t) {
                    return format!("{}{}", &t[..t.len() - u.len()], u.to_ascii_lowercase());
                }
                t.to_owned()
            })
            .collect::<Vec<_>>()
            .join(", ");
    }
    v
}
