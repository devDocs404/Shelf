//! Turns README and release-note Markdown into blocks the interface can draw natively.
//!
//! Only the parts people actually meet in a README are understood: headings, paragraphs, nested
//! and numbered lists, task lists, quotes, code, tables, links and inline emphasis. Raw HTML is
//! reduced to the text it wraps. Pictures are left out of the text and collected separately by
//! [`collect_screenshots`], so the app page can show them as a gallery.

use std::{collections::BTreeMap, ops::Range};

/// Longest document drawn on the app page. Longer ones end with a link to GitHub.
pub const MAX_BLOCKS: usize = 240;
const MAX_TABLE_ROWS: usize = 40;
const MAX_TABLE_COLUMNS: usize = 8;
const MAX_INLINE_DEPTH: usize = 6;
/// How far ahead a closing mark is searched for, so a hostile README cannot stall the window.
const MAX_LOOKAHEAD: usize = 2000;
pub const MAX_SCREENSHOTS: usize = 8;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MdStyle {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
}

/// A run of text that differs from plain body text. Ranges are byte offsets into [`MdText::text`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MdSpan {
    pub range: Range<usize>,
    pub style: MdStyle,
    pub link: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MdText {
    pub text: String,
    /// Sorted, never overlapping, never empty.
    pub spans: Vec<MdSpan>,
}

impl MdText {
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdBlock {
    Heading {
        level: u8,
        text: MdText,
    },
    Paragraph(MdText),
    ListItem {
        /// `"3."` for numbered lists, `None` for bullets.
        number: Option<String>,
        /// `Some` for `- [ ]` task items.
        checked: Option<bool>,
        depth: u8,
        text: MdText,
    },
    Blockquote(MdText),
    CodeBlock(String),
    Table {
        header: Vec<MdText>,
        rows: Vec<Vec<MdText>>,
    },
}

/// What the lines being collected will become once the block ends.
enum Open {
    Paragraph,
    Quote,
    Item {
        number: Option<String>,
        checked: Option<bool>,
        depth: u8,
    },
}

struct Builder<'a> {
    repo: &'a str,
    refs: BTreeMap<String, String>,
    blocks: Vec<MdBlock>,
    open: Open,
    buf: Vec<String>,
    indents: Vec<usize>,
}

impl Builder<'_> {
    fn inline(&self, raw: &str) -> MdText {
        parse_inline(raw, self.repo, &self.refs)
    }

    fn flush(&mut self) {
        let open = std::mem::replace(&mut self.open, Open::Paragraph);
        if self.buf.is_empty() {
            return;
        }
        let text = self.inline(&self.buf.join(" "));
        self.buf.clear();
        if text.is_empty() {
            return;
        }
        self.blocks.push(match open {
            Open::Paragraph => MdBlock::Paragraph(text),
            Open::Quote => MdBlock::Blockquote(text),
            Open::Item {
                number,
                checked,
                depth,
            } => MdBlock::ListItem {
                number,
                checked,
                depth,
                text,
            },
        });
    }

    fn heading(&mut self, level: u8, raw: &str) {
        let text = self.inline(raw);
        if !text.is_empty() {
            self.blocks.push(MdBlock::Heading { level, text });
        }
    }
}

/// Parses Markdown from `repo` (`owner/name`), which relative links are resolved against.
pub fn parse_markdown_blocks(raw: &str, repo: &str) -> Vec<MdBlock> {
    let lines = visible_lines(raw);
    let mut b = Builder {
        repo,
        refs: collect_link_references(&lines),
        blocks: Vec::new(),
        open: Open::Paragraph,
        buf: Vec::new(),
        indents: Vec::new(),
    };

    let mut i = 0;
    while i < lines.len() && b.blocks.len() < MAX_BLOCKS {
        let (line, is_code) = &lines[i];
        if *is_code {
            b.flush();
            let start = i;
            while i < lines.len() && lines[i].1 {
                i += 1;
            }
            let code = dedent(&lines[start..i]);
            if !code.is_empty() {
                b.blocks.push(MdBlock::CodeBlock(code));
            }
            continue;
        }
        i += 1;

        let trimmed = line.trim();
        let indent = indent_width(line);
        if trimmed.is_empty() {
            b.flush();
            continue;
        }
        if parse_link_reference(trimmed).is_some() {
            b.flush();
            continue;
        }

        // Underlined headings: a paragraph followed by `===` or `---`.
        if matches!(b.open, Open::Paragraph) && !b.buf.is_empty() {
            let level = if trimmed.bytes().all(|c| c == b'=') {
                Some(1)
            } else if trimmed.len() > 1 && trimmed.bytes().all(|c| c == b'-') {
                Some(2)
            } else {
                None
            };
            if let Some(level) = level {
                let title = b.buf.join(" ");
                b.buf.clear();
                b.heading(level, &title);
                continue;
            }
        }
        if is_rule(trimmed) {
            b.flush();
            b.indents.clear();
            continue;
        }

        if let Some((level, rest)) = parse_heading(trimmed).or_else(|| parse_html_heading(trimmed))
        {
            b.flush();
            b.indents.clear();
            b.heading(level, rest);
            continue;
        }

        if let Some(quoted) = trimmed.strip_prefix('>') {
            if !matches!(b.open, Open::Quote) {
                b.flush();
                b.open = Open::Quote;
            }
            let quoted = quoted.trim_start_matches(['>', ' ']).trim();
            match alert_label(quoted) {
                Some(label) => b.buf.push(format!("**{label}:**")),
                None if quoted.is_empty() => {
                    b.flush();
                    b.open = Open::Quote;
                }
                None => b.buf.push(quoted.to_string()),
            }
            continue;
        }

        if trimmed.contains('|')
            && b.buf.is_empty()
            && let Some((delimiter, false)) = lines.get(i)
            && is_table_delimiter(delimiter)
        {
            let header: Vec<MdText> = split_table_row(trimmed)
                .iter()
                .take(MAX_TABLE_COLUMNS)
                .map(|cell| b.inline(cell))
                .collect();
            i += 1;
            let mut rows = Vec::new();
            while let Some((row, false)) = lines.get(i) {
                let row = row.trim();
                if row.is_empty() || !row.contains('|') {
                    break;
                }
                if rows.len() < MAX_TABLE_ROWS {
                    let mut cells: Vec<MdText> = split_table_row(row)
                        .iter()
                        .take(header.len())
                        .map(|cell| b.inline(cell))
                        .collect();
                    cells.resize_with(header.len(), MdText::default);
                    rows.push(cells);
                }
                i += 1;
            }
            b.indents.clear();
            b.blocks.push(MdBlock::Table { header, rows });
            continue;
        }

        if let Some((number, body)) = parse_list_marker(trimmed) {
            b.flush();
            while b.indents.last().is_some_and(|last| *last > indent) {
                b.indents.pop();
            }
            if b.indents.last().is_none_or(|last| *last < indent) {
                b.indents.push(indent);
            }
            let (checked, body) = parse_task_marker(body);
            b.open = Open::Item {
                number,
                checked,
                depth: (b.indents.len() - 1).min(3) as u8,
            };
            b.buf.push(body.to_string());
            continue;
        }

        if b.buf.is_empty() && indent == 0 {
            b.indents.clear();
        }
        // A quote only continues on lines without `>` when the text simply wrapped.
        b.buf.push(trimmed.to_string());
    }
    b.flush();
    b.blocks.truncate(MAX_BLOCKS);
    b.blocks
}

