//! A hook event's handlers run (§7.3.3, G6): each a fresh process of its plugin's, in its root,
//! with no shell between, `PLUGIN_ROOT` and `PLUGIN_DATA` set last, one JSON object on its stdin
//! and then its end, its stdout read as it comes and its stderr dropped, killed with all it started
//! at the deadline (R10). The handlers of one event run at once, and every one is waited for.

use std::time::Duration;

use ::plugins::answer::{self, Answer};
use ::plugins::{Check, Event, Handler, Plugin, Program};
use serde_json::Value;

/// How long a handler may take: past it, it is killed, and its run failed.
const WAIT: Duration = Duration::from_secs(60);

/// Every handler of `event` in `plugins` given `input`; their answers, in the plugins' order.
pub(super) fn all(
    plugins: &[Plugin],
    event: Event,
    input: &Value,
    check: &dyn Check,
    stop: &(dyn Fn() -> bool + Sync),
) -> Vec<Answer> {
    let handlers: Vec<(&Plugin, &Handler)> = (plugins.iter())
        .flat_map(|plugin| (plugin.handlers.iter()).map(move |handler| (plugin, handler)))
        .filter(|(_, (on, _))| *on == event)
        .map(|(plugin, (_, handler))| (plugin, handler))
        .collect();
    let mut bytes = serde_json::to_vec(input).unwrap_or_default();
    bytes.push(b'\n');
    if let [(plugin, handler)] = handlers.as_slice() {
        return vec![one(plugin, handler, event, &bytes, check, stop)];
    }
    std::thread::scope(|scope| {
        // Every handler starts before any is waited for.
        let mut started = Vec::with_capacity(handlers.len());
        for (plugin, handler) in &handlers {
            let thread = std::thread::Builder::new().name("llx-hook".into());
            let bytes = &bytes;
            started.push(thread.spawn_scoped(scope, move || {
                one(plugin, handler, event, bytes, check, stop)
            }));
        }
        (started.into_iter())
            .map(
                |started| match started.map(std::thread::ScopedJoinHandle::join) {
                    Ok(Ok(answer)) => answer,
                    Ok(Err(_panicked)) => Answer::Failed("the handler's thread failed".into()),
                    Err(error) => Answer::Failed(format!("no thread to run it: {error}")),
                },
            )
            .collect()
    })
}

/// `handler` of `plugin` run with `input`: what it answered.
fn one(
    plugin: &Plugin,
    handler: &Handler,
    event: Event,
    input: &[u8],
    check: &dyn Check,
    stop: &dyn Fn() -> bool,
) -> Answer {
    let mut command = match &handler.program {
        Program::Bare(name) => tools::shell::led(name),
        Program::At(path) => tools::shell::led(path),
    };
    command
        .args(&handler.args)
        .current_dir(&plugin.root)
        .env("PLUGIN_ROOT", &plugin.root)
        .env("PLUGIN_DATA", &plugin.data);
    let answer = match tools::shell::fed(command, Some(input), WAIT, stop) {
        Ok(stdout) => answer::read(event, &stdout, check),
        Err(why) => Answer::Failed(format!("it {why}")),
    };
    if let Answer::Failed(why) = &answer {
        log::warn!(
            "plugin {}: a {} handler failed: {why}",
            plugin.name,
            event.name()
        );
    }
    answer
}
