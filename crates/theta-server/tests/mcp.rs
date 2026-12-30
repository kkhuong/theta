//! The `theta-website mcp` binary, driven over its stdin and stdout like an MCP client would.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

struct Client {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: i64,
}

impl Client {
    fn start() -> Client {
        let mut program = Command::new(env!("CARGO_BIN_EXE_theta-website"));
        for name in theta_runtime::environment::strangers() {
            program.env_remove(name);
        }
        let mut child = program
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start theta-website");
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Client {
            child,
            stdin,
            stdout,
            next_id: 0,
        }
    }

    fn write(&mut self, line: &str) {
        writeln!(self.stdin, "{line}").unwrap();
        self.stdin.flush().unwrap();
    }

    /// Reads one message. Every line the server prints must be a JSON-RPC 2.0 message.
    fn read(&mut self) -> Value {
        let mut line = String::new();
        assert!(
            self.stdout.read_line(&mut line).unwrap() > 0,
            "the server closed its output"
        );
        let message: Value =
            serde_json::from_str(&line).unwrap_or_else(|e| panic!("not JSON ({e}): {line}"));
        assert_eq!(message["jsonrpc"], "2.0", "{line}");
        message
    }

    fn notify(&mut self, method: &str) {
        self.write(&json!({"jsonrpc": "2.0", "method": method}).to_string());
    }

    /// Sends a request and returns the reply to it.
    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        self.write(
            &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string(),
        );
        let reply = self.read();
        assert_eq!(reply["id"], id, "reply to another request: {reply}");
        reply
    }

    fn result(&mut self, method: &str, params: Value) -> Value {
        let reply = self.request(method, params);
        assert!(reply.get("error").is_none(), "{method} failed: {reply}");
        reply["result"].clone()
    }

    /// Closes the server's input and returns its exit status and whatever is left on stdout and stderr.
    fn finish(mut self) -> (bool, String, String) {
        drop(self.stdin);
        let mut rest = String::new();
        self.stdout.read_to_string(&mut rest).unwrap();
        let mut errors = String::new();
        self.child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut errors)
            .unwrap();
        (self.child.wait().unwrap().success(), rest, errors)
    }
}

#[test]
fn initialize_list_and_call() {
    let mut client = Client::start();

    let init = client.result(
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "0"}}),
    );
    assert_eq!(init["protocolVersion"], "2025-06-18");
    assert_eq!(init["serverInfo"]["name"], "theta-website");
    assert!(init["capabilities"]["tools"].is_object());
    client.notify("notifications/initialized");

    assert_eq!(client.result("ping", json!({})), json!({}));

    // One tool per operation of the API crate, with its description and schema.
    let tools = client.result("tools/list", json!({}));
    let tools = tools["tools"].as_array().unwrap();
    let operations = theta_api::operations();
    assert_eq!(tools.len(), operations.len());
    for (tool, operation) in tools.iter().zip(&operations) {
        assert_eq!(tool["name"], operation.name);
        assert_eq!(tool["description"], operation.description);
        assert_eq!(tool["inputSchema"], operation.input_schema);
        assert_eq!(tool["inputSchema"]["type"], "object");
    }

    // A call returns the operation's JSON both as text and as structured content.
    let args =
        json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 20});
    let called = client.result("tools/call", json!({"name": "nash", "arguments": args}));
    // Compared as text: parsing a float back can differ from the original in the last bit.
    let direct = theta_api::call("nash", &args).unwrap().json.to_string();
    assert_eq!(called["isError"], false);
    assert_eq!(
        called["structuredContent"].to_string(),
        serde_json::from_str::<Value>(&direct).unwrap().to_string()
    );
    assert_eq!(called["content"].as_array().unwrap().len(), 1);
    assert_eq!(called["content"][0]["type"], "text");
    assert_eq!(called["content"][0]["text"], direct);

    let range = client.result(
        "tools/call",
        json!({"name": "range", "arguments": {"range": "AA, AKs"}}),
    );
    assert_eq!(range["structuredContent"]["notation"], "AA, AKs");

    let (success, rest, errors) = client.finish();
    assert!(success, "exit status; stderr: {errors}");
    assert_eq!(rest, "", "nothing may follow the last reply");
    assert_eq!(errors, "");
}

