//! Turns the config file into words and { } ;

/// What a token is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    Word(String),
    Open,
    Close,
    Semicolon,
}

/// One token and the line it was found on (starting at 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub line: usize,
}

impl TokenKind {
    /// How the token looks in an error message.
    pub fn describe(&self) -> String {
        match self {
            TokenKind::Word(word) => format!("'{word}'"),
            TokenKind::Open => "'{'".to_string(),
            TokenKind::Close => "'}'".to_string(),
            TokenKind::Semicolon => "';'".to_string(),
        }
    }
}

/// Splits the file into tokens. Everything after `#` on a line is a comment.
pub fn tokenize(source: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    for (index, raw_line) in source.lines().enumerate() {
        let line = index + 1;
        let text = raw_line
            .split_once('#')
            .map_or(raw_line, |(before, _)| before);
        let mut word = String::new();
        for c in text.chars() {
            let kind = match c {
                '{' => TokenKind::Open,
                '}' => TokenKind::Close,
                ';' => TokenKind::Semicolon,
                c if c.is_whitespace() => {
                    push_word(&mut word, line, &mut tokens);
                    continue;
                }
                c => {
                    word.push(c);
                    continue;
                }
            };
            push_word(&mut word, line, &mut tokens);
            tokens.push(Token { kind, line });
        }
        push_word(&mut word, line, &mut tokens);
    }
    tokens
}

fn push_word(word: &mut String, line: usize, tokens: &mut Vec<Token>) {
    if !word.is_empty() {
        tokens.push(Token {
            kind: TokenKind::Word(std::mem::take(word)),
            line,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(source: &str) -> Vec<TokenKind> {
        tokenize(source).into_iter().map(|t| t.kind).collect()
    }

    fn word(w: &str) -> TokenKind {
        TokenKind::Word(w.to_string())
    }

    #[test]
    fn splits_words_and_symbols() {
        assert_eq!(
            kinds("server {listen 1.2.3.4:80;}"),
            vec![
                word("server"),
                TokenKind::Open,
                word("listen"),
                word("1.2.3.4:80"),
                TokenKind::Semicolon,
                TokenKind::Close,
            ]
        );
    }

    #[test]
    fn skips_comments_and_counts_lines() {
        let tokens = tokenize("# top\n\nroot www; # end\n");
        assert_eq!(tokens.len(), 3);
        assert!(tokens.iter().all(|t| t.line == 3));
    }
}
