//! The HTTP client to the Messages API at an address, with its key, over the kit's [`Http`],
//! which keeps its connections from one request to the next.

use std::time::Duration;

use provider_kit::App;
use provider_kit::asking::Asking;
use provider_kit::failure::ApiError;
use provider_kit::http::{Http, SILENCE, Web};
use provider_kit::reading::Reading;
use provider_kit::retry::{PAUSE, RESENDS};
use provider_kit::waiting::Wait;
use serde_json::Value;

/// The version of the API the requests are written for.
const VERSION: &str = "2023-06-01";

/// A client of the Messages API at one address.
pub struct Messages {
    http: Box<dyn Http>,
    key: String,
    base: String,
    /// Who it calls, for errors: `Anthropic`.
    pub(crate) name: String,
    /// The first pause before a request is asked again (C2: a test's is zero).
    pause: Duration,
    /// Headers laid over its own on every request: what a client set for the provider.
    over: Vec<(String, String)>,
}

impl Messages {
    /// The Messages API at `base` (the catalog's address, `…/v1`), called `name`, with `key`.
    pub fn new(base: &str, key: String, app: App, name: &str) -> Self {
        Self::over(
            Box::new(Web::streaming(app, Some(SILENCE))),
            base,
            key,
            name,
        )
    }

    pub(crate) fn over(http: Box<dyn Http>, base: &str, key: String, name: &str) -> Self {
        Self {
            http,
            key,
            base: base.trim_end_matches('/').to_string(),
            name: name.to_string(),
            pause: PAUSE,
            over: vec![],
        }
    }

    /// This client with `headers` laid over its own on every request (`http::over`).
    #[must_use]
    pub fn with_headers(self, headers: Vec<(String, String)>) -> Self {
        Self {
            over: headers,
            ..self
        }
    }

    #[cfg(test)]
    pub(crate) fn unpaused(self) -> Self {
        Self {
            pause: Duration::ZERO,
            ..self
        }
    }

    /// [`Messages::post_reading`] with nobody reading the reply as it arrives.
    #[cfg(test)]
    pub(crate) fn post(&self, body: &Value, beta: Option<&str>) -> Result<(Value, u64), ApiError> {
        self.post_reading(
            &body.to_string(),
            Wait::until(None),
            beta,
            &mut Reading::none(),
        )
    }

    /// POST `body` to `/messages`, with the `beta` it needs, asked again on an answer a moment's
    /// wait may mend; the message it answered and how long it took, its text handed to `reading`
    /// as it arrives.
    pub(crate) fn post_reading(
        &self,
        body: &str,
        wait: Wait<'_>,
        beta: Option<&str>,
        reading: &mut Reading<'_>,
    ) -> Result<(Value, u64), ApiError> {
        let mut headers = vec![
            ("x-api-key", self.key.as_str()),
            ("anthropic-version", VERSION),
            ("content-type", "application/json"),
        ];
        headers.extend(beta.map(|beta| ("anthropic-beta", beta)));
        let asking = Asking {
            http: self.http.as_ref(),
            address: &format!("{}/messages", self.base),
            headers: &provider_kit::http::over(&headers, &self.over),
            assembled: crate::stream::assembled,
            patient: true,
            resends: RESENDS,
            pause: self.pause,
        };
        asking.answer(body, wait, reading)
    }
}

#[cfg(test)]
#[path = "client_tests.rs"]
mod tests;