/// Removes HTML comments and fence markers, tagging each remaining line as code or text.
fn visible_lines(raw: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let mut in_comment = false;
    let mut fence: Option<(char, usize)> = None;
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some((mark, len)) = fence {
            if fence_length(trimmed, mark) >= len && trimmed.chars().all(|c| c == mark) {
                fence = None;
                // Keeps two fences that touch from merging into one block.
                out.push((String::new(), false));
            } else {
                out.push((line.to_string(), true));
            }
            continue;
        }
        if !in_comment {
            let mark = if trimmed.starts_with("~~~") { '~' } else { '`' };
            let len = fence_length(trimmed, mark);
            if len >= 3 && !(mark == '`' && trimmed[len..].contains('`')) {
                fence = Some((mark, len));
                out.push((String::new(), false));
                continue;
            }
        }
        let was_blank = trimmed.is_empty();
        let visible = strip_html_comments_line(line, &mut in_comment);
        // A line that held nothing but a comment must not split the paragraph around it.
        if was_blank || !visible.trim().is_empty() {
            out.push((visible, false));
        }
    }
    out
}

fn fence_length(line: &str, mark: char) -> usize {
    line.chars().take_while(|c| *c == mark).count()
}

fn dedent(lines: &[(String, bool)]) -> String {
    let shared = lines
        .iter()
        .filter(|(l, _)| !l.trim().is_empty())
        .map(|(l, _)| l.len() - l.trim_start_matches(' ').len())
        .min()
        .unwrap_or(0);
    let text = lines
        .iter()
        .map(|(l, _)| l.get(shared..).unwrap_or("").replace('\t', "    "))
        .collect::<Vec<_>>()
        .join("\n");
    text.trim_matches('\n').trim_end().to_string()
}

fn indent_width(line: &str) -> usize {
    line.chars()
        .take_while(|c| c.is_whitespace())
        .map(|c| if c == '\t' { 4 } else { 1 })
        .sum()
}

fn is_rule(line: &str) -> bool {
    let compact: Vec<char> = line.chars().filter(|c| !c.is_whitespace()).collect();
    compact.len() >= 3
        && matches!(compact[0], '-' | '*' | '_')
        && compact.iter().all(|c| *c == compact[0])
}

fn parse_heading(line: &str) -> Option<(u8, &str)> {
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = line[hashes..].trim_start();
    if rest.is_empty() {
        return None;
    }
    Some((hashes as u8, rest.trim_end_matches('#').trim()))
}

/// `<h2 align="center">Title</h2>` and `<summary>Title</summary>` on a line of their own.
fn parse_html_heading(line: &str) -> Option<(u8, &str)> {
    let lower = line.to_ascii_lowercase();
    if lower.starts_with("<summary") {
        return Some((4, line));
    }
    let digit = lower.strip_prefix("<h")?.chars().next()?.to_digit(10)?;
    let closes_tag = lower[3..].starts_with(['>', ' ']);
    ((1..=6).contains(&digit) && closes_tag).then_some((digit as u8, line))
}

fn alert_label(line: &str) -> Option<&'static str> {
    match line.to_ascii_uppercase().as_str() {
        "[!NOTE]" => Some("Note"),
        "[!TIP]" => Some("Tip"),
        "[!IMPORTANT]" => Some("Important"),
        "[!WARNING]" => Some("Warning"),
        "[!CAUTION]" => Some("Caution"),
        _ => None,
    }
}

