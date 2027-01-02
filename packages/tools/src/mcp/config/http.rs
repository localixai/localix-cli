//! Streamable HTTP MCP server validation and URL/credential decoding helpers (`config.rs`).

use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::Value;

use super::{Server, Transport, Variable};

/// An HTTP server as ACP describes it: its headers a list, which null stands for empty.
#[derive(Deserialize)]
struct Http {
    name: String,
    url: String,
    headers: Option<Vec<Variable>>,
}

/// Headers llx sets itself on every message (MCP's transport, HTTP's framing): a server's
/// configuration never replaces them.
const OWN: &str = "accept content-type content-length transfer-encoding connection host \
    mcp-protocol-version mcp-session-id last-event-id";

/// Decode an HTTP `Basic` credential from base64 into its UTF-8 `user:pass` string.
pub(super) fn basic_decoded(credential: &str) -> Option<String> {
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(credential)
        .ok()?;
    String::from_utf8(bytes).ok()
}

/// `text` as a server may read a query's value, each way that differs from it: its `%XX`
/// escapes read, and its `+`s read as spaces too, as a form is.
pub(super) fn decoded(text: &str) -> impl Iterator<Item = String> + '_ {
    let read = |form| read(text, form).filter(|read| read != text);
    let (plain, form) = (read(false), read(true));
    let form = form.filter(|form| Some(form) != plain.as_ref());
    plain.into_iter().chain(form)
}

/// `text` with its `%XX` escapes read, and its `+`s as spaces when it is `form` encoded.
fn read(text: &str, form: bool) -> Option<String> {
    let (mut read, mut rest) = (Vec::with_capacity(text.len()), text.as_bytes());
    while let Some((&byte, after)) = rest.split_first() {
        let escaped = (byte == b'%')
            .then(|| after.get(..2))
            .flatten()
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .filter(|hex| hex.bytes().all(|digit| digit.is_ascii_hexdigit()))
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match escaped {
            Some(escaped) => {
                read.push(escaped);
                rest = after.get(2..).unwrap_or_default();
            }
            None => {
                read.push(if form && byte == b'+' { b' ' } else { byte });
                rest = after;
            }
        }
    }
    String::from_utf8(read).ok()
}

/// Whether `url` is an address every client reads as llx shows it: `http` or `https`, a host (a
/// name of letters, digits, `-`, `.`, `_` and `~`, or an IPv6 address in brackets) with a port of 1
/// to 65535 if any, so no credentials before it; no fragment, which is never sent; at most 2,048
/// characters, all visible ASCII.
pub(super) fn reachable(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?']).next().unwrap_or_default();
    let literal = authority
        .strip_prefix('[')
        .and_then(|v6| v6.split_once(']'));
    let (host, port) = match literal {
        Some((ip, after)) => (ip.parse::<std::net::Ipv6Addr>().is_ok(), after),
        None => {
            let at = authority.find(':').unwrap_or(authority.len());
            let (name, after) = authority.split_at(at);
            let named = (name.chars()).all(|c| c.is_ascii_alphanumeric() || "-._~".contains(c));
            (!name.is_empty() && named, after)
        }
    };
    let port = port.is_empty()
        || (port.strip_prefix(':'))
            .filter(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|digits| digits.parse::<u16>().ok())
            .is_some_and(|port| port > 0);
    (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        && host
        && port
        && !url.contains('#')
        && url.len() <= 2048
        && url.bytes().all(|byte| byte.is_ascii_graphic())
}

/// An HTTP server as the editor described it: v1 requires its list of headers (null for none),
/// v2 (`explicit`) only its name and address.
pub(super) fn http(value: Value, explicit: bool) -> Result<Server, &'static str> {
    if !explicit && value.get("headers").is_none() {
        return Err("invalid MCP server");
    }
    let Http { name, url, headers } =
        serde_json::from_value(value).map_err(|_private| "invalid MCP server")?;
    if !reachable(&url) {
        return Err("invalid MCP server address");
    }
    let headers =
        sent(headers.unwrap_or_default()).ok_or("MCP headers must be valid and unique")?;
    let transport = Transport::Http {
        address: url,
        headers,
    };
    Ok(Server {
        name,
        transport,
        plugin: None,
    })
}

/// `headers` as llx sends them, those the transport defines left out, as llx's own go: at most 32,
/// each a token named once (whatever its case) with a value of at most 8 KiB and no control
/// character but a tab. `None` when one that would be sent is not so.
pub(super) fn sent(headers: impl IntoIterator<Item = Variable>) -> Option<Vec<Variable>> {
    let headers: Vec<Variable> = (headers.into_iter())
        .filter(|header| {
            !OWN.split(' ')
                .any(|own| header.name.eq_ignore_ascii_case(own))
        })
        .collect();
    let mut seen = BTreeSet::new();
    let token = |c: char| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c);
    let fit = headers.len() <= 32
        && headers.iter().all(|header| {
            !header.name.is_empty()
                && header.name.chars().all(token)
                && header.value.len() <= 8 * 1024
                && !(header.value.chars()).any(|c| c.is_control() && c != '\t')
                && seen.insert(header.name.to_ascii_lowercase())
        });
    fit.then_some(headers)
}
