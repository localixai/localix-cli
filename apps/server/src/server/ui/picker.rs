//! [`Picker`] and [`Lines`] over [`Ui`]: `/login`, `/model`, `/autocompact` and `/rewind` steps
//! in the interface, each reply validated against what was offered so out-of-range answers cancel.

use protocol::{Adjustment, Asked, Group, Reply};

use super::{DONE_POLL, Ui};
use crate::picker::{Item, Lines, Picker};

impl Picker for Ui {
    fn pick(&mut self, title: &str, items: &[Item]) -> Option<usize> {
        let (options, marked) = rows(items);
        let asked = Asked::Choose {
            title: title.into(),
            options,
            marked,
        };
        match self.ask(asked, None) {
            Some(Reply::Choice(picked)) => picked.filter(|&at| at < items.len()),
            _ => None,
        }
    }

    fn pick_along(
        &mut self,
        title: &str,
        notes: &[String],
        stops: &[Item],
        ways: &[Item],
    ) -> Option<(usize, usize)> {
        let offered = |&(stop, way): &(usize, usize)| stop < stops.len() && way < ways.len();
        let ((stops, marked), (ways, way)) = (rows(stops), rows(ways));
        let asked = Asked::Scale {
            title: title.into(),
            notes: notes.to_vec(),
            stops,
            marked,
            ways,
            way,
        };
        match self.ask(asked, None) {
            Some(Reply::Adjusted(picked)) => picked.filter(offered),
            _ => None,
        }
    }

    fn pick_adjustable(
        &mut self,
        title: &str,
        items: &[Item],
        adjustments: &[Adjustment],
        groups: &[Group],
    ) -> Option<(usize, usize)> {
        let (options, marked) = rows(items);
        let asked = Asked::ChooseAdjustable {
            title: title.into(),
            options,
            marked,
            adjustments: adjustments.to_vec(),
            groups: groups.to_vec(),
        };
        let offered = |&(at, value): &(usize, usize)| {
            let values = adjustments
                .get(at)
                .map_or(0, |adjustment| adjustment.values.len());
            at < items.len() && value < values.max(1)
        };
        match self.ask(asked, None) {
            Some(Reply::Adjusted(picked)) => picked.filter(offered),
            _ => None,
        }
    }
}

impl Lines for Ui {
    fn secret(&mut self, prompt: &str) -> Option<String> {
        self.typed(prompt, true, None)
    }

    fn line_until(&mut self, prompt: &str, done: &dyn Fn() -> bool) -> Option<String> {
        self.typed(prompt, false, Some((done, DONE_POLL)))
    }
}

/// The rows a choice offers (a label and a note each), and the one marked.
fn rows(items: &[Item]) -> (Vec<(String, String)>, Option<usize>) {
    let options = items
        .iter()
        .map(|item| (item.label.clone(), item.detail.clone()))
        .collect();
    (options, items.iter().position(|item| item.marked))
}
