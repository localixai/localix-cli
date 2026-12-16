//! The settings on the wire: what a session's responses carry (its config options, and v1's
//! modes or v2's commands), `session/set_config_option` and v1's `session/set_mode`, and a mode
//! a `/mode` command switched to, told once its turn ends. v1 keeps its modes and the `mode`
//! option in step: a change through either is told through the other.

use serde::Deserialize;
use serde_json::{Value, json};

use super::config::{Change, MODE};
use super::rpc::{self, Error};
use super::wire::Version;
use super::{Connection, Served, commands};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetOption {
    session_id: String,
    config_id: String,
    /// The value's type: v2's `"id"` for a select (required), v1's none for one; `"boolean"` for
    /// a boolean option, which llx has none of. Read as it is written, whatever it is.
    #[serde(rename = "type")]
    kind: Option<Value>,
    value: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetMode {
    session_id: String,
    mode_id: String,
}

impl Connection {
    /// What `session`'s new, load and resume responses carry beside their own fields.
    pub(super) fn settled(&self, session: &str, version: Version) -> Value {
        let Some(lane) = self.lanes.get(session) else {
            return json!({});
        };
        let options = lane.settings.options(version);
        match version {
            Version::V1 => json!({"configOptions":options,"modes":lane.settings.modes()}),
            Version::V2 => {
                json!({"configOptions":options,"availableCommands":commands::available(version)})
            }
        }
    }

    /// v1's commands, told once the client knows the session (v2's are in the response).
    pub(super) fn offer_commands(&mut self, session: &str, version: Version) -> Served {
        if version == Version::V1 {
            let update = json!({"sessionUpdate":"available_commands_update",
                "availableCommands":commands::available(version)});
            self.update(session, &update)?;
        }
        Ok(())
    }

    /// `session/set_config_option`.
    pub(super) fn set_option(&mut self, id: &Value, params: Value, version: Version) -> Served {
        let before = (params.get("sessionId").and_then(Value::as_str))
            .and_then(|session| self.lanes.get(session))
            .map(|lane| lane.settings.options(version));
        let result = rpc::params::<SetOption>(params).and_then(|set| {
            // Every option llx offers is a select (v2 session-config-options: another `type`,
            // or one that does not match, is refused and changes nothing). v1's schema reads a
            // missing `type`, or one it does not know with a string, as a value's id.
            let kind = set.kind.as_ref().and_then(Value::as_str);
            let select = match version {
                Version::V1 => kind != Some("boolean"),
                Version::V2 => kind == Some("id"),
            };
            if !select {
                return Err(Error::params(
                    "the value's type is not its option's: a select's",
                ));
            }
            let value = (set.value.as_str())
                .ok_or_else(|| Error::params("value must be one of the option's values"))?;
            self.change(&set.session_id, &set.config_id, value)
                .map(|change| (set.session_id, set.config_id, change))
        });
        let (session, option) = match result {
            Ok((session, option, _)) => (session, option),
            Err(error) => return self.reply(id, Err(error)),
        };
        let options = self.lanes[&session].settings.options(version);
        // The duplicate of the change goes before the response (v2 session-config-options).
        if version == Version::V2 && before.as_ref() != Some(&options) {
            let update = json!({"sessionUpdate":"config_option_update","configOptions":options});
            self.update(&session, &update)?;
        }
        self.reply(id, Ok(json!({"configOptions":options})))?;
        if option == MODE && version == Version::V1 {
            let mode = self.lanes[&session].settings.mode();
            let update = json!({"sessionUpdate":"current_mode_update","currentModeId":mode});
            self.update(&session, &update)?;
        }
        Ok(())
    }

    /// v1's `session/set_mode`.
    pub(super) fn set_mode(&mut self, id: &Value, params: Value) -> Served {
        let result = rpc::params::<SetMode>(params).and_then(|set| {
            self.change(&set.session_id, MODE, &set.mode_id)
                .map(|_| set)
        });
        match result {
            Ok(set) => {
                self.reply(id, Ok(json!({})))?;
                let options = self.lanes[&set.session_id].settings.options(Version::V1);
                let update =
                    json!({"sessionUpdate":"config_option_update","configOptions":options});
                self.update(&set.session_id, &update)
            }
            Err(error) => self.reply(id, Err(error)),
        }
    }

    fn change(&mut self, session: &str, option: &str, value: &str) -> rpc::Result<Change> {
        let lane = (self.lanes.get_mut(session)).ok_or_else(|| Error::missing(session))?;
        // A value is one the option offers, exactly as offered (v2 session-config-options).
        if !lane.settings.offers(option, value) {
            let why = format!("{value:?} is not one of the values the option {option} offers");
            return Err(Error::params(why));
        }
        let change = lane.settings.set(option, value)?;
        // The session's choice changes only once its worker took it: a refusal changes nothing.
        if let Change::Choice(choice) = &change {
            lane.choose(choice.clone()).map_err(Error::internal)?;
            lane.settings.chosen(choice.clone());
        }
        lane.settings.told();
        Ok(change)
    }

    /// A mode `/mode` switched to in `session`'s turn, told the client.
    pub(super) fn mode_moved(&mut self, session: &str, version: Version) -> Served {
        let Some(lane) = self.lanes.get_mut(session) else {
            return Ok(());
        };
        if !lane.settings.moved() {
            return Ok(());
        }
        let options = lane.settings.options(version);
        let mode = lane.settings.mode();
        if version == Version::V1 {
            let update = json!({"sessionUpdate":"current_mode_update","currentModeId":mode});
            self.update(session, &update)?;
        }
        let update = json!({"sessionUpdate":"config_option_update","configOptions":options});
        self.update(session, &update)
    }
}
