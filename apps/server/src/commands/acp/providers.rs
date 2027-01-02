//! ACP v2's methods for how llx reaches its models: `auth/status` (whether a session can start,
//! and each account llx holds, by where it comes from and never by its secret) and
//! `auth/status_update` when that changes, stable since the schema's v2.0.0-beta.8, and the
//! draft's `providers/list`, `providers/set` and `providers/disable` (where a provider's
//! requests go and with what headers, for this process alone: `providers::Routing`).

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{Value, json};

use super::rpc::{self, Error};
use super::{Connection, Served};
use crate::providers::{Api, Provider, Route, Routing};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Set {
    provider_id: String,
    api_type: String,
    base_url: String,
    #[serde(default)]
    headers: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Disable {
    provider_id: String,
}

impl Connection {
    /// `auth/status`: what a session would start signed in with, and the accounts.
    pub(super) fn auth_status(&mut self, id: &Value) -> Served {
        let status = self.status();
        self.told = Some(status.clone());
        self.reply(id, Ok(status))
    }

    /// `auth/status_update`, when the status differs from the last one this connection was told:
    /// v2's alone, which advertises `auth.status`.
    pub(super) fn tell_status(&mut self) -> Served {
        if self
            .client()
            .is_none_or(|client| client.version != super::wire::Version::V2)
        {
            return Ok(());
        }
        let status = self.status();
        if self.told.as_ref() == Some(&status) {
            return Ok(());
        }
        self.told = Some(status.clone());
        self.pipe.write(&rpc::notice("auth/status_update", &status))
    }

    fn status(&self) -> Value {
        let current =
            crate::choice::resolve(&self.common.options.models, crate::choice::saved(), None)
                .ok()
                .map(|choice| choice.provider);
        let state = match current.as_ref().and_then(Provider::signed_in) {
            Some(_) => "authenticated",
            None => "unauthenticated",
        };
        let accounts: Vec<Value> = (Provider::all().into_iter())
            .filter_map(|provider| {
                let from = provider.signed_in()?;
                let active = current.as_ref() == Some(&provider);
                Some(json!({"label": provider.name(), "description": from, "active": active}))
            })
            .collect();
        json!({"state": state, "accounts": accounts})
    }

    /// `providers/list`: each provider llx can call, the wire it speaks and where it goes now.
    pub(super) fn providers(&mut self, id: &Value) -> Served {
        let providers: Vec<Value> = (Provider::all().into_iter())
            .map(|provider| {
                let mut info = json!({"providerId": provider.id(),
                    "supported": [provider.supported().name()], "required": false});
                if let Some((api, base)) = provider.current() {
                    info["current"] = json!({"apiType": api.name(), "baseUrl": base});
                }
                info
            })
            .collect();
        self.reply(id, Ok(json!({ "providers": providers })))
    }

    /// `providers/set`: the provider's requests go to the address given, over the wire given,
    /// with the headers given, from the next request on.
    pub(super) fn set_provider(&mut self, id: &Value, params: Value) -> Served {
        let routed = rpc::params::<Set>(params).and_then(|set| {
            let provider = known(&set.provider_id)?;
            let api = Api::named(&set.api_type)
                .filter(|api| *api == provider.supported())
                .ok_or_else(|| Error::params(format!("{} is not spoken there", set.api_type)))?;
            let base = address(&set.base_url)?;
            let headers = set.headers.into_iter().collect::<Vec<_>>();
            if headers.iter().any(|(name, value)| !header(name, value)) {
                return Err(Error::params("A header's name or value cannot be sent"));
            }
            provider.route(Routing::To(Route { api, base, headers }));
            Ok(json!({}))
        });
        let done = routed.is_ok();
        self.reply(id, routed)?;
        if done { self.tell_status() } else { Ok(()) }
    }

    /// `providers/disable`: the provider is not called again in this process.
    pub(super) fn disable_provider(&mut self, id: &Value, params: Value) -> Served {
        let disabled = rpc::params::<Disable>(params).and_then(|disable| {
            known(&disable.provider_id)?.route(Routing::Off);
            Ok(json!({}))
        });
        let done = disabled.is_ok();
        self.reply(id, disabled)?;
        if done { self.tell_status() } else { Ok(()) }
    }
}

/// The provider of the catalog `id` names.
fn known(id: &str) -> Result<Provider, Error> {
    Provider::all()
        .into_iter()
        .find(|provider| provider.id() == id)
        .ok_or_else(|| Error::params(format!("Unknown provider {id}")))
}

/// `url` when it is an address a request can go to: `https://` anywhere, or `http://` on
/// loopback alone, with a valid host, no userinfo, no fragment, and visible ASCII only.
fn address(url: &str) -> Result<String, Error> {
    let (https, rest) = match url.strip_prefix("https://") {
        Some(rest) => (true, rest),
        None => match url.strip_prefix("http://") {
            Some(rest) => (false, rest),
            None => return Err(Error::params(format!("{url} is not an http(s) address"))),
        },
    };
    let authority = rest.split(['/', '?']).next().unwrap_or_default();
    let invalid = authority.is_empty()
        || authority.contains('@')
        || url.contains('#')
        || url.len() > 2048
        || !url.bytes().all(|byte| byte.is_ascii_graphic());
    if invalid {
        return Err(Error::params(format!("{url} is not an http(s) address")));
    }
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => authority.split(':').next().unwrap_or_default(),
    };
    let loopback = host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "::1";
    if !https && !loopback {
        return Err(Error::params(format!(
            "{url} must use https:// for non-loopback hosts"
        )));
    }
    Ok(url.trim_end_matches('/').to_string())
}

/// Whether a header can go out safely: a valid token name (never HTTP framing headers), no
/// control characters except tab, and bounded to 8 KiB.
fn header(name: &str, value: &str) -> bool {
    const FORBIDDEN: [&str; 4] = ["host", "content-length", "transfer-encoding", "connection"];
    let token = |c: char| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c);
    !name.is_empty()
        && name.chars().all(token)
        && !FORBIDDEN.iter().any(|bad| name.eq_ignore_ascii_case(bad))
        && value.len() <= 8 * 1024
        && !value.chars().any(|c| c.is_control() && c != '\t')
}

#[cfg(test)]
#[path = "providers_tests.rs"]
mod tests;
