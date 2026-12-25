//! Versioned JSON messages: one request and one response per line.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const PROTOCOL_VERSION: u32 = 1;
pub const MAX_MESSAGE: u64 = 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Request {
    pub version: u32,
    #[serde(default)]
    pub request_id: String,
    pub command: String,
    #[serde(default)]
    pub payload: Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Response {
    pub version: u32,
    pub request_id: String,
    #[serde(flatten)]
    pub outcome: Outcome,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum Outcome {
    Ok { result: Value },
    Error { error: String },
}

impl Request {
    pub fn new(command: &str, payload: Value) -> Self {
        Self { version: PROTOCOL_VERSION, request_id: "1".into(), command: command.into(), payload }
    }
}

/// Decodes one line, runs `handle` and encodes the answer. Never fails: errors become responses.
pub fn serve(line: &[u8], handle: impl FnOnce(&str, Value) -> anyhow::Result<Value>) -> Vec<u8> {
    let (request_id, result) = match serde_json::from_slice::<Request>(line) {
        Err(e) => (String::new(), Err(anyhow::anyhow!("malformed request: {e}"))),
        Ok(r) if r.version != PROTOCOL_VERSION => {
            (r.request_id, Err(anyhow::anyhow!("unsupported protocol version {}", r.version)))
        }
        Ok(r) => (r.request_id, handle(&r.command, r.payload)),
    };
    let outcome = match result {
        Ok(result) => Outcome::Ok { result },
        Err(e) => Outcome::Error { error: format!("{e:#}") },
    };
    let response = Response { version: PROTOCOL_VERSION, request_id, outcome };
    let mut out = serde_json::to_vec(&response).expect("responses are always serialisable");
    out.push(b'\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(line: &str) -> Value {
        let out = serve(line.as_bytes(), |c, p| {
            anyhow::ensure!(c == "echo", "unknown command");
            Ok(p)
        });
        serde_json::from_slice(&out).unwrap()
    }

    #[test]
    fn roundtrip() {
        let r = run(r#"{"version":1,"request_id":"x","command":"echo","payload":{"a":1}}"#);
        assert_eq!(r["status"], "ok");
        assert_eq!(r["request_id"], "x");
        assert_eq!(r["result"]["a"], 1);
        assert_eq!(run("garbage")["status"], "error");
        assert_eq!(run(r#"{"version":9,"command":"echo"}"#)["status"], "error");
        assert_eq!(run(r#"{"version":1,"command":"nope"}"#)["error"], "unknown command");
    }
}
