//! Lightweight syntax highlighting for the file viewer and Markdown code
//! blocks. It is a small single-pass tokenizer over a handful of common
//! language families rather than a full parser: enough to make source files
//! readable without adding a heavy dependency.

use crate::theme::{Palette, ThemeMode};
use egui::FontId;
use egui::text::{LayoutJob, TextFormat};
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    Plain,
    Rust,
    Python,
    Script,
    CLike,
    Shell,
    Data,
    Markup,
    Sql,
}

/// Guess the highlighting family from a file path or language name.
pub fn family_for(path: &str) -> &'static str {
    match language_from_path(path) {
        "rust" => "rust",
        "python" => "python",
        "javascript" | "typescript" | "go" | "java" | "kotlin" | "c" | "cpp" | "csharp" | "php"
        | "swift" | "zig" | "css" | "scss" => "clike",
        "shell" => "shell",
        "json" | "yaml" | "toml" | "ini" | "xml" => "data",
        "html" => "markup",
        "sql" => "sql",
        "ruby" | "lua" | "perl" => "script",
        _ => "plain",
    }
}

/// Lower-case language identifier from a file path (empty if unknown).
pub fn language_from_path(path: &str) -> &'static str {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    if name == "dockerfile" || name == "containerfile" {
        return "shell";
    }
    if name == "makefile" || name == "gnumakefile" {
        return "shell";
    }
    if name == "cargo.lock" || name == "package-lock.json" {
        return "json";
    }
    let extension = name.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("");
    match extension {
        "rs" => "rust",
        "py" | "pyi" | "pyw" => "python",
        "js" | "mjs" | "cjs" | "jsx" => "javascript",
        "ts" | "tsx" | "mts" | "cts" => "typescript",
        "go" => "go",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => "cpp",
        "cs" => "csharp",
        "swift" => "swift",
        "zig" => "zig",
        "php" => "php",
        "css" => "css",
        "scss" => "scss",
        "sh" | "bash" | "zsh" | "fish" | "ksh" => "shell",
        "json" | "jsonc" => "json",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "ini" | "cfg" | "conf" => "ini",
        "xml" | "svg" | "xsl" => "xml",
        "html" | "htm" | "xhtml" => "html",
        "sql" => "sql",
        "rb" => "ruby",
        "lua" => "lua",
        "pl" | "pm" => "perl",
        "md" | "markdown" => "markdown",
        _ => "plain",
    }
}

/// Map a fenced code block info string (```rust, ```js, ...) to a language.
pub fn language_from_info(info: &str) -> &'static str {
    let token = info
        .split(|ch: char| ch.is_whitespace() || ch == ',' || ch == '{')
        .next()
        .unwrap_or("")
        .trim_start_matches('.')
        .to_ascii_lowercase();
    match token.as_str() {
        "rs" | "rust" => "rust",
        "py" | "python" | "python3" => "python",
        "js" | "javascript" | "node" => "javascript",
        "ts" | "typescript" => "typescript",
        "sh" | "bash" | "zsh" | "shell" | "console" => "shell",
        "c" | "cpp" | "c++" | "cc" | "h" | "hpp" => "clike",
        "json" | "jsonc" => "json",
        "yml" | "yaml" => "yaml",
        "toml" => "toml",
        "html" | "xml" | "svg" => "markup",
        "md" | "markdown" => "markdown",
        "go" | "golang" => "go",
        "java" | "kotlin" | "kt" | "csharp" | "cs" | "php" | "swift" | "zig" => "clike",
        "sql" => "sql",
        "rb" | "ruby" | "lua" | "perl" => "script",
        _ => "plain",
    }
}

fn family(lang: &str) -> Family {
    match lang {
        "rust" => Family::Rust,
        "python" => Family::Python,
        "javascript" | "typescript" | "go" | "java" | "kotlin" | "c" | "cpp" | "csharp" | "php"
        | "swift" | "zig" | "clike" | "css" | "scss" => Family::CLike,
        "shell" => Family::Shell,
        "json" | "yaml" | "toml" | "ini" | "xml" => Family::Data,
        "html" | "markup" => Family::Markup,
        "sql" => Family::Sql,
        "ruby" | "lua" | "perl" | "script" => Family::Script,
        _ => Family::Plain,
    }
}

