//! Model Context Protocol server over stdio: JSON-RPC 2.0, one message per line.
//!
//! Every operation of [`theta_api`] is one tool. Nothing but protocol messages is
//! written to the output; diagnostics go to stderr.

use crate::{run_operation, Failure};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

/// Protocol revisions this server speaks, newest first.
const PROTOCOL_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

/// Serves until `input` ends. Tool calls run on their own threads, so a long solve
/// does not delay the answer to a later message; replies are matched by id. A call the client takes back
/// (`notifications/cancelled`) stops and is not answered.
pub fn serve<R: BufRead, W: Write + Send>(input: R, output: W) -> io::Result<()> {
    let output = Mutex::new(output);
    let send = |message: &Value| -> io::Result<()> {
        let mut out = output
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        writeln!(out, "{message}")?;
        out.flush()
    };
    let calls = Calls::default();
    thread::scope(|scope| {
        // Lines as bytes: one that is not UTF-8 gets a parse error, as any other bad line, instead of ending the server.
        for line in input.split(b'\n') {
            let line = line?;
            if line.trim_ascii().is_empty() {
                continue;
            }
            match serde_json::from_slice::<Value>(&line) {
                Err(e) => send(&error(
                    Value::Null,
                    PARSE_ERROR,
                    format!("parse error: {e}"),
                ))?,
                // JSON-RPC batch (part of the 2025-03-26 revision only).
                Ok(Value::Array(batch)) if !batch.is_empty() => {
                    let replies: Vec<Value> = batch.iter().filter_map(|message| handle(message, &Arc::default())).collect();
                    if !replies.is_empty() {
                        send(&Value::Array(replies))?;
                    }
                }
                Ok(message) if message["method"] == "tools/call" && message.get("id").is_some() => {
                    let (send, calls) = (&send, &calls);
                    let id = message["id"].clone();
                    let taken_back = calls.begin(&id);
                    scope.spawn(move || {
                        let reply = handle(&message, &taken_back);
                        calls.end(&id);
                        if let Some(reply) = reply.filter(|_| !taken_back.load(Ordering::Relaxed)) {
                            // A failed write means the client is gone; the read loop will see that too.
                            let _ = send(&reply);
                        }
                    });
                }
                Ok(message) => {
                    if let Ok(TakenBack::Cancelled { request_id }) = TakenBack::deserialize(&message) {
                        calls.take_back(&request_id);
                    }
                    if let Some(reply) = handle(&message, &Arc::default()) {
                        send(&reply)?;
                    }
                }
            }
        }
        Ok(())
    })
}

/// The notice that the client wants a call no longer.
#[derive(Deserialize)]
#[serde(tag = "method", content = "params")]
enum TakenBack {
    #[serde(rename = "notifications/cancelled", rename_all = "camelCase")]
    Cancelled { request_id: Value },
}

/// The tool calls at work, by their id as the client wrote it, each with the flag that stops it.
#[derive(Default)]
struct Calls(Mutex<HashMap<String, Arc<AtomicBool>>>);

impl Calls {
    fn all(&self) -> MutexGuard<'_, HashMap<String, Arc<AtomicBool>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn begin(&self, id: &Value) -> Arc<AtomicBool> {
        self.all().entry(id.to_string()).or_default().clone()
    }

    fn take_back(&self, id: &Value) {
        if let Some(call) = self.all().get(&id.to_string()) {
            call.store(true, Ordering::Relaxed);
        }
    }

    fn end(&self, id: &Value) {
        self.all().remove(&id.to_string());
    }
}

fn error(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message.into()}})
}

