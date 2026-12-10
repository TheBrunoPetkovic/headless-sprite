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
        Self::start_with(&[])
    }

    fn start_with(extra: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_hsprite"))
            .arg("mcp")
            .args(extra)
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

fn initialize(c: &mut Client) {
    c.request(
        "initialize",
        json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "0" }
        }),
    );
    c.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
}

fn tool_names(c: &mut Client) -> Vec<String> {
    let tools = c.request("tools/list", json!({}));
    tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn run_lua_only_with_allow_scripts() {
    let mut c = Client::start();
    initialize(&mut c);
    assert!(!tool_names(&mut c).contains(&"run_lua".to_string()));
    let r = c.call("run_lua", json!({ "code": "print(1)" }));
    assert!(r.is_null() || r["isError"] == true, "{r}");

    let dir = std::env::temp_dir().join(format!("hs-mcp-lua-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut c = Client::start_with(&["--allow-scripts"]);
    initialize(&mut c);
    assert!(tool_names(&mut c).contains(&"run_lua".to_string()));
    let id = text(&c.call("sprite_new", json!({ "width": 4, "height": 4 })))["sprite"]
        .as_str()
        .unwrap()
        .to_string();
    let sheet = dir.join("s.png").to_string_lossy().replace('\\', "/");
    let code = format!(
        r#"
local spr = app.activeSprite
app.useTool{{ tool="filled_rectangle", color=Color(255, 0, 0), points={{Point(0,0), Point(3,3)}} }}
spr:newFrame()
app.command.ExportSpriteSheet{{ ui=false, textureFilename="{sheet}" }}
print("frames", #spr.frames)
"#
    );
    let r = c.call("run_lua", json!({ "sprite": id, "code": code }));
    assert_ne!(r["isError"], true, "{r}");
    assert_eq!(text(&r)["output"], "frames\t2\n");
    assert!(dir.join("s.png").exists());
    // The script's changes are kept in the session.
    let info = text(&c.call("sprite_info", json!({ "sprite": id })));
    assert_eq!(info["frames"].as_array().unwrap().len(), 2);
    let map = text(&c.call("get_pixel_map", json!({ "sprite": id, "frame": 1 })));
    assert_eq!(map["rows"][0], "AAAA");
    // Errors are tool errors.
    let r = c.call("run_lua", json!({ "code": "error('nope')" }));
    assert_eq!(r["isError"], true);
}