fn parse_list_marker(line: &str) -> Option<(Option<String>, &str)> {
    if let Some(rest) = line
        .strip_prefix("- ")
        .or_else(|| line.strip_prefix("* "))
        .or_else(|| line.strip_prefix("+ "))
        .or_else(|| line.strip_prefix("<li>"))
    {
        return Some((None, rest.trim()));
    }
    let digits = line.bytes().take_while(|b| b.is_ascii_digit()).count();
    if (1..=4).contains(&digits)
        && let Some(rest) = line[digits..]
            .strip_prefix(". ")
            .or_else(|| line[digits..].strip_prefix(") "))
    {
        return Some((Some(format!("{}.", &line[..digits])), rest.trim()));
    }
    None
}

fn parse_task_marker(body: &str) -> (Option<bool>, &str) {
    for (prefix, checked) in [("[ ] ", false), ("[x] ", true), ("[X] ", true)] {
        if let Some(rest) = body.strip_prefix(prefix) {
            return (Some(checked), rest.trim());
        }
    }
    (None, body)
}

fn is_table_delimiter(line: &str) -> bool {
    let line = line.trim();
    line.contains('|')
        && line.contains('-')
        && line
            .chars()
            .all(|c| matches!(c, '|' | '-' | ':') || c.is_whitespace())
}

fn split_table_row(line: &str) -> Vec<String> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let mut cells = vec![String::new()];
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                chars.next();
                cells.last_mut().unwrap().push('|');
            }
            '|' => cells.push(String::new()),
            _ => cells.last_mut().unwrap().push(c),
        }
    }
    // The closing pipe leaves an empty cell behind.
    if cells.len() > 1 && cells.last().is_some_and(|c| c.trim().is_empty()) && line.ends_with('|') {
        cells.pop();
    }
    cells.into_iter().map(|c| c.trim().to_string()).collect()
}

fn parse_link_reference(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix('[')?;
    let (label, rest) = rest.split_once("]:")?;
    if label.is_empty() || label.starts_with('^') {
        return None;
    }
    let url = rest.split_whitespace().next()?;
    let url = url.trim_start_matches('<').trim_end_matches('>');
    Some((label.to_lowercase(), url.to_string()))
}

fn collect_link_references(lines: &[(String, bool)]) -> BTreeMap<String, String> {
    lines
        .iter()
        .filter(|(_, is_code)| !is_code)
        .filter_map(|(line, _)| parse_link_reference(line.trim()))
        .collect()
}

/// Turns a README link into something a browser can open, or `None` when it leads nowhere useful.
fn resolve_link(url: &str, repo: &str) -> Option<String> {
    let url = url.trim();
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        return Some(url.to_string());
    }
    if url.is_empty() || url.starts_with('#') || url.starts_with("//") || url.contains(':') {
        return None;
    }
    let path = clean_relative_path(url)?;
    Some(format!("https://github.com/{repo}/blob/HEAD/{path}"))
}

/// Normalises `./docs/../img/a.png` and refuses paths that climb out of the repository.
fn clean_relative_path(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/").replace(' ', "%20"))
}

// ---- Inline text --------------------------------------------------------------------------------

#[derive(Default)]
struct InlineOut {
    text: String,
    spans: Vec<MdSpan>,
}

impl InlineOut {
    fn push(&mut self, c: char, style: MdStyle, link: Option<&String>) {
        // HTML and Markdown both treat any run of whitespace as one space.
        let c = if c.is_whitespace() { ' ' } else { c };
        if c == ' ' && (self.text.is_empty() || self.text.ends_with(' ')) {
            return;
        }
        let start = self.text.len();
        self.text.push(c);
        if style == MdStyle::default() && link.is_none() {
            return;
        }
        let end = self.text.len();
        if let Some(last) = self.spans.last_mut()
            && last.range.end == start
            && last.style == style
            && last.link.as_ref() == link
        {
            last.range.end = end;
        } else {
            self.spans.push(MdSpan {
                range: start..end,
                style,
                link: link.cloned(),
            });
        }
    }

    fn finish(mut self) -> MdText {
        let len = self.text.trim_end().len();
        self.text.truncate(len);
        for span in &mut self.spans {
            span.range.end = span.range.end.min(len);
        }
        self.spans.retain(|s| s.range.start < s.range.end);
        MdText {
            text: self.text,
            spans: self.spans,
        }
    }
}

struct Inline<'a> {
    repo: &'a str,
    refs: &'a BTreeMap<String, String>,
    out: InlineOut,
}

fn parse_inline(raw: &str, repo: &str, refs: &BTreeMap<String, String>) -> MdText {
    let chars: Vec<char> = raw.chars().collect();
    let mut inline = Inline {
        repo,
        refs,
        out: InlineOut::default(),
    };
    inline.run(&chars, MdStyle::default(), None, 0);
    inline.out.finish()
}

