//! GET, POST, DELETE ...

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Delete,
    /// Any other valid token (HEAD, PUT ...): answered with 405.
    Other(String),
}

impl Method {
    /// `None` if the text is not a valid method token.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "GET" => Some(Self::Get),
            "POST" => Some(Self::Post),
            "DELETE" => Some(Self::Delete),
            _ if !text.is_empty() && text.bytes().all(|b| b.is_ascii_uppercase()) => {
                Some(Self::Other(text.to_string()))
            }
            _ => None,
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Delete => "DELETE",
            Self::Other(name) => name,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_methods() {
        assert_eq!(Method::parse("GET"), Some(Method::Get));
        assert_eq!(
            Method::parse("DELETE").map(|m| m.as_str().to_string()),
            Some("DELETE".into())
        );
        assert_eq!(Method::parse("PUT"), Some(Method::Other("PUT".into())));
        assert_eq!(Method::parse("get"), None);
        assert_eq!(Method::parse(""), None);
    }
}
