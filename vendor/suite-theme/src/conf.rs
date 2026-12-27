//! The small part of TOML that settings and theme files use: `[section]`,
//! `key = value`, comments; strings, numbers and true/false. A bad line
//! is reported with its number and skipped, so one typo never loses the rest.

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Str(String),
    Int(i64),
    Float(f64),
    Bool(bool),
}

impl Value {
    /// The value as it is written in a file.
    pub fn render(&self) -> String {
        match self {
            Value::Int(n) => n.to_string(),
            Value::Float(n) => format!("{n:?}"),
            Value::Bool(b) => b.to_string(),
            Value::Str(s) => {
                let mut out = String::from("\"");
                for c in s.chars() {
                    match c {
                        '"' => out.push_str("\\\""),
                        '\\' => out.push_str("\\\\"),
                        '\n' => out.push_str("\\n"),
                        '\t' => out.push_str("\\t"),
                        c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
                        c => out.push(c),
                    }
                }
                out.push('"');
                out
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Empty for keys above the first `[section]`.
    pub section: String,
    pub key: String,
    pub value: Value,
    /// 1-based.
    pub line: usize,
}

/// Something wrong in a file, for the user: "line 4: ...".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub line: usize,
    pub text: String,
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.text)
    }
}

/// Read a file's entries and the lines that make no sense.
pub fn parse(text: &str) -> (Vec<Entry>, Vec<Problem>) {
    let (mut entries, mut problems) = (Vec::new(), Vec::new());
    let mut section = String::new();
    for (i, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = i + 1;
        let t = raw.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some(name) = section_name(t) {
            section = name.to_string();
            continue;
        }
        match key_value(t) {
            Ok((key, value)) => entries.push(Entry {
                section: section.clone(),
                key: key.to_string(),
                value,
                line,
            }),
            Err(text) => problems.push(Problem {
                line,
                text: text.to_string(),
            }),
        }
    }
    (entries, problems)
}

fn section_name(t: &str) -> Option<&str> {
    let (name, rest) = t.strip_prefix('[')?.split_once(']')?;
    (is_key(name.trim()) && only_comment(rest)).then(|| name.trim())
}

fn is_key(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn only_comment(s: &str) -> bool {
    let s = s.trim();
    s.is_empty() || s.starts_with('#')
}

fn key_value(t: &str) -> Result<(&str, Value), &'static str> {
    let (key, v) = t.split_once('=').ok_or("expected name = value")?;
    let (key, v) = (key.trim(), v.trim());
    if !is_key(key) {
        return Err("a name can hold letters, digits, - and _");
    }
    if let Some(rest) = v.strip_prefix('"') {
        let (s, rest) = basic_string(rest)?;
        return if only_comment(rest) {
            Ok((key, Value::Str(s)))
        } else {
            Err("unexpected text after the closing quote")
        };
    }
    if let Some(rest) = v.strip_prefix('\'') {
        let (s, rest) = rest
            .split_once('\'')
            .ok_or("the closing quote is missing")?;
        return if only_comment(rest) {
            Ok((key, Value::Str(s.to_string())))
        } else {
            Err("unexpected text after the closing quote")
        };
    }
    let word = v.split('#').next().unwrap_or("").trim();
    match word {
        "true" => Ok((key, Value::Bool(true))),
        "false" => Ok((key, Value::Bool(false))),
        "" => Err("the value is missing (put text and colors in quotes)"),
        _ => match (word.parse(), word.parse::<f64>()) {
            (Ok(n), _) => Ok((key, Value::Int(n))),
            (_, Ok(n)) if n.is_finite() => Ok((key, Value::Float(n))),
            _ => Err("put text and colors in quotes"),
        },
    }
}

/// A "..." string after its opening quote: the text and what follows it.
fn basic_string(s: &str) -> Result<(String, &str), &'static str> {
    let mut out = String::new();
    let mut it = s.char_indices();
    while let Some((i, c)) = it.next() {
        match c {
            '"' => return Ok((out, &s[i + 1..])),
            '\\' => match it.next().map(|(_, c)| c) {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some(c @ ('"' | '\\')) => out.push(c),
                Some('u') => {
                    let mut n = 0;
                    for _ in 0..4 {
                        let d = it
                            .next()
                            .and_then(|(_, c)| c.to_digit(16))
                            .ok_or("\\u needs four hex digits")?;
                        n = n * 16 + d;
                    }
                    out.push(char::from_u32(n).ok_or("not a character")?);
                }
                _ => return Err("unknown \\ escape (write \\\\ for a backslash, or use '...')"),
            },
            c => out.push(c),
        }
    }
    Err("the closing quote is missing")
}

