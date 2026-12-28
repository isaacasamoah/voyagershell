const LIMIT: usize = 128;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Name(String);

impl Name {
    pub(crate) fn new(text: impl Into<String>) -> Option<Self> {
        let text = text.into();
        (!text.is_empty() && text.len() <= LIMIT).then_some(Self(text))
    }
}

impl From<Name> for String {
    fn from(name: Name) -> Self {
        name.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_holds_from_one_to_128_bytes_as_given() {
        for text in [" ".to_owned(), "n".repeat(128), "é".repeat(64)] {
            assert_eq!(Name::new(text.clone()).map(String::from), Some(text));
        }
        for text in [String::new(), "n".repeat(129), "é".repeat(65)] {
            assert!(Name::new(text).is_none());
        }
    }
}