impl Inline<'_> {
    fn run(&mut self, chars: &[char], base: MdStyle, base_link: Option<&String>, depth: usize) {
        let mut style = base;
        let mut link = base_link.cloned();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            match c {
                '\\' if chars.get(i + 1).is_some_and(char::is_ascii_punctuation) => {
                    self.out.push(chars[i + 1], style, link.as_ref());
                    i += 2;
                    continue;
                }
                '`' => {
                    let ticks = run_length(chars, i, '`');
                    if let Some(end) = find_code_end(chars, i + ticks, ticks) {
                        let code = MdStyle {
                            code: true,
                            ..style
                        };
                        let body: String = chars[i + ticks..end].iter().collect();
                        for ch in body.trim().chars() {
                            self.out.push(ch, code, link.as_ref());
                        }
                        i = end + ticks;
                    } else {
                        for _ in 0..ticks {
                            self.out.push('`', style, link.as_ref());
                        }
                        i += ticks;
                    }
                    continue;
                }
                '!' if chars.get(i + 1) == Some(&'[') => {
                    if let Some(found) = parse_link(chars, i + 1, self.refs) {
                        i = found.end;
                        continue;
                    }
                }
                '[' if link.is_none() && depth < MAX_INLINE_DEPTH => {
                    if let Some(found) = parse_link(chars, i, self.refs) {
                        let target = resolve_link(&found.url, self.repo);
                        self.run(&chars[found.label], style, target.as_ref(), depth + 1);
                        i = found.end;
                        continue;
                    }
                }
                '<' => {
                    if let Some(len) = chars[i + 1..]
                        .iter()
                        .take(MAX_LOOKAHEAD)
                        .position(|c| *c == '>')
                    {
                        let interior: String = chars[i + 1..i + 1 + len].iter().collect();
                        let after = i + len + 2;
                        if interior.starts_with("https://") || interior.starts_with("http://") {
                            for ch in interior.chars() {
                                self.out.push(ch, style, Some(&interior));
                            }
                            i = after;
                            continue;
                        }
                        if is_known_html_tag(&interior) {
                            let (name, closing) = html_tag_name(&interior);
                            match name.as_str() {
                                "b" | "strong" => style.bold = !closing || base.bold,
                                "i" | "em" => style.italic = !closing || base.italic,
                                "code" | "kbd" | "samp" | "tt" => {
                                    style.code = !closing || base.code
                                }
                                "s" | "del" | "strike" => style.strike = !closing || base.strike,
                                "a" if closing => link = base_link.cloned(),
                                "a" => {
                                    link = html_attribute(&interior, "href")
                                        .and_then(|url| resolve_link(&url, self.repo))
                                }
                                "br" | "td" | "th" | "p" | "div" | "li" => {
                                    self.out.push(' ', style, link.as_ref())
                                }
                                _ => {}
                            }
                            i = after;
                            continue;
                        }
                    }
                }
                '&' => {
                    if let Some((decoded, len)) = decode_entity(&chars[i..]) {
                        self.out.push(decoded, style, link.as_ref());
                        i += len;
                        continue;
                    }
                }
                '*' | '_' | '~' if depth < MAX_INLINE_DEPTH => {
                    let run = run_length(chars, i, c);
                    let before = i.checked_sub(1).map(|p| chars[p]);
                    if let Some(end) = find_emphasis_end(chars, i, c, run, before) {
                        let mut inner = style;
                        match (c, run) {
                            ('~', _) => inner.strike = true,
                            (_, 1) => inner.italic = true,
                            (_, 2) => inner.bold = true,
                            _ => {
                                inner.bold = true;
                                inner.italic = true;
                            }
                        }
                        self.run(&chars[i + run..end], inner, link.as_ref(), depth + 1);
                        i = end + run;
                        continue;
                    }
                    for _ in 0..run {
                        self.out.push(c, style, link.as_ref());
                    }
                    i += run;
                    continue;
                }
                'h' if link.is_none()
                    && i.checked_sub(1).is_none_or(|p| !chars[p].is_alphanumeric()) =>
                {
                    if let Some(len) = bare_url_length(&chars[i..]) {
                        let url: String = chars[i..i + len].iter().collect();
                        for ch in url.chars() {
                            self.out.push(ch, style, Some(&url));
                        }
                        i += len;
                        continue;
                    }
                }
                _ => {}
            }
            self.out.push(c, style, link.as_ref());
            i += 1;
        }
    }
}

fn run_length(chars: &[char], from: usize, mark: char) -> usize {
    chars[from..].iter().take_while(|c| **c == mark).count()
}

fn find_code_end(chars: &[char], from: usize, ticks: usize) -> Option<usize> {
    let chars = &chars[..chars.len().min(from + MAX_LOOKAHEAD)];
    let mut i = from;
    while i < chars.len() {
        if chars[i] == '`' {
            let len = run_length(chars, i, '`');
            if len == ticks {
                return Some(i);
            }
            i += len;
        } else {
            i += 1;
        }
    }
    None
}

/// Finds the closing run for emphasis that opens at `start`, skipping over code spans.
fn find_emphasis_end(
    chars: &[char],
    start: usize,
    mark: char,
    run: usize,
    before: Option<char>,
) -> Option<usize> {
    if run > 3 || (mark == '~' && run != 2) {
        return None;
    }
    let chars = &chars[..chars.len().min(start + MAX_LOOKAHEAD)];
    let from = start + run;
    if chars.get(from).is_none_or(|c| c.is_whitespace()) {
        return None;
    }
    // `snake_case_name` is a word, not emphasis.
    if mark == '_' && before.is_some_and(char::is_alphanumeric) {
        return None;
    }
    let mut i = from;
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 2,
            '`' => {
                let ticks = run_length(chars, i, '`');
                i = find_code_end(chars, i + ticks, ticks).unwrap_or(i) + ticks;
            }
            c if c == mark => {
                let len = run_length(chars, i, mark);
                let after = chars.get(i + len);
                let closes = !chars[i - 1].is_whitespace()
                    && !(mark == '_' && after.is_some_and(|c| c.is_alphanumeric()));
                if closes && len == run {
                    return Some(i);
                }
                // `**bold *italic***`: the outer pair closes at the end of the longer run.
                if closes && len > run && len <= 3 {
                    return Some(i + len - run);
                }
                i += len;
            }
            _ => i += 1,
        }
    }
    None
}