fn keywords(family: Family) -> &'static [&'static str] {
    match family {
        Family::Rust => &[
            "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
            "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod",
            "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super",
            "trait", "true", "type", "unsafe", "use", "where", "while",
        ],
        Family::Python => &[
            "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del",
            "elif", "else", "except", "False", "finally", "for", "from", "global", "if", "import",
            "in", "is", "lambda", "None", "nonlocal", "not", "or", "pass", "raise", "return",
            "True", "try", "while", "with", "yield",
        ],
        Family::CLike => &[
            "abstract",
            "as",
            "async",
            "await",
            "auto",
            "bool",
            "break",
            "case",
            "catch",
            "char",
            "class",
            "const",
            "continue",
            "default",
            "do",
            "double",
            "else",
            "enum",
            "export",
            "extends",
            "extern",
            "false",
            "final",
            "float",
            "fn",
            "for",
            "func",
            "function",
            "go",
            "if",
            "implements",
            "import",
            "in",
            "int",
            "interface",
            "let",
            "long",
            "match",
            "namespace",
            "new",
            "nil",
            "null",
            "package",
            "private",
            "protected",
            "pub",
            "public",
            "return",
            "self",
            "short",
            "static",
            "struct",
            "switch",
            "this",
            "throw",
            "trait",
            "true",
            "try",
            "type",
            "typedef",
            "typename",
            "typeof",
            "union",
            "unsafe",
            "use",
            "using",
            "var",
            "virtual",
            "void",
            "volatile",
            "while",
        ],
        Family::Shell => &[
            "case", "do", "done", "elif", "else", "esac", "export", "fi", "for", "function", "if",
            "in", "local", "readonly", "return", "select", "set", "then", "until", "unset",
            "while", "echo", "cd", "source",
        ],
        Family::Data => &["true", "false", "null", "yes", "no", "on", "off"],
        Family::Markup => &[],
        Family::Sql => &[
            "and", "as", "asc", "by", "create", "delete", "desc", "distinct", "drop", "from",
            "group", "having", "index", "insert", "into", "join", "left", "limit", "not", "null",
            "on", "or", "order", "primary", "select", "set", "table", "update", "values", "where",
        ],
        Family::Script => &[
            "and", "begin", "break", "class", "def", "do", "else", "elsif", "end", "ensure",
            "false", "for", "function", "if", "in", "local", "module", "nil", "not", "or",
            "require", "rescue", "return", "self", "then", "true", "unless", "until", "when",
            "while", "yield",
        ],
        Family::Plain => &[],
    }
}

fn line_comment(family: Family) -> Option<&'static str> {
    match family {
        Family::Rust | Family::CLike => Some("//"),
        Family::Python | Family::Shell | Family::Script => Some("#"),
        Family::Sql => Some("--"),
        Family::Data | Family::Markup | Family::Plain => None,
    }
}

fn keyword_color(p: &Palette, family: Family, word: &str) -> Option<egui::Color32> {
    if keywords(family).contains(&word) {
        return Some(p.brand_strong);
    }
    match family {
        Family::Rust | Family::CLike
            if word.chars().next().is_some_and(char::is_uppercase)
                && word.chars().any(char::is_lowercase) =>
        {
            Some(p.gold)
        }
        Family::Data if word == "true" || word == "false" || word == "null" => Some(p.brand_strong),
        _ => None,
    }
}

fn push_token(job: &mut LayoutJob, text: &str, color: egui::Color32, size: f32, italic: bool) {
    if text.is_empty() {
        return;
    }
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: FontId::monospace(size),
            color,
            italics: italic,
            line_height: Some(size * 1.5),
            ..Default::default()
        },
    );
}

