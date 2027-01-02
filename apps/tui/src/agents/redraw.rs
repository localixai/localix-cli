//! Full transcript replay (lane switch, Ctrl-O) and viewport-only tail reflow on terminal resize.

use ratatui::text::Line;

use super::heading;
use crate::app::App;
use crate::screen::Block;
use crate::views::{Redraw, SessionView};

impl App {
    /// The screen to be cleared and the session shown printed again from the top: at the next
    /// frame, once however often it is asked before it (lane switch).
    pub(crate) fn redraw(&mut self) {
        self.schedule_redraw(Redraw::Full);
    }

    /// Viewport-only redraw on terminal resize: reprints only the visible tail fitting inside the
    /// screen height without clearing or duplicating scrollback.
    pub(crate) fn redraw_tail(&mut self) {
        self.schedule_redraw(Redraw::Tail);
    }

    fn schedule_redraw(&mut self, kind: Redraw) {
        let Some(at) = self.views.find(&self.views.shown) else {
            return;
        };
        // A pending full lane switch wins over a resize within the same batch.
        let effective = match (self.views.replay, kind) {
            (Some(Redraw::Full), _) | (_, Redraw::Full) => Redraw::Full,
            _ => Redraw::Tail,
        };
        self.views.replay = Some(effective);
        self.views.stale = Some(effective);
        self.streamed.clear();
        if let Some(answer) = &mut self.views.sessions[at].writing {
            answer.replayed();
        }
        if let Some(worked) = &mut self.views.sessions[at].working {
            worked.replayed();
        }
    }

    /// The transcript of the session shown drawn again at the width now, when that was asked
    /// ([`App::redraw`] or [`App::redraw_tail`]), leaving `live_rows` for the live area on tail
    /// resize redraws.
    pub(crate) fn redrawn(&mut self, live_rows: usize) {
        let Some(kind) = self.views.stale.take() else {
            return;
        };
        let width = self.width;
        if kind == Redraw::Tail {
            let total_budget = self.height.saturating_sub(live_rows);
            // Trim any replayed streaming/worked answer chunks first so resizing mid-answer
            // never floods scrollback with duplicate lines.
            let streamed = std::mem::take(&mut self.streamed);
            let (kept_streamed, used_streamed) = trim_tail(&streamed, width, total_budget, false);
            self.streamed = kept_streamed;
            let remaining = total_budget.saturating_sub(used_streamed);
            self.pending = self.tail_blocks(width, remaining);
        } else {
            let view = self.shown();
            let mut blocks = vec![];
            if let Some(parent) = &view.parent {
                let parent = self.views.find(parent).map(|at| &self.views.sessions[at]);
                let parent = parent.map_or("", SessionView::title);
                blocks.push(heading(&view.name, parent).into());
            }
            blocks.extend(view.blocks.iter().map(|block| block.at(width)));
            self.pending = blocks;
        }
        // The question's own rows above the prompt went with the cleared screen/viewport.
        for asked in &mut self.questions {
            asked.printed = false;
        }
    }

    /// The visible tail of the current session that fits inside `budget`: keeps the last rows of a
    /// tall block crossing the top edge so long answers stay visible on resize without pushing
    /// duplicate lines into scrollback.
    fn tail_blocks(&self, width: usize, budget: usize) -> Vec<Block> {
        let view = self.shown();
        let (mut blocks, rows) = trim_tail(&view.blocks, width, budget, true);
        if blocks.len() == view.blocks.len()
            && rows + 2 <= budget
            && let Some(parent) = &view.parent
        {
            let parent = self.views.find(parent).map(|at| &self.views.sessions[at]);
            let parent = parent.map_or("", SessionView::title);
            blocks.insert(0, heading(&view.name, parent).into());
        }
        blocks
    }
}

/// Fit the trailing rows of `source` into at most `budget` terminal rows at `width`, returning the
/// trimmed blocks in order together with the exact terminal rows they occupy.
fn trim_tail(source: &[Block], width: usize, budget: usize, rerender: bool) -> (Vec<Block>, usize) {
    if budget == 0 || source.is_empty() {
        return (vec![], 0);
    }
    let mut blocks = vec![];
    let mut rows = 0usize;
    let mut next_chain: Option<String> = None;
    for block in source.iter().rev() {
        let left = budget.saturating_sub(rows);
        if left == 0 {
            break;
        }
        let mut rendered = match rerender {
            true => block.at(width),
            false => block.clone(),
        };
        let mut wrapped: Vec<Line<'static>> = rendered
            .lines
            .into_iter()
            .flat_map(|line| crate::wrap::fit(line, width))
            .collect();
        let joins_next = rendered.chain.is_some() && rendered.chain == next_chain;
        let gap = usize::from(!rendered.goes_on && !joins_next);
        let need = wrapped.len() + gap;
        if need > left {
            let keep = left.saturating_sub(gap);
            if keep > 0 {
                let drop = wrapped.len().saturating_sub(keep);
                wrapped.drain(..drop);
                rendered.lines = wrapped;
                if drop > 0 {
                    rendered.chain = None;
                }
                rows += keep + gap;
                blocks.push(rendered);
            } else if rows == 0
                && let Some(last) = wrapped.pop()
            {
                rendered.lines = vec![last];
                rendered.chain = None;
                rendered.goes_on = true;
                rows += 1;
                blocks.push(rendered);
            }
            break;
        }
        rows += need;
        rendered.lines = wrapped;
        next_chain.clone_from(&rendered.chain);
        blocks.push(rendered);
    }
    blocks.reverse();
    (blocks, rows)
}
