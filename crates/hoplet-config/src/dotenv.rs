//! Shared quote-aware `.env` parser and formatter used across Hoplet CLI and Hoplet Desktop.
//!
//! Handles:
//! - Blank lines and `#` comment lines
//! - Optional `export ` / `export\t` prefix
//! - Double-quoted values (`"..."`) with multiline support, `\n`/`\r`/`\t`/`\"`/`\\` escapes,
//!   and trailing `# ...` comments outside the closing quote
//! - Single-quoted values (`'...'`) with multiline support (literal content) and trailing `# ...` comments
//! - Unquoted values with trailing whitespace-preceded `# ...` comments
//! - Duplicate keys keeping the last occurrence (sorted by key)

use std::collections::BTreeMap;
use std::fmt;

/// Error returned by strict `.env` parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DotenvError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for DotenvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for DotenvError {}

/// Matches `hoplet-server`'s env key validation: `[A-Za-z_][A-Za-z0-9_]*`, max 128 chars.
pub fn is_valid_env_key(key: &str) -> bool {
    if key.is_empty() || key.len() > 128 {
        return false;
    }
    let mut chars = key.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Strictly parses `.env` text, returning an error with 1-based line number on
/// malformed lines, invalid keys, or unterminated quoted values.
pub fn parse_dotenv_strict(text: &str) -> Result<Vec<(String, String)>, DotenvError> {
    let (entries, err) = parse_dotenv_impl(text, true);
    if let Some(e) = err {
        return Err(e);
    }
    Ok(entries)
}

/// Leniently parses `.env` text, skipping malformed lines and returning
/// `(entries, skipped_lines)` for interactive preview/diff flows.
pub fn parse_dotenv_lenient(text: &str) -> (Vec<(String, String)>, usize) {
    let (entries, skipped) = parse_dotenv_lenient_impl(text);
    (entries, skipped)
}

fn parse_dotenv_lenient_impl(text: &str) -> (Vec<(String, String)>, usize) {
    let mut parser = Parser::new(text);
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    let mut skipped = 0usize;

    while !parser.is_eof() {
        parser.skip_blank_and_comments();
        if parser.is_eof() {
            break;
        }
        match parser.parse_entry() {
            Ok((k, v)) => {
                if is_valid_env_key(&k) {
                    map.insert(k, v);
                } else {
                    skipped += 1;
                }
            }
            Err(_) => {
                skipped += 1;
                parser.skip_to_next_line();
            }
        }
    }
    (map.into_iter().collect(), skipped)
}

fn parse_dotenv_impl(text: &str, strict: bool) -> (Vec<(String, String)>, Option<DotenvError>) {
    let mut parser = Parser::new(text);
    let mut map: BTreeMap<String, String> = BTreeMap::new();

    while !parser.is_eof() {
        parser.skip_blank_and_comments();
        if parser.is_eof() {
            break;
        }
        let start_line = parser.line;
        match parser.parse_entry() {
            Ok((k, v)) => {
                if k.is_empty() {
                    if strict {
                        return (
                            Vec::new(),
                            Some(DotenvError {
                                line: start_line,
                                message: "empty variable name".into(),
                            }),
                        );
                    }
                    continue;
                }
                map.insert(k, v);
            }
            Err(err) => {
                if strict {
                    return (Vec::new(), Some(err));
                }
                parser.skip_to_next_line();
            }
        }
    }
    (map.into_iter().collect(), None)
}

struct Parser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    line: usize,
}