/// `text` with `key` in `[section]` set to `value`. Everything else (comments,
/// order, unknown keys) stays as the user wrote it.
pub fn set(text: &str, section: &str, key: &str, value: &Value) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let new = format!("{key} = {}", value.render());
    let mut current = "";
    let mut in_section = section.is_empty().then_some(0); // where a new key goes
    let mut found = None;
    for (i, raw) in lines.iter().enumerate() {
        let t = raw.trim_start_matches('\u{feff}').trim();
        if let Some(name) = section_name(t) {
            current = name;
            if current == section {
                in_section = Some(i + 1);
            }
        } else if current == section && !t.is_empty() && !t.starts_with('#') {
            in_section = Some(i + 1);
            if t.split_once('=').is_some_and(|(k, _)| k.trim() == key) {
                found = Some(i); // the last one wins, as in parse
            }
        }
    }
    match (found, in_section) {
        (Some(i), _) => {
            let comment = trailing_comment(&lines[i])
                .map(|c| format!("  {c}"))
                .unwrap_or_default();
            lines[i] = new + &comment;
        }
        (None, Some(at)) => lines.insert(at, new),
        (None, None) => {
            if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push(format!("[{section}]"));
            lines.push(new);
        }
    }
    let mut out = lines.join(eol);
    out.push_str(eol);
    out
}

/// The `# ...` after a value, when the line reads well.
fn trailing_comment(line: &str) -> Option<String> {
    let v = line.split_once('=')?.1.trim();
    let rest = if let Some(r) = v.strip_prefix('"') {
        basic_string(r).ok()?.1
    } else if let Some(r) = v.strip_prefix('\'') {
        r.split_once('\'')?.1
    } else {
        v
    };
    rest.find('#').map(|i| rest[i..].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_values_sections_and_comments() {
        let (e, p) = parse("\u{feff}a = 1 # one\r\n\r\n[look]\r\nb = \"x # \\\"y\\\" \\u00e9\"\r\nc = 'C:\\dir' # path\r\nd = true\r\n");
        assert!(p.is_empty(), "{p:?}");
        let got: Vec<_> = e
            .iter()
            .map(|e| (e.section.as_str(), e.key.as_str(), e.value.clone(), e.line))
            .collect();
        assert_eq!(
            got,
            [
                ("", "a", Value::Int(1), 1),
                ("look", "b", Value::Str("x # \"y\" é".into()), 4),
                ("look", "c", Value::Str("C:\\dir".into()), 5),
                ("look", "d", Value::Bool(true), 6),
            ]
        );
    }

    #[test]
    fn a_bad_line_is_named_and_the_rest_is_kept() {
        let (e, p) = parse("a = 1\nnonsense\nb = #fff\nc = \"open\nd = 2\n");
        assert_eq!(
            e.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(),
            ["a", "d"]
        );
        assert_eq!(p.iter().map(|p| p.line).collect::<Vec<_>>(), [2, 3, 4]);
        assert!(p[0].to_string().starts_with("line 2: "));
    }

    #[test]
    fn set_keeps_what_the_user_wrote() {
        let text = "# mine\nwrap = false  # long lines\nother = 1\n\n[font]\nface = \"A\"\n";
        let t = set(text, "", "wrap", &Value::Bool(true));
        assert_eq!(
            t,
            "# mine\nwrap = true  # long lines\nother = 1\n\n[font]\nface = \"A\"\n"
        );
        assert_eq!(
            set(text, "", "new", &Value::Int(3)),
            "# mine\nwrap = false  # long lines\nother = 1\nnew = 3\n\n[font]\nface = \"A\"\n"
        );
        assert!(set(text, "font", "size", &Value::Int(11))
            .ends_with("[font]\nface = \"A\"\nsize = 11\n"));
        assert!(set(text, "x", "y", &Value::Int(1)).ends_with("face = \"A\"\n\n[x]\ny = 1\n"));
        assert_eq!(set("", "", "a", &Value::Int(1)), "a = 1\n");
        assert_eq!(set("a = 1\r\n", "", "a", &Value::Int(2)), "a = 2\r\n");
    }

    #[test]
    fn every_string_survives_a_round_trip() {
        for s in [
            "",
            "a\"b",
            r"C:\x\",
            "tab\tnew\nline",
            "é😀",
            "\u{1}",
            "# not a comment",
            "'",
        ] {
            let (e, p) = parse(&set("", "", "k", &Value::Str(s.into())));
            assert!(p.is_empty(), "{s:?} {p:?}");
            assert_eq!(e[0].value, Value::Str(s.into()));
        }
        assert_eq!(
            parse(&set("", "", "k", &Value::Float(10.5))).0[0].value,
            Value::Float(10.5)
        );
    }
}