struct FoundLink {
    label: Range<usize>,
    url: String,
    end: usize,
}

/// Reads `[label](url "title")`, `[label][ref]` or `[ref]` starting at an opening bracket.
fn parse_link(chars: &[char], open: usize, refs: &BTreeMap<String, String>) -> Option<FoundLink> {
    let close = matching_bracket(chars, open, '[', ']')?;
    let label = open + 1..close;
    if chars.get(close + 1) == Some(&'(') {
        let end = matching_bracket(chars, close + 1, '(', ')')?;
        let inside: String = chars[close + 2..end].iter().collect();
        let url = inside.split_whitespace().next().unwrap_or("");
        return Some(FoundLink {
            label,
            url: url.trim_matches(['<', '>']).to_string(),
            end: end + 1,
        });
    }
    let label_text: String = chars[label.clone()].iter().collect();
    if chars.get(close + 1) == Some(&'[')
        && let Some(ref_close) = matching_bracket(chars, close + 1, '[', ']')
    {
        let name: String = chars[close + 2..ref_close].iter().collect();
        let key = if name.is_empty() { &label_text } else { &name };
        return refs.get(&key.to_lowercase()).map(|url| FoundLink {
            label,
            url: url.clone(),
            end: ref_close + 1,
        });
    }
    refs.get(&label_text.to_lowercase()).map(|url| FoundLink {
        label,
        url: url.clone(),
        end: close + 1,
    })
}

fn matching_bracket(chars: &[char], open: usize, left: char, right: char) -> Option<usize> {
    let chars = &chars[..chars.len().min(open + MAX_LOOKAHEAD)];
    let mut depth = 0usize;
    let mut i = open;
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 1,
            c if c == left => depth += 1,
            c if c == right => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn bare_url_length(chars: &[char]) -> Option<usize> {
    let head: String = chars.iter().take(8).collect();
    let scheme = if head.starts_with("https://") {
        8
    } else if head.starts_with("http://") {
        7
    } else {
        return None;
    };
    let mut len = chars
        .iter()
        .take_while(|c| !c.is_whitespace() && !matches!(c, '<' | '>' | '"' | '`' | '|' | ')' | ']'))
        .count();
    while len > scheme
        && matches!(
            chars[len - 1],
            '.' | ',' | ';' | ':' | '!' | '?' | '*' | '\''
        )
    {
        len -= 1;
    }
    (len > scheme).then_some(len)
}

fn decode_entity(chars: &[char]) -> Option<(char, usize)> {
    let len = chars.iter().take(9).position(|c| *c == ';')?;
    let name: String = chars[1..len].iter().collect();
    let decoded = match name.as_str() {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "copy" => '©',
        "reg" => '®',
        "mdash" => '—',
        "ndash" => '–',
        "hellip" => '…',
        "rarr" => '→',
        "larr" => '←',
        "bull" => '•',
        "middot" => '·',
        _ => {
            let digits = name.strip_prefix('#')?;
            let code = match digits.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => digits.parse().ok()?,
            };
            char::from_u32(code).filter(|c| !c.is_control())?
        }
    };
    Some((decoded, len + 1))
}

fn html_tag_name(interior: &str) -> (String, bool) {
    let closing = interior.starts_with('/');
    let name = interior
        .trim_start_matches('/')
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase();
    (name, closing)
}

fn html_attribute(tag: &str, name: &str) -> Option<String> {
    // ASCII lowercasing keeps byte offsets identical to the original.
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find(name) {
        let at = from + found;
        from = at + name.len();
        let starts_word = tag[..at].ends_with(char::is_whitespace);
        let rest = tag[from..].trim_start();
        if !starts_word || !rest.starts_with('=') {
            continue;
        }
        let value = rest[1..].trim_start();
        return match value.chars().next()? {
            quote @ ('"' | '\'') => value[1..].split(quote).next().map(str::to_string),
            _ => value.split_whitespace().next().map(str::to_string),
        };
    }
    None
}

// ---- Screenshots --------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MdImage {
    pub url: String,
    pub caption: String,
}

