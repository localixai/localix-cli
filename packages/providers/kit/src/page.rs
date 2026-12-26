//! The page the person's browser shows when signing in finishes: success or failure.

/// The whole page, so it needs nothing else; its mark is a loop.
const PAGE: &str = include_str!("page.html").trim_ascii_end();

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn page(heading: &str, message: &str, details: Option<&str>) -> String {
    let details = details
        .map(|details| format!("<div class=\"details\">{}</div>", escape(details)))
        .unwrap_or_default();
    (PAGE.replace("{heading}", &escape(heading)))
        .replace("{message}", &escape(message))
        .replace("{details}", &details)
}

/// `app` came back from signing in to `provider`.
pub(crate) fn success(app: &str, provider: &str) -> String {
    page(
        "Authentication successful",
        &format!(
            "{app} is signing in to {provider}. You can close this tab and return to the terminal."
        ),
        None,
    )
}

pub(crate) fn failure(message: &str, details: Option<&str>) -> String {
    page("Authentication failed", message, details)
}

#[cfg(test)]
#[path = "page_tests.rs"]
mod tests;
