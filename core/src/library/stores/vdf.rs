//! Valve's key-value format, in its text and binary forms.
use std::path::Path;

/// Real files nest about ten levels; the limit keeps broken ones from
/// overflowing the stack.
const MAX_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(String),
    Number(i64),
    Map(Vec<(String, Value)>),
}

impl Value {
    /// Looks up a key. Steam itself ignores case, and files differ in it.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.entries().iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v)
    }

    pub fn at(&self, path: &[&str]) -> Option<&Value> {
        path.iter().try_fold(self, |value, key| value.get(key))
    }

    pub fn entries(&self) -> &[(String, Value)] {
        match self {
            Value::Map(entries) => entries,
            _ => &[],
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Text(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_number(&self) -> Option<i64> {
        match self {
            Value::Text(text) => text.parse().ok(),
            Value::Number(number) => Some(*number),
            Value::Map(_) => None,
        }
    }

    /// The text under `key`, unless it is missing or empty.
    pub fn text(&self, key: &str) -> Option<&str> {
        self.get(key)?.as_str().filter(|text| !text.is_empty())
    }

    pub fn number(&self, key: &str) -> Option<i64> {
        self.get(key)?.as_number()
    }
}

pub fn read(path: &Path) -> Option<Value> {
    parse(&String::from_utf8_lossy(&std::fs::read(path).ok()?))
}

pub fn parse(text: &str) -> Option<Value> {
    let mut parser = TextParser { rest: text.trim_start_matches('\u{feff}') };
    parser.map(0)
}

enum Token {
    Text(String),
    Open,
    Close,
}

struct TextParser<'a> {
    rest: &'a str,
}

impl TextParser<'_> {
    fn map(&mut self, depth: usize) -> Option<Value> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut entries = Vec::new();
        loop {
            let key = match self.token() {
                Some(Token::Text(key)) => key,
                Some(Token::Close) if depth > 0 => break,
                None if depth == 0 && self.rest.is_empty() => break,
                _ => return None,
            };
            let value = match self.token()? {
                Token::Text(text) => Value::Text(text),
                Token::Open => self.map(depth + 1)?,
                Token::Close => return None,
            };
            entries.push((key, value));
        }
        Some(Value::Map(entries))
    }

    /// None at the end of the text, or at a quote that never closes.
    fn token(&mut self) -> Option<Token> {
        loop {
            self.rest = self.rest.trim_start();
            if self.rest.starts_with("//") {
                self.rest = self.rest.find('\n').map_or("", |end| &self.rest[end..]);
            } else if self.rest.starts_with('[') {
                // A platform condition such as [$WIN32], which no file we read depends on.
                self.rest = self.rest.find(']').map_or("", |end| &self.rest[end + 1..]);
            } else {
                break;
            }
        }
        match self.rest.chars().next()? {
            '{' => {
                self.rest = &self.rest[1..];
                Some(Token::Open)
            }
            '}' => {
                self.rest = &self.rest[1..];
                Some(Token::Close)
            }
            '"' => self.quoted().map(Token::Text),
            _ => {
                let end = self.rest.find(|c: char| c.is_whitespace() || "{}\"".contains(c)).unwrap_or(self.rest.len());
                let (word, rest) = self.rest.split_at(end);
                self.rest = rest;
                Some(Token::Text(word.to_owned()))
            }
        }
    }

    fn quoted(&mut self) -> Option<String> {
        let mut text = String::new();
        let mut chars = self.rest.char_indices().skip(1);
        while let Some((at, c)) = chars.next() {
            match c {
                '"' => {
                    self.rest = &self.rest[at + 1..];
                    return Some(text);
                }
                '\\' => match chars.next()?.1 {
                    'n' => text.push('\n'),
                    't' => text.push('\t'),
                    other => text.push(other),
                },
                _ => text.push(c),
            }
        }
        None
    }
}

/// Parses binary data. With a `keys` table, keys are stored as positions in it
/// instead of being written out.
pub fn parse_binary(bytes: &[u8], keys: Option<&[&str]>) -> Option<Value> {
    BinaryParser { reader: Reader(bytes), keys }.map(0)
}