/// Picks the pictures of a README that look like screenshots.
///
/// Only files served by GitHub are returned, so opening an app page never contacts a third-party
/// server. Badges, icons and vector files are skipped.
pub fn collect_screenshots(raw: &str, repo: &str) -> Vec<MdImage> {
    let lines = visible_lines(raw);
    let refs = collect_link_references(&lines);
    let text = lines
        .iter()
        .filter(|(_, is_code)| !is_code)
        .map(|(line, _)| line.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let chars: Vec<char> = text.chars().collect();

    let mut found: Vec<MdImage> = Vec::new();
    let mut i = 0;
    while i < chars.len() && found.len() < MAX_SCREENSHOTS {
        let mut candidate = None;
        if chars[i] == '`' {
            let ticks = run_length(&chars, i, '`');
            i = find_code_end(&chars, i + ticks, ticks).unwrap_or(i) + ticks;
            continue;
        } else if chars[i] == '!'
            && chars.get(i + 1) == Some(&'[')
            && let Some(link) = parse_link(&chars, i + 1, &refs)
        {
            let alt: String = chars[link.label].iter().collect();
            candidate = Some((link.url, alt, None));
            i = link.end;
        } else if chars[i] == '<'
            && let Some(len) = chars[i + 1..]
                .iter()
                .take(MAX_LOOKAHEAD)
                .position(|c| *c == '>')
        {
            let interior: String = chars[i + 1..i + 1 + len].iter().collect();
            if html_tag_name(&interior).0 == "img"
                && let Some(src) = html_attribute(&interior, "src")
            {
                let width = html_attribute(&interior, "width")
                    .and_then(|w| w.trim_end_matches("px").parse::<u32>().ok());
                let alt = html_attribute(&interior, "alt").unwrap_or_default();
                candidate = Some((src, alt, width));
                i += len + 2;
            } else {
                i += 1;
            }
        } else {
            i += 1;
        }

        if let Some((src, alt, width)) = candidate
            && width.is_none_or(|w| w > 200)
            && !looks_like_decoration(&src, &alt)
            && let Some(url) = resolve_image_url(&src, repo)
            && !found.iter().any(|f| f.url == url)
        {
            found.push(MdImage {
                url,
                caption: alt.split_whitespace().collect::<Vec<_>>().join(" "),
            });
        }
    }
    found
}

fn looks_like_decoration(src: &str, alt: &str) -> bool {
    let src = src.to_ascii_lowercase();
    let path = src.split(['?', '#']).next().unwrap_or(&src);
    let file = path.rsplit('/').next().unwrap_or(path);
    let alt = alt.to_ascii_lowercase();
    let words = |text: &str| -> Vec<String> {
        text.split(|c: char| !c.is_ascii_alphanumeric())
            .map(str::to_string)
            .collect()
    };
    let is_mark = |text: &str| {
        words(text)
            .iter()
            .any(|w| matches!(w.as_str(), "icon" | "logo" | "badge" | "favicon"))
    };
    file.ends_with(".svg")
        || file.ends_with(".ico")
        || path.contains("/actions/workflows/")
        || path.contains("/badge")
        || path.contains("/icons/")
        || is_mark(file)
        || is_mark(&alt)
}

fn resolve_image_url(src: &str, repo: &str) -> Option<String> {
    let src = src.trim();
    let lower = src.to_ascii_lowercase();
    if !lower.starts_with("https://") {
        if src.contains(':') || src.starts_with("//") || src.starts_with('#') {
            return None;
        }
        let path = clean_relative_path(src.split(['?', '#']).next()?)?;
        return Some(format!(
            "https://raw.githubusercontent.com/{repo}/HEAD/{path}"
        ));
    }
    let rest = &src["https://".len()..];
    let (host, path) = rest.split_once('/')?;
    let host = host.to_ascii_lowercase();
    if host == "github.com" {
        // `github.com/owner/name/blob/main/a.png` is a web page; the raw file lives elsewhere.
        let parts: Vec<&str> = path.splitn(4, '/').collect();
        if let [owner, name, kind, file] = parts[..]
            && matches!(kind, "blob" | "raw")
        {
            let file = file.split('?').next()?;
            return Some(format!(
                "https://raw.githubusercontent.com/{owner}/{name}/{file}"
            ));
        }
        return path
            .starts_with("user-attachments/assets/")
            .then(|| src.to_string());
    }
    (host.ends_with(".githubusercontent.com") && !host.contains('@') && !host.contains(':'))
        .then(|| src.to_string())
}

// ---- HTML ---------------------------------------------------------------------------------------

fn strip_html_comments_line(line: &str, in_comment: &mut bool) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while !rest.is_empty() {
        if *in_comment {
            if let Some(end) = rest.find("-->") {
                *in_comment = false;
                rest = &rest[end + 3..];
            } else {
                return out;
            }
        } else if let Some(start) = rest.find("<!--") {
            out.push_str(&rest[..start]);
            *in_comment = true;
            rest = &rest[start + 4..];
        } else {
            out.push_str(rest);
            break;
        }
    }
    out
}

