//! A v1 prompt keeps its RPC open until the turn ends. A v2 prompt acknowledges insertion and
//! reports completion through a session update instead. Both use the same worker and queue.

use serde_json::{Value, json};

use super::Served;
use super::rpc::{self, Error};
use super::transport::Pipe;
use super::wire::Version;

pub(super) enum Turn {
    V1(Vec<Value>),
    V2,
}

#[derive(Clone, Copy)]
pub(super) enum Stop<'a> {
    End,
    Cancelled,
    MaxTurns,
    Failed(&'a str),
}

impl Turn {
    pub(super) fn start(
        version: Version,
        pipe: &mut Pipe,
        requests: Vec<Value>,
        message: &str,
    ) -> Result<Self, crate::error::Failure> {
        match version {
            Version::V1 => Ok(Self::V1(requests)),
            Version::V2 => {
                for request in requests {
                    pipe.write(&rpc::response(&request, Ok(json!({"messageId":message}))))?;
                }
                Ok(Self::V2)
            }
        }
    }

    pub(super) fn holds(&self, request: &Value) -> bool {
        match self {
            Self::V1(requests) => requests.contains(request),
            Self::V2 => false,
        }
    }

    pub(super) fn finish(self, pipe: &mut Pipe, session: &str, stop: Stop<'_>) -> Served {
        match self {
            Self::V1(requests) => {
                for id in requests {
                    pipe.write(&rpc::response(&id, stop.response()))?;
                }
                Ok(())
            }
            Self::V2 => {
                let mut update = json!({"sessionUpdate":"state_update","state":"idle",
                    "stopReason":stop.reason()});
                if let Stop::Failed(why) = stop {
                    update["error"] = Error::internal(why).into_value();
                }
                pipe.write(&rpc::update(session, &update))
            }
        }
    }
}

impl Stop<'_> {
    fn reason(&self) -> &'static str {
        match self {
            Self::End => "end_turn",
            Self::Cancelled => "cancelled",
            Self::MaxTurns => "max_turn_requests",
            Self::Failed(_) => "error",
        }
    }

    pub(super) fn response(&self) -> rpc::Result {
        match self {
            Self::Failed(why) => Err(Error::internal(why)),
            Self::End | Self::Cancelled | Self::MaxTurns => Ok(json!({"stopReason":self.reason()})),
        }
    }
}