impl<'a> Parser<'a> {
    fn new(src: &'a str) -> Self {
        // Strip UTF-8 BOM if present.
        let src = src.strip_prefix('\u{feff}').unwrap_or(src);
        Self {
            src,
            bytes: src.as_bytes(),
            pos: 0,
            line: 1,
        }
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn advance_byte(&mut self) -> Option<u8> {
        let b = self.bytes.get(self.pos).copied()?;
        self.pos += 1;
        if b == b'\n' {
            self.line += 1;
        }
        Some(b)
    }

    fn skip_hws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.pos += 1;
        }
    }

    fn skip_to_next_line(&mut self) {
        while let Some(b) = self.advance_byte() {
            if b == b'\n' {
                break;
            }
        }
    }

    fn skip_blank_and_comments(&mut self) {
        loop {
            self.skip_hws();
            match self.peek() {
                None => break,
                Some(b'\r') => {
                    self.pos += 1;
                    if self.peek() == Some(b'\n') {
                        self.advance_byte();
                    }
                }
                Some(b'\n') => {
                    self.advance_byte();
                }
                Some(b'#') => {
                    self.skip_to_next_line();
                }
                Some(_) => break,
            }
        }
    }

    fn parse_entry(&mut self) -> Result<(String, String), DotenvError> {
        let entry_line = self.line;
        self.skip_hws();

        // Optional `export ` / `export\t` prefix.
        let rest = self.rest();
        if let Some(after_export) = rest.strip_prefix("export")
            && after_export
                .as_bytes()
                .first()
                .is_some_and(|b| matches!(b, b' ' | b'\t'))
        {
            self.pos += "export".len();
            self.skip_hws();
        }

        // Read key up to `=` or end of line.
        let key_start = self.pos;
        let mut eq_pos = None;
        while let Some(b) = self.peek() {
            if b == b'=' {
                eq_pos = Some(self.pos);
                break;
            }
            if b == b'\n' || b == b'\r' {
                break;
            }
            self.pos += 1;
        }

        let Some(eq_idx) = eq_pos else {
            return Err(DotenvError {
                line: entry_line,
                message: "expected KEY=VALUE".into(),
            });
        };

        let key = self.src[key_start..eq_idx].trim().to_string();
        self.pos = eq_idx + 1; // consume '='

        if key.is_empty() {
            self.skip_to_next_line();
            return Err(DotenvError {
                line: entry_line,
                message: "empty variable name".into(),
            });
        }

        self.skip_hws();
        let val = match self.peek() {
            Some(b'"') => self.parse_double_quoted(entry_line)?,
            Some(b'\'') => self.parse_single_quoted(entry_line)?,
            _ => self.parse_unquoted(),
        };

        Ok((key, val))
    }

    fn parse_double_quoted(&mut self, start_line: usize) -> Result<String, DotenvError> {
        self.pos += 1; // opening '"'
        let mut out = String::new();
        let mut closed = false;

        while !self.is_eof() {
            let ch = self.rest().chars().next().unwrap();
            let ch_len = ch.len_utf8();
            if ch == '\\' {
                self.pos += ch_len;
                if self.is_eof() {
                    out.push('\\');
                    break;
                }
                let next = self.rest().chars().next().unwrap();
                self.pos += next.len_utf8();
                if next == '\n' {
                    self.line += 1;
                    out.push('\n');
                } else {
                    match next {
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        other => {
                            out.push('\\');
                            out.push(other);
                        }
                    }
                }
            } else if ch == '"' {
                self.pos += ch_len;
                closed = true;
                break;
            } else {
                self.pos += ch_len;
                if ch == '\n' {
                    self.line += 1;
                    out.push('\n');
                } else if ch == '\r' && self.peek() == Some(b'\n') {
                    // Normalize CRLF inside multiline quoted strings to LF.
                } else {
                    out.push(ch);
                }
            }
        }

        if !closed {
            return Err(DotenvError {
                line: start_line,
                message: "unterminated double-quoted value".into(),
            });
        }

        self.consume_trailing_after_quote(start_line)?;
        Ok(out)
    }

    fn parse_single_quoted(&mut self, start_line: usize) -> Result<String, DotenvError> {
        self.pos += 1; // opening '\''
        let mut out = String::new();
        let mut closed = false;

        while !self.is_eof() {
            let ch = self.rest().chars().next().unwrap();
            self.pos += ch.len_utf8();
            if ch == '\'' {
                closed = true;
                break;
            }
            if ch == '\n' {
                self.line += 1;
                out.push('\n');
            } else if ch == '\r' && self.peek() == Some(b'\n') {
                // Normalize CRLF inside multiline quoted strings to LF.
            } else {
                out.push(ch);
            }
        }

        if !closed {
            return Err(DotenvError {
                line: start_line,
                message: "unterminated single-quoted value".into(),
            });
        }

        self.consume_trailing_after_quote(start_line)?;
        Ok(out)
    }

    fn consume_trailing_after_quote(&mut self, start_line: usize) -> Result<(), DotenvError> {
        self.skip_hws();
        match self.peek() {
            None => Ok(()),
            Some(b'\n') => {
                self.advance_byte();
                Ok(())
            }
            Some(b'\r') => {
                self.pos += 1;
                if self.peek() == Some(b'\n') {
                    self.advance_byte();
                }
                Ok(())
            }
            Some(b'#') => {
                self.skip_to_next_line();
                Ok(())
            }
            Some(_) => {
                self.skip_to_next_line();
                Err(DotenvError {
                    line: start_line,
                    message: "unexpected characters after closing quote".into(),
                })
            }
        }
    }

    fn parse_unquoted(&mut self) -> String {
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b == b'\n' || b == b'\r' {
                break;
            }
            self.pos += 1;
        }
        let raw = &self.src[start..self.pos];
        if self.peek() == Some(b'\r') {
            self.pos += 1;
        }
        if self.peek() == Some(b'\n') {
            self.advance_byte();
        }
        // Strip inline `#` comment when preceded by space or tab (standard dotenv).
        let trimmed_comment = strip_unquoted_inline_comment(raw);
        trimmed_comment.trim().to_string()
    }
}

