//! Reads the text format of Steam's settings files (VDF).

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Block(Vec<(String, Value)>),
}

impl Value {
    /// Finds the first item with this name. Like Steam, this ignores case.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.entries()
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, value)| value)
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Value::Text(text) => Some(text),
            Value::Block(_) => None,
        }
    }

    pub fn entries(&self) -> &[(String, Value)] {
        match self {
            Value::Block(entries) => entries,
            Value::Text(_) => &[],
        }
    }
}

enum Token {
    Text(String),
    Open,
    Close,
}

/// Reads the top-level block of a file and returns its content.
pub fn parse(source: &str) -> Option<Value> {
    let mut tokens = tokenize(source).into_iter();
    let Some(Token::Text(_)) = tokens.next() else {
        return None;
    };
    let Some(Token::Open) = tokens.next() else {
        return None;
    };
    parse_block(&mut tokens)
}

fn parse_block(tokens: &mut impl Iterator<Item = Token>) -> Option<Value> {
    let mut entries = Vec::new();
    loop {
        let key = match tokens.next()? {
            Token::Text(key) => key,
            Token::Close => return Some(Value::Block(entries)),
            Token::Open => return None,
        };
        let value = match tokens.next()? {
            Token::Text(text) => Value::Text(text),
            Token::Open => parse_block(tokens)?,
            Token::Close => return None,
        };
        entries.push((key, value));
    }
}

fn tokenize(source: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut chars = source.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => tokens.push(Token::Open),
            '}' => tokens.push(Token::Close),
            '"' => {
                let mut text = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some('n') => text.push('\n'),
                            Some('t') => text.push('\t'),
                            Some(escaped) => text.push(escaped),
                            None => break,
                        },
                        c => text.push(c),
                    }
                }
                tokens.push(Token::Text(text));
            }
            '/' if chars.peek() == Some(&'/') => {
                chars.by_ref().find(|c| *c == '\n');
            }
            c if c.is_whitespace() => {}
            c => {
                let mut text = String::from(c);
                while let Some(c) =
                    chars.next_if(|c| !c.is_whitespace() && !matches!(c, '{' | '}' | '"'))
                {
                    text.push(c);
                }
                tokens.push(Token::Text(text));
            }
        }
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_nested_values_ignoring_case() {
        let root = parse(
            "\"UserLocalConfigStore\"\n{\n\t\"GameRecording\"\n\t{\n\t\t\"BackgroundRecordMode\"\t\t\"2\"\n\t}\n}\n",
        )
        .unwrap();
        let section = root.get("gamerecording").unwrap();
        assert_eq!(section.text("backgroundrecordmode"), Some("2"));
        assert_eq!(section.text("missing"), None);
    }

    #[test]
    fn unescapes_windows_paths_and_quotes() {
        let root = parse(r#""a" { "path" "D:\\Games\\new \"rec\"" }"#).unwrap();
        assert_eq!(root.text("path"), Some(r#"D:\Games\new "rec""#));
    }

    #[test]
    fn rejects_truncated_files() {
        assert_eq!(parse("\"a\" { \"b\" { \"c\" \"1\" "), None);
        assert_eq!(parse(""), None);
    }
}
