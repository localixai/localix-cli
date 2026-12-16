//! Signing in from the client: the methods `initialize` offers, and the sign-in itself. v1
//! names it `authenticate` and `logout`, v2 `auth/login` and `auth/logout`. A browser sign-in
//! is the one `/login` runs (OAuth back to a local callback), on a thread of its own so the
//! connection keeps serving while the person is in the browser; the reply comes when it ends.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

use super::rpc::{self, Error};
use super::signing::{self, SignIn, Stage};
use super::transport::{Input, Mail};
use super::wire::Version;
use super::{Connection, Served};
use crate::cli::ModelOptions;
use crate::providers::Provider;
use crate::providers::login::Login as Browser;

/// The ACP code for a request that needs a sign-in first.
pub(super) const REQUIRED: i32 = -32000;

/// The terminal method's id: the client runs `llx acp --login` in a terminal of its own.
const TERMINAL: &str = "terminal";

/// How long a browser sign-in may take before it is given up.
const BROWSER_WAIT: Duration = Duration::from_secs(600);

/// The browser sign-ins offered: the method's id, what the client shows, and the provider.
const BROWSER: [(&str, &str, &str, &str); 2] = [
    (
        "chatgpt",
        "Sign in with ChatGPT",
        "Opens ChatGPT in your browser; llx uses your ChatGPT plan.",
        "openai",
    ),
    (
        "openrouter",
        "Sign in to OpenRouter",
        "Opens OpenRouter in your browser and saves the key it issues.",
        "openrouter",
    ),
];

/// The methods offered to `client`: the browser sign-ins, and the terminal one when the
/// client can run it.
pub(super) fn methods(version: Version, terminal: bool) -> Vec<Value> {
    let id = match version {
        Version::V1 => "id",
        Version::V2 => "methodId",
    };
    let mut methods: Vec<Value> = BROWSER
        .iter()
        .map(|(method, name, description, _)| {
            let mut value = json!({"name":name,"description":description});
            value[id] = json!(method);
            if version == Version::V2 {
                value["type"] = json!("agent");
            }
            value
        })
        .collect();
    if terminal {
        let mut value = json!({"type":"terminal","name":"Sign in from the terminal",
            "description":"Any provider llx knows: a ChatGPT account, an API key or a local model.",
            "args":["--login"]});
        value[id] = json!(TERMINAL);
        methods.push(value);
    }
    methods
}

