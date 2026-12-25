//! What reaches a run between its turns, from outside its own calls: what the person said while
//! it worked, what the work it started in the background came to. Whoever composes the run fills
//! it; the run reads it before each turn and does not end while something is still to come. It may
//! also know, without the model, that the run is over.

pub trait Inbox: Send + Sync {
    /// What came in since the last look, oldest first: each is said to the model as it is.
    fn take(&self) -> Vec<String>;
    /// Whether the run must not end yet: work it started has not answered.
    fn expecting(&self) -> bool;
    /// Wait until something comes in, nothing more is expected, or the run is stopped; what
    /// came in (nothing in the last two cases).
    fn wait(&self) -> Vec<String>;
    /// What the app has to say of the work once it has begun: said once in each goal's run, after
    /// its first calls, as a model minds best what it has just read. `None` for nothing.
    fn aside(&self) -> Option<String> {
        None
    }
    /// How it is known that what the run is for has come about, once it has: the run ends there,
    /// with the model's last words, and no turn is spent on having it say so, but where something
    /// has just come in, which the model reads first. `None` while it has not, and in most runs
    /// always: the model says when it is done.
    fn over(&self) -> Option<String> {
        None
    }
}