#[test]
fn errors() {
    let mut client = Client::start();
    client.result(
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {}}),
    );
    client.notify("notifications/initialized");

    // The tool ran and refused: a result with isError, which the model gets to read.
    let rejected = client.result(
        "tools/call",
        json!({"name": "range", "arguments": {"range": "not a range"}}),
    );
    assert_eq!(rejected["isError"], true);
    assert_eq!(rejected["content"][0]["text"], "not a valid range");
    assert!(rejected.get("structuredContent").is_none());

    let missing = client.result("tools/call", json!({"name": "nash"}));
    assert_eq!(missing["isError"], true);
    assert!(missing["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("missing field"));

    // Protocol errors are JSON-RPC errors.
    let unknown_tool = client.request("tools/call", json!({"name": "nope", "arguments": {}}));
    assert_eq!(unknown_tool["error"]["code"], -32602);
    assert!(unknown_tool["error"]["message"]
        .as_str()
        .unwrap()
        .contains("nope"));

    let unknown_method = client.request("resources/list", json!({}));
    assert_eq!(unknown_method["error"]["code"], -32601);

    client.write("this is not JSON");
    let parse_error = client.read();
    assert_eq!(parse_error["error"]["code"], -32700);
    assert_eq!(parse_error["id"], Value::Null);

    // Still serving after all of that.
    assert_eq!(client.result("ping", json!({})), json!({}));
    let (success, rest, _) = client.finish();
    assert!(success);
    assert_eq!(rest, "");
}

/// A quick request sent after a slow tool call is answered first.
#[test]
fn a_long_call_does_not_block_the_connection() {
    let mut client = Client::start();
    client.result(
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {}}),
    );

    let slow = json!({"stacks": [1500, 1400, 1300, 1200, 1100, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 300});
    client.write(
        &json!({"jsonrpc": "2.0", "id": "slow", "method": "tools/call", "params": {"name": "nash", "arguments": slow}})
            .to_string(),
    );
    client.write(&json!({"jsonrpc": "2.0", "id": "quick", "method": "ping"}).to_string());

    assert_eq!(client.read()["id"], "quick");
    let reply = client.read();
    assert_eq!(reply["id"], "slow");
    assert_eq!(reply["result"]["isError"], false);
    assert!(client.finish().0);
}

/// An agent's study sweep over MCP: `postflop_patterns` is a tool whose description says what it does without the
/// docs, and its answer is the compact JSON (classes, pattern rows, the next step). A synthetic spot, no ante.
#[test]
fn study_patterns_tool() {
    let mut client = Client::start();
    client.result(
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {}}),
    );
    client.notify("notifications/initialized");
    let tools = client.result("tools/list", json!({}));
    let tool = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "postflop_patterns")
        .cloned()
        .expect("the patterns tool");
    let about = tool["description"].as_str().unwrap();
    for words in [
        "flop texture",
        "EQR",
        "flop_class",
        "turn_class",
        "pattern rows",
    ] {
        assert!(
            about.contains(words),
            "the description names {words}: {about}"
        );
    }
    let spot = json!({"pot": 10, "stack": 20, "oop_range": "AA,KK,AK,KQs,98s", "ip_range": "QQ,JJ,AK,AQs,T9s", "accuracy": 0, "max_iterations": 4,
                      "settle": false, "bets": {"flop": {"bet": "33,75", "raise": ""}, "turn": {"bet": "", "raise": ""}, "river": {"bet": "", "raise": ""}}});
    let called = client.result("tools/call", json!({"name": "postflop_patterns", "arguments": {"spot": spot, "flops": ["Kh7d2c", "Kc9c5d", "9h8h4c"], "device": "cpu"}}));
    assert_eq!(called["isError"], false, "{called}");
    let v = &called["structuredContent"];
    assert_eq!(v["level"], "flop");
    assert!(v["classes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["class"] == "K-high" && c["flops"] == 2));
    assert!(v["overall"]["eqr"]["ip"].is_number());
    assert!(v["next"].as_str().unwrap().contains("flop_class"));
    assert!(client.finish().0);
}