/// Whether the client can run a terminal sign-in: v1 says so with a boolean, v2 with an
/// object.
pub(super) fn terminal(version: Version, capabilities: &Value) -> bool {
    let terminal = &capabilities["auth"]["terminal"];
    match version {
        Version::V1 => terminal.as_bool() == Some(true),
        Version::V2 => terminal.is_object(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Login {
    method_id: String,
}

impl Connection {
    /// `authenticate` (v1) and `auth/login` (v2).
    pub(super) fn login(&mut self, id: Value, params: Value) -> Served {
        let method = match rpc::params::<Login>(params) {
            Ok(Login { method_id }) => method_id,
            Err(error) => return self.reply(&id, Err(error)),
        };
        let v2 = self
            .client()
            .is_some_and(|client| client.version == Version::V2);
        if method == TERMINAL && v2 {
            // v2: a terminal method is no `auth/login` flow, so it is not one this takes.
            let why = "the terminal method is run by the client, not through auth/login";
            return self.reply(&id, Err(Error::params(why)));
        }
        if method == TERMINAL {
            // v1 leaves this to the agent: the client ran the terminal sign-in and asks again only
            // to check it took.
            let result = signed_in(&self.options.models)
                .then(|| json!({}))
                .ok_or_else(|| Error::new(REQUIRED, "Not signed in yet: finish `llx acp --login`"));
            return self.reply(&id, result);
        }
        let Some((_, _, _, provider)) = BROWSER.iter().find(|entry| entry.0 == method) else {
            return self.reply(&id, Err(Error::params("Unknown authentication method")));
        };
        let Some(provider) = Provider::named(provider) else {
            return self.reply(
                &id,
                Err(Error::internal("provider missing from the catalog")),
            );
        };
        let login = match provider.browser_login(None) {
            Some(Ok(login)) => login,
            Some(Err(why)) => return self.reply(&id, Err(Error::new(REQUIRED, why))),
            None => {
                let why = format!("{} has no browser sign-in", provider.name());
                return self.reply(&id, Err(Error::new(REQUIRED, why)));
            }
        };
        let (number, stage) = (signing::number(), Arc::new(Mutex::new(Stage::Waiting)));
        let abandon = login.abandon();
        let (mail, models) = (self.pipe.mail(), self.options.models.clone());
        let held = Arc::clone(&stage);
        let started = std::thread::Builder::new()
            .name("llx-acp-sign-in".into())
            .spawn(move || browser(&login, &provider, &models, &mail, (number, &held)));
        let worker = started.map_err(|why| {
            crate::error::Failure::Environment(format!("could not start the sign-in: {why}"))
        })?;
        self.signing.push(SignIn {
            number,
            id: Some(id),
            stage,
            abandon,
            worker: Some(worker),
        });
        Ok(())
    }

    /// Browser sign-in `number` ended: its reply, unless the client cancelled it and was answered.
    pub(super) fn signed(&mut self, number: u64, result: Result<(), String>) -> Served {
        if let Some(at) = self.signing.iter().position(|held| held.number == number) {
            // Its thread has ended, or is about to: it is joined as it goes.
            let ended = self.signing.remove(at);
            if let Some(id) = &ended.id {
                let result = result
                    .map(|()| json!({}))
                    .map_err(|why| Error::new(REQUIRED, why));
                self.reply(id, result)?;
            }
        }
        self.tell_status()
    }

    /// `$/cancel_request` for request `id`, when it is a sign-in still waiting for its browser:
    /// abandoned, and answered at once with `-32800` (v2 authentication). One that already keeps
    /// its key answers as it ends. Whether `id` was a sign-in's.
    pub(super) fn cancel_sign_in(&mut self, id: &Value) -> Result<bool, crate::error::Failure> {
        let Some(held) = (self.signing.iter_mut()).find(|held| held.id.as_ref() == Some(id)) else {
            return Ok(false);
        };
        if held.cancel() {
            held.id = None;
            self.reply(id, Err(Error::cancelled()))?;
        }
        Ok(true)
    }

    /// `logout` (v1) and `auth/logout` (v2): every saved sign-in forgotten, as `llx logout`
    /// does. A key in the environment stays, and still signs in.
    pub(super) fn logout(&mut self, id: &Value) -> Served {
        let mut failed = None;
        for provider in Provider::all() {
            if let Err(why) = provider.forget() {
                failed = Some(format!("could not sign out of {}: {why}", provider.name()));
            }
        }
        let result = failed.map_or_else(|| Ok(json!({})), |why| Err(Error::internal(why)));
        self.reply(id, result)?;
        self.tell_status()
    }
}

/// Whether the choice a session would start with is signed in to.
pub(super) fn signed_in(models: &ModelOptions) -> bool {
    crate::choice::resolve(models, crate::choice::saved(), None)
        .is_ok_and(|choice| choice.provider.signed_in().is_some())
}

/// Sign in to `provider` in the browser and reply to request `id`; when the choice sessions
/// start with is not signed in to, this provider's default model becomes the saved one.
fn browser(
    login: &Browser,
    provider: &Provider,
    models: &ModelOptions,
    mail: &Mail,
    (number, stage): (u64, &Mutex<Stage>),
) {
    provider_kit::oauth::open(login.address());
    let result = (login.wait(BROWSER_WAIT))
        .ok_or_else(|| "The browser did not come back in time".to_string())
        .and_then(|code| code)
        .and_then(|code| {
            // A cancel that came first keeps the key from being kept; none takes it from now.
            if !signing::keeping(stage) {
                return Err("the sign-in was cancelled".to_string());
            }
            login.finish(&code).map(drop)
        })
        .and_then(|()| adopt(provider, models));
    mail.post(Input::Signed(number, result));
}

/// Make `provider` the saved choice when the one sessions start with is not signed in to.
fn adopt(provider: &Provider, models: &ModelOptions) -> Result<(), String> {
    if signed_in(models) {
        return Ok(());
    }
    let only = ModelOptions {
        provider: Some(provider.id().to_string()),
        model: None,
        reasoning: None,
    };
    let choice = crate::choice::resolve(&only, None, None).map_err(|why| why.to_string())?;
    crate::choice::save(&choice)
        .map(drop)
        .map_err(|why| format!("signed in, but the model choice was not saved: {why}"))
}