struct BinaryParser<'a> {
    reader: Reader<'a>,
    keys: Option<&'a [&'a str]>,
}

impl BinaryParser<'_> {
    fn map(&mut self, depth: usize) -> Option<Value> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut entries = Vec::new();
        loop {
            let kind = match self.reader.take(1) {
                Some(kind) => kind[0],
                // The closing byte of the outermost map is sometimes left out.
                None if depth == 0 => break,
                None => return None,
            };
            if kind == 8 {
                break;
            }
            let key = match self.keys {
                Some(keys) => (*keys.get(self.reader.u32()? as usize)?).to_owned(),
                None => self.reader.text()?,
            };
            let value = match kind {
                0 => self.map(depth + 1)?,
                1 => Value::Text(self.reader.text()?),
                // Floats, pointers and colours are never used, only stepped over.
                2 | 3 | 4 | 6 => Value::Number(self.reader.u32()?.cast_signed().into()),
                7 | 10 => Value::Number(self.reader.u64()?.cast_signed()),
                _ => return None,
            };
            entries.push((key, value));
        }
        Some(Value::Map(entries))
    }
}

/// Reads little-endian values off the front of a byte slice.
pub struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    pub fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(len)?;
        self.0 = rest;
        Some(taken)
    }

    pub fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    pub fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    /// Text up to the next zero byte.
    fn text(&mut self) -> Option<String> {
        let len = self.0.iter().position(|&b| b == 0)?;
        let text = String::from_utf8_lossy(self.take(len)?).into_owned();
        self.take(1)?;
        Some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_text() {
        let vdf = parse(
            "\u{feff}// comment\n\"AppState\"\n{\n\t\"appid\"\t\t\"42\"\n\t\"name\" \"Say \\\"hi\\\" \\\\o/\"\n\
             \tplain word [$WIN32]\n\t\"inner\" { \"Key\" \"\" }\n}\n",
        )
        .unwrap();
        let app = vdf.get("appstate").unwrap();
        assert_eq!(app.number("AppID"), Some(42));
        assert_eq!(app.text("name"), Some("Say \"hi\" \\o/"));
        assert_eq!(app.text("plain"), Some("word"));
        assert_eq!(vdf.at(&["AppState", "inner", "key"]), Some(&Value::Text(String::new())));
        assert_eq!(app.at(&["inner"]).unwrap().text("key"), None);
    }

    #[test]
    fn rejects_broken_text() {
        for broken in ["\"a", "\"a\" {", "\"a\"", "}", "\"a\" }", "{", "\"a\\"] {
            assert_eq!(parse(broken), None, "{broken}");
        }
        assert_eq!(parse(&"a {".repeat(100_000)), None);
        assert_eq!(parse(""), Some(Value::Map(vec![])));
    }

    #[test]
    fn reads_binary() {
        let bytes = b"\x00list\0\x01name\0Gam\xc3\xa9\0\x02id\0\xff\xff\xff\xff\x07big\0\x01\0\0\0\0\0\0\0\x08\x08";
        let vdf = parse_binary(bytes, None).unwrap();
        let list = vdf.get("list").unwrap();
        assert_eq!(list.text("name"), Some("Gamé"));
        assert_eq!(list.number("id"), Some(-1));
        assert_eq!(list.number("big"), Some(1));
        for len in 1..bytes.len() - 1 {
            assert_eq!(parse_binary(&bytes[..len], None), None, "cut at {len}");
        }
    }

    #[test]
    fn reads_binary_with_key_table() {
        let bytes = b"\x00\x01\0\0\0\x01\x00\0\0\0Game\0\x08\x08";
        let vdf = parse_binary(bytes, Some(&["type", "common"])).unwrap();
        assert_eq!(vdf.at(&["common", "type"]).unwrap().as_str(), Some("Game"));
        assert_eq!(parse_binary(bytes, Some(&["type"])), None);
    }
}
