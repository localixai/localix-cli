use super::*;

impl Entry {
    /// Whether the provider was read.
    pub(crate) fn is_read(&self) -> bool {
        self.provider.get().is_some()
    }
}

#[test]
fn a_document_of_no_provider_is_written_and_indexed() {
    let text = write(std::iter::empty());
    assert!(serde_json::from_str::<serde_json::Value>(&text).is_ok());
    assert!(index(text.as_bytes()).is_some_and(|providers| providers.is_empty()));
}

#[test]
fn an_id_that_needs_escaping_leaves_the_document_to_be_parsed_whole() {
    let text = write([("a\"b".into(), "{}".into())].into_iter());
    assert!(serde_json::from_str::<serde_json::Value>(&text).is_ok());
    assert!(index(text.as_bytes()).is_none());
}

#[test]
fn text_after_the_last_line_is_not_those_lines() {
    let text = write([("a".into(), "{}".into())].into_iter());
    let more = format!("{text}\"b\":{{}}\n");
    assert!(index(text.as_bytes()).is_some());
    assert!(index(more.as_bytes()).is_none());
}
