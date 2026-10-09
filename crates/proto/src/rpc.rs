use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Method, Notification};

#[derive(Debug, Clone, Serialize)]
pub struct Request<'a, P> {
    pub jsonrpc: &'static str,
    pub id: u64,
    pub method: &'a str,
    pub params: P,
}

impl<'a, P: Serialize> Request<'a, P> {
    pub fn new<M: Method<Params = P>>(id: u64, params: P) -> Request<'static, P> {
        Request {
            jsonrpc: "2.0",
            id,
            method: M::NAME,
            params,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RpcError {
    pub code: i32,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for RpcError {}

#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    Response {
        id: u64,
        result: Result<Value, RpcError>,
    },
    Notification {
        method: String,
        params: Value,
    },
}

#[derive(Deserialize)]
struct RawIncoming {
    jsonrpc: String,
    id: Option<Value>,
    method: Option<String>,
    #[serde(default)]
    params: Value,
    result: Option<Value>,
    error: Option<RpcError>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MalformedMessage(pub String);

impl std::fmt::Display for MalformedMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "malformed message: {}", self.0)
    }
}

impl std::error::Error for MalformedMessage {}

impl Incoming {
    pub fn parse(line: &str) -> Result<Self, MalformedMessage> {
        let raw: RawIncoming =
            serde_json::from_str(line).map_err(|e| MalformedMessage(e.to_string()))?;
        if raw.jsonrpc != "2.0" {
            return Err(MalformedMessage(format!("jsonrpc {:?}", raw.jsonrpc)));
        }
        match (raw.id, raw.method) {
            (None, Some(method)) => Ok(Incoming::Notification {
                method,
                params: raw.params,
            }),
            (Some(id), None) => {
                let id = id
                    .as_u64()
                    .ok_or_else(|| MalformedMessage(format!("id {id}")))?;
                let result = match (raw.result, raw.error) {
                    (_, Some(e)) => Err(e),
                    (Some(r), None) => Ok(r),
                    (None, None) => Ok(Value::Null),
                };
                Ok(Incoming::Response { id, result })
            }
            _ => Err(MalformedMessage("neither response nor notification".into())),
        }
    }

    pub fn notification<N: Notification>(&self) -> Option<Result<N::Params, serde_json::Error>> {
        match self {
            Incoming::Notification { method, params } if method == N::NAME => {
                Some(serde_json::from_value(params.clone()))
            }
            _ => None,
        }
    }
}
