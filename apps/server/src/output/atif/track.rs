//! The trajectory as it grows: the main agent's steps and each subagent's, and the document
//! they make (`trajectory.json`), its totals summed from the steps.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::schema::{
    AgentInfo, Call, FinalMetrics, Observed, SCHEMA_VERSION, Source, Step, TrajectoryDoc,
};

/// Everything the trajectory holds so far.
#[derive(Default)]
pub(super) struct State {
    /// Each snapshot's number: its own temporary file, so writers on two threads (agents) never
    /// write into one.
    pub(super) written: u64,
    pub(super) session: String,
    pub(super) model: String,
    /// The system prompt and the tools, as the main agent was given them.
    pub(super) system: String,
    pub(super) tools: Vec<Value>,
    /// How the run ended: `termination`.
    pub(super) end: Option<Value>,
    pub(super) root: Track,
    pub(super) subagents: BTreeMap<String, Track>,
}

/// One agent's steps.
#[derive(Default)]
pub(super) struct Track {
    pub(super) model: String,
    pub(super) pending_thought: Option<String>,
    pub(super) steps: Vec<Step>,
}

impl State {
    pub(super) fn track(&mut self, agent: &str) -> &mut Track {
        if agent.is_empty() {
            &mut self.root
        } else {
            self.subagents.entry(agent.to_string()).or_default()
        }
    }

    /// The trajectory id of subagent `name`.
    fn id_of(&self, name: &str) -> String {
        format!("{}/{name}", self.session)
    }

    pub(super) fn serialize(&self) -> serde_json::Result<String> {
        let subagent_trajectories: Vec<Value> = (self.subagents.iter())
            .filter_map(|(name, track)| {
                let id = self.id_of(name);
                let model = if track.model.is_empty() {
                    &self.model
                } else {
                    &track.model
                };
                let agent = AgentInfo {
                    name: crate::compose::APP.name,
                    version: crate::compose::APP.version,
                    model_name: model,
                    tool_definitions: &[],
                    extra: None,
                };
                serde_json::to_value(track.doc(&id, Some(&id), agent, vec![], None)).ok()
            })
            .collect();
        let agent = AgentInfo {
            name: crate::compose::APP.name,
            version: crate::compose::APP.version,
            model_name: if self.root.model.is_empty() {
                &self.model
            } else {
                &self.root.model
            },
            tool_definitions: &self.tools,
            extra: (!self.system.is_empty()).then(|| json!({"system_prompt": self.system})),
        };
        let extra = self.end.as_ref().map(|end| json!({"termination": end}));
        let doc = (self.root).doc(&self.session, None, agent, subagent_trajectories, extra);
        serde_json::to_string_pretty(&doc)
    }

    /// The result of an `agents` call that started a subagent, linked to its trajectory: a start
    /// says the agent's name in backquotes first (`agents/tool.rs`), and the agent's steps are
    /// recorded under that name as they come.
    pub(super) fn link(&self, result: &mut Observed) {
        let name = (result.content.strip_prefix("Started `"))
            .and_then(|rest| rest.split_once('`'))
            .map(|(name, _)| name);
        if let Some(name) = name.filter(|name| !name.is_empty()) {
            result.subagent_trajectory_ref = vec![json!({"trajectory_id": self.id_of(name)})];
        }
    }
}

impl Track {
    pub(super) fn push(&mut self, source: Source, message: &str) -> &mut Step {
        self.steps.push(Step {
            step_id: self.steps.len() + 1,
            timestamp: crate::clock::stamp(std::time::SystemTime::now()),
            source,
            model_name: None,
            message: message.to_string(),
            reasoning_content: None,
            tool_calls: vec![],
            observation: None,
            metrics: None,
            llm_call_count: None,
            extra: Map::new(),
        });
        let last = self.steps.len() - 1;
        &mut self.steps[last]
    }

    pub(super) fn last_agent(&mut self) -> Option<&mut Step> {
        self.steps
            .iter_mut()
            .rev()
            .find(|s| s.source == Source::Agent)
    }

    /// The last agent step, or one opened for what came before any turn.
    pub(super) fn agent_step(&mut self) -> &mut Step {
        if self.last_agent().is_none() {
            self.push(Source::Agent, "");
        }
        let at = (self.steps.iter()).rposition(|s| s.source == Source::Agent);
        &mut self.steps[at.unwrap_or_default()]
    }

    pub(super) fn call(&mut self, call: Call) {
        let step = self.agent_step();
        // A reply with calls ended to have them run.
        if step.extra.get("stop_reason") == Some(&json!("stop")) {
            step.extra.insert("stop_reason".into(), json!("tool_calls"));
        }
        step.tool_calls.push(call);
    }

    fn doc<'a>(
        &'a self,
        session_id: &'a str,
        trajectory_id: Option<&'a str>,
        agent: AgentInfo<'a>,
        subagent_trajectories: Vec<Value>,
        extra: Option<Value>,
    ) -> TrajectoryDoc<'a> {
        let (mut prompt, mut completion, mut cached, mut cost) = (0u64, 0u64, 0u64, 0.0f64);
        // Unknown as soon as one reply did not say it: a part would read as the whole.
        let mut reasoning = Some(0u64);
        for m in self.steps.iter().filter_map(|s| s.metrics.as_ref()) {
            prompt += m.prompt_tokens;
            completion += m.completion_tokens;
            cached += m.cached_tokens;
            cost += m.cost_usd.unwrap_or(0.0);
            let said = (m.extra.as_ref()).and_then(|e| e["reasoning_tokens"].as_u64());
            reasoning = reasoning.zip(said).map(|(sum, one)| sum + one);
        }
        TrajectoryDoc {
            schema_version: SCHEMA_VERSION,
            session_id,
            trajectory_id,
            agent,
            steps: &self.steps,
            final_metrics: FinalMetrics {
                total_prompt_tokens: prompt,
                total_completion_tokens: completion,
                total_cached_tokens: cached,
                total_cost_usd: (cost > 0.0).then_some(cost),
                total_steps: self.steps.len(),
                extra: (reasoning.filter(|_| completion > 0))
                    .map(|sum| serde_json::json!({"total_reasoning_tokens": sum})),
            },
            subagent_trajectories,
            extra,
        }
    }
}
