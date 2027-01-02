//! CI runner output sanitization: keeps untrusted text on stderr from being read as workflow
//! commands by GitHub Actions.

use std::borrow::Cow;

/// What reads the trace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Runner {
    Plain,
    /// GitHub Actions takes a line that begins `::` or `##[` as a workflow command, on either
    /// stream. Only the trace on stderr is guarded: stdout stays byte-exact for pipes.
    GitHub,
}

impl Runner {
    pub(super) fn here() -> Self {
        match std::env::var("GITHUB_ACTIONS").as_deref() {
            Ok("true") => Self::GitHub,
            _ => Self::Plain,
        }
    }

    /// `text` as this runner may read it: on GitHub, a zero-width space breaks each command's
    /// opening, which leaves what a person reads the same.
    pub(super) fn inert(self, text: &str) -> Cow<'_, str> {
        match self {
            Self::Plain => Cow::Borrowed(text),
            Self::GitHub => text
                .split_inclusive('\n')
                .map(|line| {
                    let body = line.trim_start();
                    let (indent, _) = line.split_at(line.len() - body.len());
                    if body.starts_with("::") || body.starts_with("##[") {
                        let (first, rest) = body.split_at(1);
                        format!("{indent}{first}\u{200b}{rest}")
                    } else {
                        line.to_string()
                    }
                })
                .collect(),
        }
    }
}
