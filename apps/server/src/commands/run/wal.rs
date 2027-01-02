//! Task WAL lifecycle for [`Rig`]: pre-task op replay and restore snapshots before `TaskBegin`,
//! workspace-switch resets after `TaskBegin`, and full-snapshot recovery on transient WAL write
//! errors before committing `TaskEnd`.

use agent::conversation::Conversation;
use contracts::history::{HistoryError, Turn};

use crate::compose::Rig;

impl Rig<'_> {
    /// Open a task in the WAL journal and record its `/rewind` checkpoint before `agent.run()`.
    /// Flushes pending pre-task ops (such as a failed `/rewind`), prior dirty recovery, and
    /// restore-repaired snapshots BEFORE `TaskBegin`, and workspace-switch resets RIGHT AFTER
    /// `TaskBegin` so interrupted prior-workspace tasks keep their partial answer (P1-A, P2-C,
    /// P2-D, P3 #2, P3 #3).
    pub(super) fn open_wal(&mut self, goal: &str) -> (u64, bool, (usize, usize)) {
        let at = self.conversation.as_ref().map_or(0, Conversation::place);
        let pre_len = self.conversation.as_ref().map_or(0, |c| c.messages().len());
        self.checkpoints.push(crate::checkpoints::Task {
            goal: goal.to_string(),
            at,
        });
        let task_id = self.session.turns.len() as u64 + 1;
        let opened = self.flush_pre_task_wal().and_then(|()| {
            self.meta
                .begin_task(task_id, goal, self.choice.model(), crate::clock::now())
        });
        let begin_failed = match opened {
            Ok(()) => false,
            Err(error) => {
                self.meta.mark_dirty(error.to_string());
                self.output
                    .note(&format!("llx: the session was not saved: {error}\n"));
                true
            }
        };
        if !begin_failed {
            if self.reset_wal {
                match self.meta.clear_conversation_checked() {
                    Ok(()) => self.reset_wal = false,
                    Err(error) => self.meta.mark_dirty(error.to_string()),
                }
            }
            let here = self.shared.workspace.root().display().to_string();
            let mode_name = self.mode.get().name().to_string();
            let lean = matches!(self.agent.rules, agent::agent::Rules::Lean);
            if self.session.mode != mode_name
                || self.session.lean != lean
                || self.session.conversation_workspace != here
            {
                self.session.mode.clone_from(&mode_name);
                self.session.lean = lean;
                self.session.conversation_workspace.clone_from(&here);
                self.meta.configure(&mode_name, lean, &here);
            }
            self.meta.checkpoint(goal, at);
        } else {
            let _ = (
                self.output.take_journal_error(),
                self.output.take_failed_steps(),
            );
        }
        (task_id, begin_failed, (at, pre_len))
    }

    fn flush_pre_task_wal(&mut self) -> Result<(), HistoryError> {
        self.meta.replay_failed_ops()?;
        // If an earlier task failed recovery, flush the full conversation before opening the next
        // `TaskBegin` so a crash mid-task never leaves a hole from the previous task (P3 #2).
        if self.meta.dirty_error().is_some()
            && !self.reset_wal
            && let Some(conv) = self.conversation.as_mut()
        {
            self.meta.recover_conversation(conv)?;
            conv.set_persisted(conv.messages().len());
            self.snapshot_wal = false;
            self.meta.clear_dirty();
        }
        if self.snapshot_wal
            && let Some(conv) = self.conversation.as_mut()
        {
            self.meta.replace_conversation_checked(conv)?;
            conv.set_persisted(conv.messages().len());
            self.snapshot_wal = false;
        }
        Ok(())
    }

    /// Commit the finished task to the session WAL journal and in-memory session. If any
    /// incremental write failed during the task, attempt a full snapshot recovery before writing
    /// `TaskEnd`; never commit `TaskEnd` over missing messages.
    pub(super) fn record(
        &mut self,
        task_id: u64,
        begin_failed: bool,
        (checkpoint_at, pre_len): (usize, usize),
        goal: &str,
        answer: &str,
        status: &str,
    ) {
        let turn = Turn {
            goal: goal.to_string(),
            answer: answer.to_string(),
            status: status.to_string(),
            at: crate::clock::now(),
            workspace: self.shared.workspace.root().display().to_string(),
            steps: self.output.take_steps(),
        };
        let obs_error = self.output.take_journal_error();
        let failed_steps = self.output.take_failed_steps();
        if let Some(why) = &obs_error {
            self.meta.mark_dirty(why.clone());
        }
        let unsaved = self
            .conversation
            .as_ref()
            .is_some_and(|c| c.persisted() < c.messages().len());
        if begin_failed
            || obs_error.is_some()
            || !failed_steps.is_empty()
            || self.meta.dirty_error().is_some()
            || unsaved
            || self.reset_wal
            || self.snapshot_wal
        {
            let recovered = self.recover_wal(
                task_id,
                begin_failed,
                (checkpoint_at, pre_len),
                goal,
                &turn,
                &failed_steps,
            );
            if let Err(error) = recovered {
                self.meta.mark_dirty(error.to_string());
                self.session.record(turn);
                self.session.turn_places.push(Some(checkpoint_at));
                self.output
                    .note(&format!("llx: the session was not saved: {error}\n"));
                return;
            }
            self.meta.clear_dirty();
        }
        if let Err(error) = self.meta.end_task(task_id, &mut self.session, turn) {
            self.output
                .note(&format!("llx: the session was not saved: {error}\n"));
        }
        self.session.turn_places.push(Some(checkpoint_at));
    }

    fn recover_wal(
        &mut self,
        task_id: u64,
        begin_failed: bool,
        (checkpoint_at, pre_len): (usize, usize),
        goal: &str,
        turn: &Turn,
        failed_steps: &[crate::output::FailedStep],
    ) -> Result<(), HistoryError> {
        self.meta.replay_failed_ops()?;
        // If pre-task `Replace` or dirty recovery failed before `TaskBegin`, write the pre-task
        // prefix BEFORE deferred `TaskBegin` so `start_place == checkpoint_at` (Round 5 P3 #2).
        if begin_failed
            && !self.reset_wal
            && pre_len > 0
            && (self.snapshot_wal || self.meta.dirty_error().is_some())
            && let Some(conv) = self.conversation.as_ref()
        {
            self.meta
                .replace_prefix_checked(conv, pre_len, checkpoint_at)?;
            self.snapshot_wal = false;
        }
        if begin_failed {
            self.meta
                .begin_task(task_id, goal, self.choice.model(), turn.at)?;
            if self.reset_wal {
                self.meta.clear_conversation_checked()?;
                self.reset_wal = false;
            }
            self.meta.checkpoint_checked(goal, checkpoint_at)?;
            for step in &turn.steps {
                self.meta.step_start_checked(task_id, "", step)?;
            }
        } else {
            if self.reset_wal {
                self.meta.clear_conversation_checked()?;
                self.reset_wal = false;
                // Clearing the conversation drops checkpoints recorded before the retry; restore
                // this task's checkpoint on disk (Round 5 P3 #4).
                self.meta.checkpoint_checked(goal, checkpoint_at)?;
            }
            for step in failed_steps {
                match step {
                    crate::output::FailedStep::Start(tid, cid, s) => {
                        self.meta.step_start_checked(*tid, cid, s)?;
                    }
                    crate::output::FailedStep::End(tid, cid, ms, failed) => {
                        self.meta.step_end_checked(*tid, cid, *ms, *failed)?;
                    }
                }
            }
        }
        let here = self.shared.workspace.root().display().to_string();
        let mode_name = self.mode.get().name().to_string();
        let lean = matches!(self.agent.rules, agent::agent::Rules::Lean);
        self.session.mode.clone_from(&mode_name);
        self.session.lean = lean;
        self.session.conversation_workspace.clone_from(&here);
        self.meta.configure_checked(&mode_name, lean, &here)?;
        if let Some(conv) = self.conversation.as_mut() {
            self.meta.recover_conversation(conv)?;
            conv.set_persisted(conv.messages().len());
            self.snapshot_wal = false;
        }
        Ok(())
    }
}