/// Highlight a single line of source code (no newline appended).
pub fn highlight_line(p: &Palette, line: &str, lang: &str, size: f32) -> LayoutJob {
    let family = family(lang);
    let mut job = LayoutJob::default();
    if line.is_empty() {
        push_token(&mut job, " ", p.text, size, false);
        return job;
    }
    if family == Family::Plain {
        push_token(&mut job, line, p.text, size, false);
        return job;
    }
    let bytes = line.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        // Whitespace
        if bytes[index].is_ascii_whitespace() {
            let start = index;
            while index < bytes.len() && bytes[index].is_ascii_whitespace() {
                index += 1;
            }
            push_token(&mut job, &line[start..index], p.text, size, false);
            continue;
        }
        // Line comments
        if let Some(marker) = line_comment(family)
            && line[index..].starts_with(marker)
        {
            push_token(&mut job, &line[index..], p.muted, size, true);
            break;
        }
        // Block comments (same-line portion)
        if line[index..].starts_with("/*")
            && matches!(family, Family::Rust | Family::CLike | Family::Script)
        {
            let end = line[index + 2..]
                .find("*/")
                .map(|offset| index + 2 + offset + 2)
                .unwrap_or(bytes.len());
            push_token(&mut job, &line[index..end], p.muted, size, true);
            index = end;
            continue;
        }
        // Strings
        let quote = bytes[index] as char;
        if quote == '"'
            || quote == '\''
            || (quote == '`' && family != Family::Rust && family != Family::Markup)
        {
            let start = index;
            index += 1;
            while index < bytes.len() {
                let ch = bytes[index] as char;
                if ch == '\\' && family != Family::Data {
                    index = (index + 2).min(bytes.len());
                    continue;
                }
                index += 1;
                if ch == quote {
                    break;
                }
            }
            push_token(&mut job, &line[start..index], p.success, size, false);
            continue;
        }
        // Numbers
        if bytes[index].is_ascii_digit() && (index == 0 || !is_ident_char(bytes[index - 1] as char))
        {
            let start = index;
            while index < bytes.len()
                && (bytes[index].is_ascii_alphanumeric()
                    || matches!(bytes[index], b'_' | b'.' | b'x' | b'X'))
            {
                index += 1;
            }
            push_token(&mut job, &line[start..index], p.warning, size, false);
            continue;
        }
        // Identifiers / keywords
        let ch = bytes[index] as char;
        if ch.is_ascii_alphabetic() || ch == '_' || ch == '$' {
            let start = index;
            while index < bytes.len() && is_ident_char(bytes[index] as char) {
                index += 1;
            }
            let word = &line[start..index];
            let color = keyword_color(p, family, word).unwrap_or(p.text);
            push_token(&mut job, word, color, size, false);
            continue;
        }
        // Markup tags / attributes: highlight tag name and attribute names.
        if family == Family::Markup && ch == '<' {
            let end = line[index..]
                .find('>')
                .map(|offset| index + offset + 1)
                .unwrap_or(bytes.len());
            push_token(&mut job, &line[index..end], p.brand_strong, size, false);
            index = end;
            continue;
        }
        // Everything else (punctuation).
        let start = index;
        index += 1;
        while index < bytes.len() {
            let next = bytes[index] as char;
            if next.is_ascii_alphanumeric()
                || next.is_whitespace()
                || next == '_'
                || next == '"'
                || next == '\''
                || next == '<'
            {
                break;
            }
            index += 1;
        }
        push_token(&mut job, &line[start..index], p.muted, size, false);
    }
    job
}

fn is_ident_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

/// Highlight a multi-line code block into a single layout job.
pub fn highlight_code(p: &Palette, code: &str, lang: &str, size: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (index, line) in code.lines().enumerate() {
        if index > 0 {
            job.append(
                "\n",
                0.0,
                TextFormat {
                    font_id: FontId::monospace(size),
                    color: p.text,
                    line_height: Some(size * 1.5),
                    ..Default::default()
                },
            );
        }
        let line_job = highlight_line(p, line, lang, size);
        for section in line_job.sections {
            let text = line
                .get(section.byte_range.start.0..section.byte_range.end.0)
                .unwrap_or("");
            job.append(text, 0.0, section.format);
        }
    }
    if job.sections.is_empty() {
        push_token(&mut job, " ", p.text, size, false);
    }
    job
}

/// Bounded FIFO cache of highlighted lines and code blocks. Highlighting is
/// pure, so results are keyed by theme, language, text and font size.
pub struct HighlightCache {
    entries: HashMap<u64, LayoutJob>,
    order: VecDeque<u64>,
    max_entries: usize,
}

