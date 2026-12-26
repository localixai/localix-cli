//! How a model's level goes out over chat completions, where the host takes no `reasoning` object: the
//! catalog says which a model takes, and the wire writes it.

/// The field a host turns thinking on and off with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toggle {
    /// `thinking: {"type": "enabled" | "disabled"}`.
    Thinking,
    /// `enable_thinking: true | false`.
    EnableThinking,
}

/// How a model's level goes out over chat completions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    /// Every level by name (`none` is off).
    Named,
    /// On and off by the toggle alone: the model names no level.
    Toggled(Toggle),
    /// Its levels by name, off by the toggle: it names no `none`.
    NamedOrOff(Toggle),
}