/// Handles one message. Notifications and responses get no reply. `taken_back` stops a tool call.
fn handle(message: &Value, taken_back: &Arc<AtomicBool>) -> Option<Value> {
    let id = message.get("id").cloned();
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        // A response to a request of ours (we send none) is ignored; anything else is malformed.
        let is_response = message.get("result").is_some() || message.get("error").is_some();
        return (!is_response).then(|| {
            error(
                id.unwrap_or(Value::Null),
                INVALID_REQUEST,
                "not a JSON-RPC request",
            )
        });
    };
    let id = id?;
    let empty = json!({});
    let params = message.get("params").unwrap_or(&empty);
    let result = match method {
        "initialize" => Ok(initialize(params)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tools()})),
        "tools/call" => call_tool(params, taken_back),
        _ => Err((METHOD_NOT_FOUND, format!("method not found: {method}"))),
    };
    Some(match result {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err((code, message)) => error(id, code, message),
    })
}

fn initialize(params: &Value) -> Value {
    // Answer with the client's revision when we speak it, otherwise with our newest.
    let requested = params.get("protocolVersion").and_then(Value::as_str);
    let version = PROTOCOL_VERSIONS
        .iter()
        .find(|v| Some(**v) == requested)
        .unwrap_or(&PROTOCOL_VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": {"tools": {"listChanged": false}},
        "serverInfo": {"name": theta_runtime::programs::WEBSITE, "title": "theta poker solver", "version": env!("CARGO_PKG_VERSION")},
        "instructions": "theta, an open-source poker solver. Preflop (ported from HoldemResources Calculator): ranges and equities, ICM, \
                         hand evaluation, and Nash solving of hands (push/fold or raise/call trees, Monte Carlo with \
                         postflop play; chip EV, ICM, FGS, MTT ICM, bounties), saved hands (.hrcz) and hand histories. \
                         Amounts are in chips. Stacks are in action order ending with the blinds: [.., BU, SB, BB]. \
                         Ranges use HRC notation (\"22+, A2s+, KTo+, 76s:0.5\"). Decisions are named by the actions \
                         that lead to them (\"\" is the first, \"R250, C\" a later one). File paths are relative to the \
                         server's root directory. Results of large trees are large: pass nodes {\"depth\": 0} for the \
                         summary and the first decision, and open the decisions you need. 2-way postflop, exact (Pio-style): \
                         postflop_solve returns a handle; postflop_node reads any node by action line (\"check, bet 33, \
                         call, Ah\"), postflop_lock node-locks and solves again, upi runs any PioSOLVER command. \
                         Each tool returns one JSON object.",
    })
}

fn tools() -> Vec<Value> {
    theta_api::operations()
        .into_iter()
        .map(|op| json!({"name": op.name, "description": op.description, "inputSchema": op.input_schema}))
        .collect()
}

