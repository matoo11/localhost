//! Case-insensitive header map.

/// Keeps the order and spelling we got, but looks names up ignoring case.
#[derive(Debug, Clone, Default)]
pub struct Headers {
    list: Vec<(String, String)>,
}

impl Headers {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a header, keeping any earlier one with the same name.
    pub fn add(&mut self, name: &str, value: &str) {
        self.list.push((name.to_string(), value.to_string()));
    }

    /// Replaces every header with this name.
    pub fn set(&mut self, name: &str, value: &str) {
        self.remove(name);
        self.add(name, value);
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.list
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn get_all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        self.list
            .iter()
            .filter(move |(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    pub fn remove(&mut self, name: &str) {
        self.list.retain(|(key, _)| !key.eq_ignore_ascii_case(name));
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.list.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_case() {
        let mut headers = Headers::new();
        headers.add("Content-Length", "5");
        assert_eq!(headers.get("content-length"), Some("5"));
        assert!(headers.has("CONTENT-LENGTH"));
        assert_eq!(headers.get("Host"), None);
    }

    #[test]
    fn add_set_remove() {
        let mut headers = Headers::new();
        headers.add("Set-Cookie", "a=1");
        headers.add("set-cookie", "b=2");
        assert_eq!(
            headers.get_all("Set-Cookie").collect::<Vec<_>>(),
            vec!["a=1", "b=2"]
        );

        headers.set("SET-COOKIE", "c=3");
        assert_eq!(
            headers.get_all("set-cookie").collect::<Vec<_>>(),
            vec!["c=3"]
        );

        headers.remove("Set-Cookie");
        assert_eq!(headers.iter().count(), 0);
    }
}