fn strip_unquoted_inline_comment(raw: &str) -> &str {
    let bytes = raw.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b'#' && (i == 0 || matches!(bytes[i - 1], b' ' | b'\t')) {
            return &raw[..i];
        }
    }
    raw
}

/// Quotes a value for `.env` export when it contains whitespace, quotes, `#`, `$`, or `\`.
pub fn quote_dotenv_value(val: &str) -> String {
    let needs_quotes =
        val.is_empty() || val.contains([' ', '\t', '\n', '\r', '#', '"', '\'', '$', '\\']);
    if !needs_quotes {
        return val.to_string();
    }
    let escaped = val
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r");
    format!("\"{escaped}\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_quoted_trailing_comments_and_interior_hashes() {
        let src = r#"
export QUOTED_WITH_COMMENT="secret_val" # trailing comment
DOUBLE_HASH="a # b" # c
SINGLE_HASH='x # y' # trailing
UNQUOTED_INLINE=abc # note
UNQUOTED_HASH_NO_SPACE=abc#123
"#;
        let parsed = parse_dotenv_strict(src).unwrap();
        let map: BTreeMap<_, _> = parsed.into_iter().collect();
        assert_eq!(map["QUOTED_WITH_COMMENT"], "secret_val");
        assert_eq!(map["DOUBLE_HASH"], "a # b");
        assert_eq!(map["SINGLE_HASH"], "x # y");
        assert_eq!(map["UNQUOTED_INLINE"], "abc");
        assert_eq!(map["UNQUOTED_HASH_NO_SPACE"], "abc#123");
    }

    #[test]
    fn parses_multiline_quoted_pem_and_json() {
        let src = "PRIVATE_KEY=\"-----BEGIN PRIVATE KEY-----\nLINE1\nLINE2\n-----END PRIVATE KEY-----\" # pem\nCERT='line-a\nline-b'\nAFTER=ok\n";
        let parsed = parse_dotenv_strict(src).unwrap();
        let map: BTreeMap<_, _> = parsed.into_iter().collect();
        assert_eq!(
            map["PRIVATE_KEY"],
            "-----BEGIN PRIVATE KEY-----\nLINE1\nLINE2\n-----END PRIVATE KEY-----"
        );
        assert_eq!(map["CERT"], "line-a\nline-b");
        assert_eq!(map["AFTER"], "ok");
    }

    #[test]
    fn rejects_unterminated_quote_in_strict_mode_and_counts_skipped_in_lenient() {
        let src = "GOOD=1\nBAD=\"unterminated\n";
        assert!(parse_dotenv_strict(src).is_err());

        let (entries, skipped) = parse_dotenv_lenient("GOOD=1\n123BAD=2\nNO_EQUALS\nOK=yes\n");
        let map: BTreeMap<_, _> = entries.into_iter().collect();
        assert_eq!(map.len(), 2);
        assert_eq!(map["GOOD"], "1");
        assert_eq!(map["OK"], "yes");
        assert_eq!(skipped, 2);
    }
}
