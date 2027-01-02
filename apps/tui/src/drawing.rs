//! The interface's thread: it takes what came (the server's frames, the terminal's keys), sends
//! what the person did as commands and replies, and draws, until the session is over.

use std::io;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use crate::client::Client;
use protocol::{Command, Done, Event};
use ratatui::text::Line;

use super::app::{Action, App};
use super::event::{Input, Out};
use super::screen::Screen;
use super::{live, style, terminal};

/// How often the live area is redrawn while something runs (the spinner's frame).
pub(super) const FRAME: Duration = Duration::from_millis(80);
/// How long the interface waits for input while a short countdown or watch is active.
const IDLE: Duration = Duration::from_secs(1);
/// How long the interface waits when completely idle (no animation, no watch, no countdown).
const DEEP_IDLE: Duration = Duration::from_secs(5);
/// Maximum queued inputs drained per frame so floods never starve rendering or Ctrl-C.
const MAX_BATCH: usize = 256;
/// How long a command the person waits on may take.
pub(super) const ANSWER: Duration = Duration::from_secs(5);
/// Characters that came at once and are taken for a paste: a terminal that does not mark pastes
/// (Terminal.app's drag, by common report) sends a dropped path as keys, more at once than a
/// person types; its paths become marks then, not only at Enter.
const BURST: usize = 4;

/// What the interface needs beside its state: the server, and how to end at once.
pub(super) struct Seat {
    pub client: Client,
    /// Ctrl-C twice: the process ends now.
    pub quit_now: fn() -> !,
}

/// The terminal as frames are drawn on it.
type Terminal = Screen<Box<dyn io::Write>>;

/// Runs until the session is over; what to say once the terminal is given back.
pub(super) fn draw(mut app: App, inbox: &Receiver<Input>, seat: &Seat) -> Vec<Line<'static>> {
    let mut screen = Screen::new(terminal::out(), style::colour_on(&io::stdout()));
    let mut over = false;
    let mut shown = None;
    while !over {
        let wait = if app.moving() {
            FRAME
        } else if app.watching.is_some()
            || app.quitting.is_some()
            || app.escaped.is_some()
            || app.settling.is_some()
        {
            IDLE
        } else {
            DEEP_IDLE
        };
        let first = match inbox.recv_timeout(wait) {
            Ok(input) => Some(input),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        // Everything that came at once is drawn once (bounded per frame so floods never starve
        // rendering or stop keys).
        let mut typed = 0;
        for input in first.into_iter().chain(inbox.try_iter()).take(MAX_BATCH) {
            if let Input::Key(key) = &input
                && matches!(key.code, crossterm::event::KeyCode::Char(_))
            {
                typed += 1;
            }
            let action = app.input(input, Instant::now());
            over |= act(action, &mut app, &mut screen, &mut shown, seat);
            flush(&mut app, &seat.client);
            if over {
                break;
            }
        }
        if typed >= BURST && app.questions.is_empty() {
            app.adopt_paths();
        }
        let now = Instant::now();
        app.poll(now);
        app.write_frame(now);
        flush(&mut app, &seat.client);
        render_tick(&mut app, &mut screen, &mut shown, over, now);
    }
    let _ = screen.clear();
    match app.left {
        true => app.farewell(),
        false => vec![],
    }
}

/// Apply any pending viewport/full reset and draw one frame when history or live content changed.
pub(crate) fn render_tick<W: io::Write>(
    app: &mut App,
    screen: &mut Screen<W>,
    shown: &mut Option<(Vec<Line<'static>>, Option<super::screen::Cursor>)>,
    over: bool,
    now: Instant,
) {
    if let Some(clear_scrollback) = app.take_replay_clear() {
        let _ = match clear_scrollback {
            true => screen.reset(),
            false => screen.reset_viewport(),
        };
        // The screen was cleared; force the live frame to redraw even if unchanged.
        *shown = None;
    }
    let drawn = match over {
        true => (vec![], None),
        false => live::render(app, now),
    };
    let live_rows: usize = drawn
        .0
        .iter()
        .map(|line| super::wrap::fit(line.clone(), app.width).len())
        .sum();
    let history = app.take_history_for(live_rows);
    // An idle tick or a key that changed nothing draws nothing.
    if history.blocks.is_empty() && shown.as_ref() == Some(&drawn) {
        return;
    }
    let _ = screen.frame(history, &drawn.0, drawn.1, app.height, app.width);
    *shown = Some(drawn);
}

/// What the person asked for that the interface cannot do itself; whether the session is over.
fn act(
    action: Option<Action>,
    app: &mut App,
    screen: &mut Terminal,
    shown: &mut Option<(Vec<Line<'static>>, Option<super::screen::Cursor>)>,
    seat: &Seat,
) -> bool {
    match action {
        Some(Action::Stop(session)) => stop(screen, app, seat, session),
        Some(Action::Editor) => {
            let _ = screen.clear();
            let text = terminal::editor(&app.composer.text());
            // Notepad ends its lines as Windows does.
            let text = super::composer::cleaned(&text);
            app.composer.set(text.trim_end_matches('\n'));
            if let Ok((width, height)) = crossterm::terminal::size()
                && width > 0
                && height > 0
            {
                app.input(Input::Resize(width, height), Instant::now());
            }
            *shown = None;
        }
        Some(Action::Suspend) => {
            let _ = screen.clear();
            terminal::suspend();
            // The window may have been resized meanwhile, and the live area is drawn again.
            if let Ok((width, height)) = crossterm::terminal::size() {
                app.input(Input::Resize(width, height), Instant::now());
            }
            *shown = None;
        }
        Some(Action::Clipboard) => match super::attach::clipboard(&app.pasted) {
            Ok((Some(path), _)) => app.composer.attach(path),
            Ok((None, text)) => {
                app.input(Input::Paste(text), Instant::now());
            }
            Err(why) => {
                app.event(Event::Note(why), Instant::now());
            }
        },
        Some(Action::Copy(text)) => {
            app.event(Event::Note(super::clipboard::copy(&text)), Instant::now());
        }
        // Every lane is stopped, its prompt given nothing; the server waits for them.
        Some(Action::QuitNow) => {
            app.leave();
            app.outbox.push(Out::Call(Command::QuitAll));
        }
        Some(Action::Quit) => app.leave(),
        Some(Action::Over) => return true,
        None => {}
    }
    false
}

/// What the interface has to send, in order.
fn flush(app: &mut App, client: &Client) {
    for out in app.outbox.drain(..) {
        match out {
            Out::Call(command) => client.send(command),
            Out::Reply(id, reply) => client.reply(id, reply),
        }
    }
}

/// Stop the task; asked a second time, quit at once, as Ctrl-C twice does outside the interface.
fn stop(screen: &mut Terminal, app: &mut App, seat: &Seat, session: String) {
    let asked = seat.client.call(Command::Interrupt { session }, ANSWER);
    if matches!(asked, Some(Done::Interrupted { again: true })) {
        let history = app.take_history();
        let _ = screen.frame(history, &[], None, app.height, app.width);
        let _ = screen.clear();
        terminal::restore();
        terminal::say(&app.farewell());
        (seat.quit_now)();
    }
}
