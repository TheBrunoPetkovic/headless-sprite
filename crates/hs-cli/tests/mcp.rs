//! `hsprite mcp` speaks MCP (JSON-RPC over stdio).

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

struct Client {
    child: std::process::Child,
    out: BufReader<std::process::ChildStdout>,
    next: u64,
}

impl Client {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_hsprite"))
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            out,
            next: 0,
        }
    }

    fn send(&mut self, v: Value) {
        let stdin = self.child.stdin.as_mut().unwrap();
        writeln!(stdin, "{v}").unwrap();
        stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = self.next;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let mut line = String::new();
            assert!(self.out.read_line(&mut line).unwrap() > 0, "server closed");
            let v: Value = serde_json::from_str(&line).unwrap();
            if v["id"] == id {
                return v;
            }
        }
    }

    fn call(&mut self, tool: &str, args: Value) -> Value {
        let r = self.request("tools/call", json!({ "name": tool, "arguments": args }));
        r["result"].clone()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn text(result: &Value) -> Value {
    let t = result["content"][0]["text"].as_str().unwrap();
    serde_json::from_str(t).unwrap_or(Value::String(t.into()))
}

#[test]
fn mcp_session() {
    let mut c = Client::start();
    let init = c.request(
        "initialize",
        json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "0" }
        }),
    );
    assert_eq!(
        init["result"]["serverInfo"]["name"], "headless-sprite",
        "{init}"
    );
    assert!(
        init["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("sprite_new")
    );
    c.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

    let tools = c.request("tools/list", json!({}));
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for n in [
        "sprite_new",
        "sprite_open",
        "sprite_save",
        "draw_pixel_map",
        "get_pixel_map",
        "draw_shapes",
        "render_preview",
        "export",
        "lint",
        "diff",
    ] {
        assert!(names.contains(&n), "{n} missing: {names:?}");
    }

    let r = c.call("sprite_new", json!({ "width": 8, "height": 8 }));
    assert_ne!(r["isError"], true, "{r}");
    let id = text(&r)["sprite"].as_str().unwrap().to_string();

    let r = c.call(
        "draw_pixel_map",
        json!({ "sprite": id, "x": 2, "y": 2, "rows": ["#o#", "ooo"],
                "legend": { "#": "#222034", "o": "#df7126" } }),
    );
    assert_eq!(text(&r)["changedPixels"], 6, "{r}");

    let r = c.call(
        "get_pixel_map",
        json!({ "sprite": id, "x": 2, "y": 2, "width": 3, "height": 2 }),
    );
    assert_eq!(text(&r)["rows"], json!(["ABA", "BBB"]));

    let r = c.call("render_preview", json!({ "sprite": id, "scale": 4 }));
    assert_eq!(r["content"][0]["type"], "image", "{r}");
    assert_eq!(r["content"][0]["mimeType"], "image/png");
    assert!(
        r["content"][0]["data"]
            .as_str()
            .unwrap()
            .starts_with("iVBOR")
    );

    // Errors come back as tool errors, and the session keeps going.
    let r = c.call("sprite_info", json!({ "sprite": "nope" }));
    assert_eq!(r["isError"], true);
    let r = c.call("sprite_info", json!({ "sprite": id }));
    assert_eq!(text(&r)["width"], 8);
}
