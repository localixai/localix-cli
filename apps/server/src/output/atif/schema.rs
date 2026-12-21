//! ATIF-v1.6 wire types serialized into `trajectory.json`, with the fields a reviewer's scanner
//! reads (`atif-scan`): each step's reasoning tokens apart, why each reply ended, the run's end.

use serde::Serialize;
use serde_json::Value;

pub(super) const SCHEMA_VERSION: &str = "ATIF-v1.6";

#[derive(Serialize)]
pub(super) struct TrajectoryDoc<'a> {
    pub(super) schema_version: &'static str,
    pub(super) session_id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) trajectory_id: Option<&'a str>,
    pub(super) agent: AgentInfo<'a>,
    pub(super) steps: &'a [Step],
    pub(super) final_metrics: FinalMetrics,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) subagent_trajectories: Vec<Value>,
    /// How the run ended (`termination`: its status, its exit code, an error's type and words).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) extra: Option<Value>,
}

#[derive(Serialize)]
pub(super) struct AgentInfo<'a> {
    pub(super) name: &'static str,
    pub(super) version: &'static str,
    pub(super) model_name: &'a str,
    /// The tools as they go with every request.
    #[serde(skip_serializing_if = "<[Value]>::is_empty")]
    pub(super) tool_definitions: &'a [Value],
    /// What the model is given before its goal: the system prompt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) extra: Option<Value>,
}

/// Who a step is from, as ATIF names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Source {
    System,
    User,
    Agent,
}

#[derive(Serialize)]
pub(super) struct Step {
    pub(super) step_id: usize,
    pub(super) timestamp: String,
    pub(super) source: Source,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) model_name: Option<String>,
    pub(super) message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) reasoning_content: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) tool_calls: Vec<Call>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) observation: Option<Observation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) metrics: Option<Metrics>,
    /// One model request per agent step.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) llm_call_count: Option<u32>,
    /// An agent step's `stop_reason` and `provider`; a system step's `origin`, or the
    /// `context_management` of an elision.
    #[serde(skip_serializing_if = "serde_json::Map::is_empty")]
    pub(super) extra: serde_json::Map<String, Value>,
}

#[derive(Serialize)]
pub(super) struct Call {
    pub(super) tool_call_id: String,
    pub(super) function_name: String,
    pub(super) arguments: Value,
}

#[derive(Serialize)]
pub(super) struct Observation {
    pub(super) results: Vec<Observed>,
}

#[derive(Serialize)]
pub(super) struct Observed {
    pub(super) source_call_id: String,
    pub(super) content: String,
    /// The agents an `agents` call started, by their trajectories' ids.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) subagent_trajectory_ref: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) extra: Option<Value>,
}

#[derive(Serialize)]
pub(super) struct Metrics {
    pub(super) prompt_tokens: u64,
    pub(super) completion_tokens: u64,
    /// Zero included: a step without it reads as one whose cache is unknown.
    pub(super) cached_tokens: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) cost_usd: Option<f64>,
    /// `reasoning_tokens`, of `completion_tokens`, where the provider counts them apart.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) extra: Option<Value>,
}

#[derive(Serialize)]
pub(super) struct FinalMetrics {
    pub(super) total_prompt_tokens: u64,
    pub(super) total_completion_tokens: u64,
    pub(super) total_cached_tokens: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) total_cost_usd: Option<f64>,
    pub(super) total_steps: usize,
    /// `total_reasoning_tokens`, where every reply counted its thought apart.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) extra: Option<Value>,
}