fn call_tool(params: &Value, taken_back: &Arc<AtomicBool>) -> Result<Value, (i64, String)> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or((INVALID_PARAMS, "missing tool name".to_string()))?;
    if !theta_api::operations().iter().any(|op| op.name == name) {
        return Err((INVALID_PARAMS, format!("unknown tool: {name}")));
    }
    let no_arguments = json!({});
    let arguments = match params.get("arguments") {
        None | Some(Value::Null) => &no_arguments,
        Some(arguments) => arguments,
    };
    Ok(match run_operation(name, arguments, taken_back) {
        Ok(output) => {
            let mut result = json!({"content": [{"type": "text", "text": output.json.to_string()}], "isError": false});
            if output.json.is_object() {
                result["structuredContent"] = output.json;
            }
            result
        }
        // Failures of the tool itself are results, so the model can read them and correct its call.
        Err(Failure::Rejected(error) | Failure::Internal(error)) => {
            error.log();
            json!({"content": [{"type": "text", "text": error.to_string()}], "isError": true})
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exchange(input: &str) -> Vec<Value> {
        let mut output = Vec::new();
        serve(input.as_bytes(), &mut output).unwrap();
        String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    #[test]
    fn negotiates_the_protocol_version() {
        let ask = |version: &str| {
            let line = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": version}});
            exchange(&line.to_string())[0]["result"]["protocolVersion"].clone()
        };
        assert_eq!(ask("2024-11-05"), "2024-11-05");
        assert_eq!(ask("2025-06-18"), "2025-06-18");
        assert_eq!(ask("1999-01-01"), PROTOCOL_VERSIONS[0]);
    }

    #[test]
    fn notifications_and_responses_get_no_reply() {
        let input = concat!(
            "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
            "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/cancelled\",\"params\":{\"requestId\":7}}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{}}\n",
            "\n",
        );
        assert!(exchange(input).is_empty());
    }

    #[test]
    fn malformed_messages_are_reported() {
        let replies = exchange("{not json\n{\"jsonrpc\":\"2.0\",\"id\":4}\n[]\n");
        assert_eq!(replies.len(), 3);
        assert_eq!(replies[0]["error"]["code"], PARSE_ERROR);
        assert_eq!(replies[0]["id"], Value::Null);
        assert_eq!(replies[1]["error"]["code"], INVALID_REQUEST);
        assert_eq!(replies[1]["id"], 4);
        assert_eq!(replies[2]["error"]["code"], INVALID_REQUEST);
    }

    /// A line that is not UTF-8 ended the server (`lines()` returned an error, `serve` returned it).
    #[test]
    fn a_line_that_is_not_utf8_is_a_parse_error() {
        let mut output = Vec::new();
        let input: &[u8] = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\xff\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\r\n";
        serve(input, &mut output).unwrap();
        let replies: Vec<Value> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(replies.len(), 2);
        assert_eq!(replies[0]["error"]["code"], PARSE_ERROR);
        assert_eq!(replies[1]["id"], 2);
        assert_eq!(replies[1]["result"], json!({}));
    }

    #[test]
    fn batches_are_answered_together() {
        let batch = json!([
            {"jsonrpc": "2.0", "id": "a", "method": "ping"},
            {"jsonrpc": "2.0", "method": "notifications/initialized"},
            {"jsonrpc": "2.0", "id": "b", "method": "tools/call", "params": {"name": "range", "arguments": {"range": "AA"}}},
        ]);
        let replies = exchange(&batch.to_string());
        assert_eq!(replies.len(), 1);
        let replies = replies[0].as_array().unwrap();
        assert_eq!(replies.len(), 2);
        assert_eq!(replies[0]["id"], "a");
        assert_eq!(replies[1]["id"], "b");
        assert_eq!(replies[1]["result"]["structuredContent"]["notation"], "AA");
    }

    /// A solve the client takes back ends, and is not answered: without it the server would stay on it for hours.
    #[test]
    fn a_call_taken_back_stops_without_an_answer() {
        let solve = json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "postflop_solve", "arguments": {
            "board": "KcQd7h4s2c", "pot": 100, "stack": 100, "oop_range": "KK,65s", "ip_range": "QQ", "ante": 0, "accuracy": 0, "max_iterations": 2_000_000_000, "cache": false,
        }}});
        let back = json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 7}});
        let ping = json!({"jsonrpc": "2.0", "id": 8, "method": "ping"});
        let replies = exchange(&format!("{solve}\n{back}\n{ping}\n"));
        assert_eq!(replies.iter().map(|r| r["id"].clone()).collect::<Vec<_>>(), [json!(8)]);
    }

    #[test]
    fn concurrent_tool_calls_all_answer() {
        let input: String = (0..8)
            .map(|i| {
                json!({"jsonrpc": "2.0", "id": i, "method": "tools/call",
                       "params": {"name": "range", "arguments": {"range": "AA"}}})
                .to_string()
                    + "\n"
            })
            .collect();
        let mut ids: Vec<i64> = exchange(&input)
            .iter()
            .map(|r| r["id"].as_i64().unwrap())
            .collect();
        ids.sort();
        assert_eq!(ids, (0..8).collect::<Vec<i64>>());
    }
}
