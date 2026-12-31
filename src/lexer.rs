#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Int(i64),
    Str(String),
    Ident(String),
    // keywords
    Lf, Keep, Shift, When, OrWhen, Otherwise, While, Each, In, To, Give, End, Break, Continue, Form, Use, Hide, Pool,
    And, Or, Not, True, False,
    // symbols
    Plus, Minus, Star, Slash, Percent,
    Assign, Eq, NotEq, Less, LessEq, Greater, GreaterEq,
    LParen, RParen, LBracket, RBracket, Comma, Colon, Arrow, Dot,
    Newline,
    Eof,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, PartialEq)]
pub struct LexError {
    pub message: String,
    pub line: usize,
    pub col: usize,
}

pub fn lex(source: &str) -> Result<Vec<Token>, LexError> {
    let chars: Vec<char> = source.chars().collect();
    let mut tokens: Vec<Token> = Vec::new();
    let mut i = 0;
    let mut line = 1;
    let mut col = 1;
    // Newlines inside parentheses do not end a statement.
    let mut depth = 0usize;

    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        let start = i;
        let error = |message: String| LexError { message, line, col };

        let kind = match c {
            ' ' | '\t' | '\r' => {
                i += 1;
                None
            }
            '\n' => {
                i += 1;
                let repeated = matches!(
                    tokens.last().map(|t| &t.kind),
                    None | Some(TokenKind::Newline)
                );
                if depth == 0 && !repeated {
                    tokens.push(Token { kind: TokenKind::Newline, line, col });
                }
                line += 1;
                col = 1;
                continue;
            }
            '-' if next == Some('-') => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                None
            }
            '0'..='9' => {
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                let text: String = chars[start..i].iter().collect();
                if i < chars.len() && (chars[i].is_alphabetic() || chars[i] == '_') {
                    return Err(error(format!("invalid number starting with '{text}'")));
                }
                let value = text
                    .parse()
                    .map_err(|_| error(format!("number '{text}' is too big")))?;
                Some(TokenKind::Int(value))
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                Some(keyword_or_ident(chars[start..i].iter().collect()))
            }
            '"' => {
                i += 1;
                let mut text = String::new();
                loop {
                    match chars.get(i) {
                        None | Some('\n') => {
                            return Err(error("this string is never closed".to_string()))
                        }
                        Some('"') => break,
                        Some('\\') => {
                            text.push(match chars.get(i + 1) {
                                Some('n') => '\n',
                                Some('t') => '\t',
                                Some('"') => '"',
                                Some('\\') => '\\',
                                _ => return Err(error("unknown escape in string".to_string())),
                            });
                            i += 2;
                        }
                        Some(&other) => {
                            text.push(other);
                            i += 1;
                        }
                    }
                }
                i += 1; // closing quote
                Some(TokenKind::Str(text))
            }
            _ => {
                let (kind, length) = match (c, next) {
                    ('-', Some('>')) => (TokenKind::Arrow, 2),
                    ('=', Some('=')) => (TokenKind::Eq, 2),
                    ('!', Some('=')) => (TokenKind::NotEq, 2),
                    ('<', Some('=')) => (TokenKind::LessEq, 2),
                    ('>', Some('=')) => (TokenKind::GreaterEq, 2),
                    ('+', _) => (TokenKind::Plus, 1),
                    ('-', _) => (TokenKind::Minus, 1),
                    ('*', _) => (TokenKind::Star, 1),
                    ('/', _) => (TokenKind::Slash, 1),
                    ('%', _) => (TokenKind::Percent, 1),
                    ('=', _) => (TokenKind::Assign, 1),
                    ('<', _) => (TokenKind::Less, 1),
                    ('>', _) => (TokenKind::Greater, 1),
                    ('(', _) => (TokenKind::LParen, 1),
                    (')', _) => (TokenKind::RParen, 1),
                    ('[', _) => (TokenKind::LBracket, 1),
                    (']', _) => (TokenKind::RBracket, 1),
                    (',', _) => (TokenKind::Comma, 1),
                    (':', _) => (TokenKind::Colon, 1),
                    ('.', _) => (TokenKind::Dot, 1),
                    _ => return Err(error(format!("unexpected character '{c}'"))),
                };
                match kind {
                    TokenKind::LParen | TokenKind::LBracket => depth += 1,
                    TokenKind::RParen | TokenKind::RBracket => depth = depth.saturating_sub(1),
                    _ => {}
                }
                i += length;
                Some(kind)
            }
        };

        if let Some(kind) = kind {
            tokens.push(Token { kind, line, col });
        }
        col += i - start;
    }

    tokens.push(Token { kind: TokenKind::Eof, line, col });
    Ok(tokens)
}

fn keyword_or_ident(word: String) -> TokenKind {
    use TokenKind::*;
    match word.as_str() {
        "lf" => Lf,
        "form" => Form,
        "use" => Use,
        "hide" => Hide,
        "pool" => Pool,
        "keep" => Keep,
        "shift" => Shift,
        "when" => When,
        "orwhen" => OrWhen,
        "otherwise" => Otherwise,
        "while" => While,
        "each" => Each,
        "in" => In,
        "to" => To,
        "give" => Give,
        "end" => End,
        "break" => Break,
        "continue" => Continue,
        "and" => And,
        "or" => Or,
        "not" => Not,
        "true" => True,
        "false" => False,
        _ => Ident(word),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TokenKind::*;

    fn kinds(source: &str) -> Vec<TokenKind> {
        lex(source).unwrap().into_iter().map(|t| t.kind).collect()
    }

    #[test]
    fn declaration() {
        assert_eq!(
            kinds("keep x = 5 -- hi"),
            vec![Keep, Ident("x".into()), Assign, Int(5), Eof]
        );
    }

    #[test]
    fn arrow_and_minus() {
        assert_eq!(kinds("-> - >="), vec![Arrow, Minus, GreaterEq, Eof]);
    }

    #[test]
    fn newlines_inside_parentheses_are_ignored() {
        assert_eq!(kinds("(1,\n2)"), vec![LParen, Int(1), Comma, Int(2), RParen, Eof]);
    }

    #[test]
    fn reports_position_of_bad_character() {
        let error = lex("keep x\n  @").unwrap_err();
        assert_eq!((error.line, error.col), (2, 3));
    }
}