impl Default for HighlightCache {
    fn default() -> Self {
        Self::new(512)
    }
}

impl HighlightCache {
    pub fn new(max_entries: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            max_entries: max_entries.max(1),
        }
    }

    fn key(prefix: u8, theme: ThemeMode, lang: &str, text: &str, size: f32) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        prefix.hash(&mut hasher);
        (theme as u8).hash(&mut hasher);
        lang.hash(&mut hasher);
        size.to_bits().hash(&mut hasher);
        text.hash(&mut hasher);
        hasher.finish()
    }

    fn insert(&mut self, key: u64, job: LayoutJob) -> LayoutJob {
        if let Some(existing) = self.entries.get_mut(&key) {
            *existing = job.clone();
            return job;
        }
        while self.entries.len() >= self.max_entries {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.entries.remove(&oldest);
        }
        self.entries.insert(key, job.clone());
        self.order.push_back(key);
        job
    }

    /// Highlight and cache a single source line.
    pub fn line(
        &mut self,
        p: &Palette,
        theme: ThemeMode,
        lang: &str,
        line: &str,
        size: f32,
    ) -> LayoutJob {
        let key = Self::key(0, theme, lang, line, size);
        if let Some(job) = self.entries.get(&key) {
            return job.clone();
        }
        let job = highlight_line(p, line, lang, size);
        self.insert(key, job)
    }

    /// Highlight and cache a multi-line code block.
    pub fn code(
        &mut self,
        p: &Palette,
        theme: ThemeMode,
        lang: &str,
        code: &str,
        size: f32,
    ) -> LayoutJob {
        let key = Self::key(1, theme, lang, code, size);
        if let Some(job) = self.entries.get(&key) {
            return job.clone();
        }
        let job = highlight_code(p, code, lang, size);
        self.insert(key, job)
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeMode;

    #[test]
    fn detects_languages_from_paths_and_fences() {
        assert_eq!(language_from_path("src/main.rs"), "rust");
        assert_eq!(language_from_path("Dockerfile"), "shell");
        assert_eq!(language_from_path("README.md"), "markdown");
        assert_eq!(language_from_info("rust,ignore"), "rust");
        assert_eq!(language_from_info("ts title=example"), "typescript");
        assert_eq!(language_from_info(""), "plain");
    }

    #[test]
    fn highlights_rust_tokens_with_palette_colors() {
        let p = Palette::for_mode(ThemeMode::Dark);
        let job = highlight_line(&p, "let x = \"hi\"; // note", "rust", 12.0);
        let colors: Vec<_> = job.sections.iter().map(|s| s.format.color).collect();
        assert!(colors.contains(&p.brand_strong));
        assert!(colors.contains(&p.success));
        assert!(colors.contains(&p.muted));
    }

    #[test]
    fn cache_is_bounded_and_returns_equivalent_jobs() {
        let p = Palette::for_mode(ThemeMode::Dark);
        let mut cache = HighlightCache::new(2);
        let first = cache.line(&p, ThemeMode::Dark, "rust", "let a = 1;", 12.0);
        let _ = cache.line(&p, ThemeMode::Dark, "rust", "let b = 2;", 12.0);
        let _ = cache.line(&p, ThemeMode::Dark, "rust", "let c = 3;", 12.0);
        assert_eq!(cache.len(), 2);
        let again = cache.line(&p, ThemeMode::Dark, "rust", "let c = 3;", 12.0);
        assert_eq!(again.text, "let c = 3;");
        let _ = first;
        let block = cache.code(&p, ThemeMode::Dark, "rust", "fn a() {}\nfn b() {}", 13.0);
        assert!(block.text.contains("fn a"));
    }

    #[test]
    fn highlight_code_spans_lines() {
        let p = Palette::for_mode(ThemeMode::Light);
        let job = highlight_code(&p, "fn main() {\n    println!(\"hi\");\n}", "rust", 13.0);
        let text: String = job
            .sections
            .iter()
            .map(|s| {
                job.text
                    .get(s.byte_range.start.0..s.byte_range.end.0)
                    .unwrap_or("")
            })
            .collect();
        assert!(text.contains('\n'));
        assert!(text.contains("fn"));
    }
}