fn is_known_html_tag(interior: &str) -> bool {
    const TAGS: &[&str] = &[
        "a",
        "abbr",
        "b",
        "blockquote",
        "br",
        "caption",
        "center",
        "code",
        "col",
        "colgroup",
        "dd",
        "del",
        "details",
        "div",
        "dl",
        "dt",
        "em",
        "figcaption",
        "figure",
        "font",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "head",
        "hr",
        "html",
        "i",
        "img",
        "ins",
        "kbd",
        "li",
        "main",
        "mark",
        "nav",
        "ol",
        "p",
        "picture",
        "pre",
        "q",
        "s",
        "samp",
        "section",
        "small",
        "source",
        "span",
        "strike",
        "strong",
        "sub",
        "summary",
        "sup",
        "table",
        "tbody",
        "td",
        "tfoot",
        "th",
        "thead",
        "tr",
        "tt",
        "u",
        "ul",
        "video",
        "wbr",
        "style",
        "script",
        "svg",
    ];
    // HTML tag names must appear immediately after `<` or `</` (rejecting `< b` comparisons).
    let (is_closing, after_slash) = match interior.strip_prefix('/') {
        Some(rest) => (true, rest),
        None => (false, interior),
    };
    if after_slash.contains('<') {
        return false;
    }
    let after_slash = after_slash.strip_suffix('/').unwrap_or(after_slash);
    let name_len = after_slash
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric())
        .count();
    if name_len == 0 {
        return false;
    }
    let name = &after_slash[..name_len];
    if !name.as_bytes()[0].is_ascii_alphabetic() {
        return false;
    }
    let remainder = &after_slash[name_len..];
    if !remainder.is_empty() && !remainder.starts_with(char::is_whitespace) {
        return false;
    }
    // Preserve single uppercase generic type placeholders such as `<A>`, `<B>`, `<P>`, `<S>`.
    if !is_closing
        && name_len == 1
        && remainder.trim().is_empty()
        && name.as_bytes()[0].is_ascii_uppercase()
        && !interior.trim_end().ends_with('/')
    {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    TAGS.contains(&lower.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPO: &str = "owner/app";

    fn parse(md: &str) -> Vec<MdBlock> {
        parse_markdown_blocks(md, REPO)
    }

    fn plain(block: &MdBlock) -> &str {
        match block {
            MdBlock::Heading { text, .. }
            | MdBlock::Paragraph(text)
            | MdBlock::ListItem { text, .. }
            | MdBlock::Blockquote(text) => &text.text,
            MdBlock::CodeBlock(code) => code,
            MdBlock::Table { .. } => "<table>",
        }
    }

    fn only_text(md: &str) -> MdText {
        match parse(md).as_slice() {
            [MdBlock::Paragraph(text)] => text.clone(),
            other => panic!("expected one paragraph, got {other:?}"),
        }
    }

    fn styled(text: &MdText) -> Vec<(&str, MdStyle, Option<&str>)> {
        text.spans
            .iter()
            .map(|s| (&text.text[s.range.clone()], s.style, s.link.as_deref()))
            .collect()
    }

    const BOLD: MdStyle = MdStyle {
        bold: true,
        italic: false,
        code: false,
        strike: false,
    };
    const CODE: MdStyle = MdStyle {
        bold: false,
        italic: false,
        code: true,
        strike: false,
    };

    #[test]
    fn parses_blocks_and_strips_badges() {
        let md = r#"
# Shelf

[![Build](https://img.shields.io/badge/build-passing-green)](https://example.com)

Fast **native** [launcher](https://example.com) for Windows.

> Important callout note.

## Features
- Portable `zip` extraction
- Clean layout

```powershell
cargo test
```
"#;
        let blocks = parse(md);
        assert!(matches!(&blocks[0], MdBlock::Heading { level: 1, text } if text.text == "Shelf"));
        let MdBlock::Paragraph(intro) = &blocks[1] else {
            panic!("expected the intro, got {:?}", blocks[1]);
        };
        assert_eq!(intro.text, "Fast native launcher for Windows.");
        assert_eq!(
            styled(intro),
            vec![
                ("native", BOLD, None),
                ("launcher", MdStyle::default(), Some("https://example.com")),
            ]
        );
        assert!(
            matches!(&blocks[2], MdBlock::Blockquote(q) if q.text == "Important callout note.")
        );
        assert!(matches!(&blocks[3], MdBlock::Heading { level: 2, .. }));
        assert_eq!(plain(&blocks[4]), "Portable zip extraction");
        assert_eq!(plain(&blocks[6]), "cargo test");
        assert_eq!(blocks.len(), 7);
    }

    #[test]
    fn keeps_placeholders_and_generics_and_drops_comments() {
        let md = r#"
Hello <!-- inline hidden --> world <!-- second --> ok

<!--
multi-line comment
still hidden
-->

if a < b then keep going
Check if a < b && c > d works.
Usage: shelf.exe --data-dir <path> --wait-pid <pid>
Types: Vec<String>, Result<T, E>, Option<S>, Pair<A, B>

<p align="center">Centered intro with <a href="https://example.com">link</a><br/>done</p>
<div align="center">
  <img src="https://example.com/banner.png"/>
</div>

```html
<!-- keep comment inside code fence -->
```
"#;
        let blocks = parse(md);
        let texts: Vec<&str> = blocks.iter().map(plain).collect();
        assert_eq!(texts[0], "Hello world ok");
        assert!(texts[1].contains("if a < b then keep going"));
        assert!(texts[1].contains("if a < b && c > d works."));
        assert!(texts[1].contains("shelf.exe --data-dir <path> --wait-pid <pid>"));
        assert!(texts[1].contains("Vec<String>, Result<T, E>, Option<S>, Pair<A, B>"));
        assert_eq!(texts[2], "Centered intro with link done");
        assert_eq!(texts[3], "<!-- keep comment inside code fence -->");
        assert_eq!(texts.len(), 4);
    }

    #[test]
    fn reads_tables_with_inline_styles_and_missing_cells() {
        let md = "| Path | What |\n|:---|---:|\n| `src/a.rs` | Reads **all** a\\|b |\n| lonely |\n\nAfter";
        let blocks = parse(md);
        let MdBlock::Table { header, rows } = &blocks[0] else {
            panic!("expected a table, got {:?}", blocks[0]);
        };
        assert_eq!(header.len(), 2);
        assert_eq!(rows[0][0].text, "src/a.rs");
        assert_eq!(styled(&rows[0][0]), vec![("src/a.rs", CODE, None)]);
        assert_eq!(rows[0][1].text, "Reads all a|b");
        assert_eq!(rows[1].len(), 2);
        assert!(rows[1][1].is_empty());
        assert_eq!(plain(&blocks[1]), "After");
    }

    #[test]
    fn lists_keep_numbers_nesting_tasks_and_wrapped_lines() {
        let md = "1. First\n   wrapped line\n2. Second\n   - Child\n     - Grandchild\n3. Third\n- [x] Done\n- [ ] Open";
        let items: Vec<(Option<String>, u8, Option<bool>, String)> = parse(md)
            .into_iter()
            .map(|b| match b {
                MdBlock::ListItem {
                    number,
                    checked,
                    depth,
                    text,
                } => (number, depth, checked, text.text),
                other => panic!("expected list items, got {other:?}"),
            })
            .collect();
        let n = |s: &str| Some(s.to_string());
        assert_eq!(
            items,
            vec![
                (n("1."), 0, None, "First wrapped line".into()),
                (n("2."), 0, None, "Second".into()),
                (None, 1, None, "Child".into()),
                (None, 2, None, "Grandchild".into()),
                (n("3."), 0, None, "Third".into()),
                (None, 0, Some(true), "Done".into()),
                (None, 0, Some(false), "Open".into()),
            ]
        );
    }

    #[test]
    fn emphasis_follows_words_and_leaves_plain_symbols_alone() {
        assert_eq!(only_text("Use snake_case_name and 2 * 3 * 4").spans, vec![]);
        assert_eq!(
            only_text("Use snake_case_name and 2 * 3 * 4").text,
            "Use snake_case_name and 2 * 3 * 4"
        );
        let nested = only_text("**bold `code` end** and *soft* ~~gone~~");
        assert_eq!(nested.text, "bold code end and soft gone");
        assert_eq!(nested.spans.len(), 5);
        assert!(nested.spans[1].style.bold && nested.spans[1].style.code);
        assert!(nested.spans[3].style.italic);
        assert!(nested.spans[4].style.strike);
        assert_eq!(only_text("**unclosed").text, "**unclosed");
        assert_eq!(
            only_text(r"\*literal\* &amp; &#39;x&#39;").text,
            "*literal* & 'x'"
        );
        // `; filament used [g]` stays text because `[g]` is not a known reference.
        assert_eq!(only_text("Weight [g] or [mm]").text, "Weight [g] or [mm]");
    }

    #[test]
    fn links_resolve_against_the_repository() {
        let md = "[Docs](docs/guide.md) [Top](#top) [Mail](mailto:a@b.c) [Ref][site] https://x.dev/a.\n\n[site]: https://example.com/ref";
        let text = only_text(md);
        assert_eq!(text.text, "Docs Top Mail Ref https://x.dev/a.");
        let links: Vec<_> = styled(&text).into_iter().map(|(t, _, l)| (t, l)).collect();
        assert_eq!(
            links,
            vec![
                (
                    "Docs",
                    Some("https://github.com/owner/app/blob/HEAD/docs/guide.md")
                ),
                ("Ref", Some("https://example.com/ref")),
                ("https://x.dev/a", Some("https://x.dev/a")),
            ]
        );
    }

    #[test]
    fn spans_stay_inside_the_text_for_awkward_input() {
        for md in [
            "**",
            "***",
            "*a **b* c**",
            "[](",
            "[a](b",
            "![",
            "`",
            "``a`",
            "<",
            "<a href=>x</a>",
            "&#x110000; &#0;",
            "**é** — `日本` 🎉 [*ü*](x)",
            "a\\",
            "__a_b__c__",
            "[[a]](b)",
            "~~a",
            "***a** b*",
            "| a |\n|---|",
            "> \n>",
            "1. ",
            "* ",
        ] {
            for block in parse(md) {
                let texts: Vec<MdText> = match block {
                    MdBlock::Table { header, rows } => header
                        .into_iter()
                        .chain(rows.into_iter().flatten())
                        .collect(),
                    MdBlock::CodeBlock(_) => vec![],
                    MdBlock::Heading { text, .. }
                    | MdBlock::Paragraph(text)
                    | MdBlock::ListItem { text, .. }
                    | MdBlock::Blockquote(text) => vec![text],
                };
                for text in texts {
                    let mut last = 0;
                    for span in &text.spans {
                        assert!(span.range.start >= last && span.range.start < span.range.end);
                        assert!(text.text.get(span.range.clone()).is_some(), "{md:?}");
                        last = span.range.end;
                    }
                }
            }
        }
    }

    #[test]
    fn hostile_input_finishes_quickly() {
        let started = std::time::Instant::now();
        for mark in ["[", "<", "`a``", "**a", "![", "_a "] {
            let md = mark.repeat(64 * 1024 / mark.len());
            parse(&md);
            collect_screenshots(&md, REPO);
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(20));
    }

    #[test]
    fn long_documents_stop_at_the_limit() {
        let md = "- item\n".repeat(MAX_BLOCKS + 50);
        assert_eq!(parse(&md).len(), MAX_BLOCKS);
    }

    #[test]
    fn screenshots_come_from_github_only_and_skip_decoration() {
        let md = r#"
<img src="docs/icon.png" width="96" alt="App icon">
![CI](https://github.com/owner/app/actions/workflows/ci.yml/badge.svg)
![stars](https://img.shields.io/github/stars/owner/app)
![Dark mode](docs/screenshots/dark.png)
![Dark again](./docs/screenshots/dark.png)
<img width="1200" alt="Main window"
  src="https://github.com/user-attachments/assets/1234-abcd">
![Blob](https://github.com/owner/app/blob/main/img/list.png?raw=true)
![Tracker](https://evil.example/pixel.png)
![Escape](../../etc/passwd.png)
`![not an image](docs/code.png)`
```
![in code](docs/code2.png)
```
"#;
        let shots = collect_screenshots(md, REPO);
        let urls: Vec<&str> = shots.iter().map(|s| s.url.as_str()).collect();
        assert_eq!(
            urls,
            vec![
                "https://raw.githubusercontent.com/owner/app/HEAD/docs/screenshots/dark.png",
                "https://github.com/user-attachments/assets/1234-abcd",
                "https://raw.githubusercontent.com/owner/app/main/img/list.png",
            ]
        );
        assert_eq!(shots[0].caption, "Dark mode");
        assert_eq!(shots[1].caption, "Main window");
    }
}
