//! Opt-in JSON-RPC 2.0 stdio MCP server for `sculta-rig`.

use crate::commands;
use crate::tools::{MergeOptions, ProportionMode};
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

pub fn tools_list_json() -> Value {
    json!([
        {
            "name": "rig_inspect",
            "description": "Summarize a Skyrim .nif (SE/LE) or .glb: bones, roots, skinned shapes (vertices, bones, influences); optional bone list with world positions.",
            "inputSchema": {
                "type": "object",
                "properties": { "input": { "type": "string" }, "bones": { "type": "boolean" } },
                "required": ["input"]
            }
        },
        {
            "name": "rig_compare",
            "description": "Compare two skeletons (.nif/.glb): size ratio, missing bones, parent changes, left/right widths (e.g. shoulders), largest world-position differences.",
            "inputSchema": {
                "type": "object",
                "properties": { "a": { "type": "string" }, "b": { "type": "string" }, "top": { "type": "integer" } },
                "required": ["a", "b"]
            }
        },
        {
            "name": "rig_merge_bones",
            "description": "Insert bones missing from target that exist in reference, under the reference parent with the reference bind transform; existing bones keep their proportions. Writes out (.nif keeps all target blocks) unless dry_run.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "target": { "type": "string" },
                    "reference": { "type": "string" },
                    "out": { "type": "string" },
                    "mode": { "type": "string", "enum": ["global", "parent", "none"] },
                    "only": { "type": "array", "items": { "type": "string" } },
                    "dry_run": { "type": "boolean" },
                    "force": { "type": "boolean" }
                },
                "required": ["target", "reference"]
            }
        },
        {
            "name": "rig_convert",
            "description": "Convert .nif → .glb (skeleton + skinned shapes) or .glb/.nif → .nif skeleton (SSE). y_up rotates Z-up to glTF Y-up.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input": { "type": "string" },
                    "out": { "type": "string" },
                    "y_up": { "type": "boolean" },
                    "force": { "type": "boolean" }
                },
                "required": ["input", "out"]
            }
        }
    ])
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("missing string argument '{key}'"))
}

fn bool_arg(args: &Value, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn path_arg(args: &Value, key: &str, roots: &[PathBuf], what: &str) -> Result<PathBuf, String> {
    let p = str_arg(args, key)?;
    sculta_core::fs_roots::check_inside_roots(roots, p, what)?;
    Ok(PathBuf::from(p))
}

fn to_text<T: serde::Serialize>(v: &T) -> Result<String, String> {
    serde_json::to_string_pretty(v).map_err(|e| format!("json serialization failed: {e}"))
}

fn handle_tool_call(name: &str, args: &Value, roots: &[PathBuf]) -> Result<String, String> {
    if !args.is_object() {
        return Err("'arguments' must be an object".into());
    }
    match name {
        "rig_inspect" => {
            let input = path_arg(args, "input", roots, "input path")?;
            to_text(&commands::inspect(&input, bool_arg(args, "bones")).map_err(|e| e.to_string())?)
        }
        "rig_compare" => {
            let a = path_arg(args, "a", roots, "input path")?;
            let b = path_arg(args, "b", roots, "input path")?;
            let top = args
                .get("top")
                .and_then(Value::as_u64)
                .map_or(25, |t| usize::try_from(t).unwrap_or(usize::MAX));
            to_text(&commands::compare(&a, &b, top).map_err(|e| e.to_string())?)
        }
        "rig_merge_bones" => {
            let target = path_arg(args, "target", roots, "input path")?;
            let reference = path_arg(args, "reference", roots, "input path")?;
            let dry = bool_arg(args, "dry_run");
            let out = if dry {
                None
            } else {
                Some(
                    path_arg(args, "out", roots, "output path")
                        .map_err(|e| format!("{e} (or pass dry_run: true)"))?,
                )
            };
            let mode = match args.get("mode").and_then(Value::as_str) {
                Some(m) => ProportionMode::parse(m).map_err(|e| e.to_string())?,
                None => ProportionMode::default(),
            };
            let only = args
                .get("only")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            let opts = MergeOptions { mode, only };
            let rep = commands::merge(
                &target,
                &reference,
                out.as_deref(),
                &opts,
                bool_arg(args, "force"),
            )
            .map_err(|e| e.to_string())?;
            to_text(&rep)
        }
        "rig_convert" => {
            let input = path_arg(args, "input", roots, "input path")?;
            let out = path_arg(args, "out", roots, "output path")?;
            to_text(
                &commands::convert(
                    &input,
                    &out,
                    bool_arg(args, "y_up"),
                    bool_arg(args, "force"),
                )
                .map_err(|e| e.to_string())?,
            )
        }
        other => Err(format!("unknown tool '{other}'")),
    }
}

/// Handles one JSON-RPC request; `None` for notifications. File access is limited to
/// `roots` (empty = unrestricted).
pub fn handle_jsonrpc_value_with_roots(req: &Value, roots: &[PathBuf]) -> Option<Value> {
    let Some(obj) = req.as_object() else {
        return Some(
            json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32600, "message": "invalid request: expected JSON object" } }),
        );
    };
    let id = obj.get("id").cloned()?;
    let method = obj.get("method").and_then(Value::as_str).unwrap_or("");
    let result = match method {
        "initialize" => json!({
            "protocolVersion": "2024-11-05",
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "sculta-rig-mcp", "version": env!("CARGO_PKG_VERSION") }
        }),
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools_list_json() }),
        "tools/call" => {
            let params = obj.get("params").cloned().unwrap_or_else(|| json!({}));
            let Some(name) = params
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            else {
                return Some(
                    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32602, "message": "invalid params: missing non-empty tool 'name'" } }),
                );
            };
            let args = match params.get("arguments") {
                None | Some(Value::Null) => json!({}),
                Some(v) => v.clone(),
            };
            let (is_err, text) =
                match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    handle_tool_call(name, &args, roots)
                })) {
                    Ok(Ok(text)) => (false, text),
                    Ok(Err(e)) => (true, format!("ERR: {e}")),
                    Err(_) => (true, format!("ERR: internal panic in tool '{name}'")),
                };
            json!({ "content": [{ "type": "text", "text": text }], "isError": is_err })
        }
        _ => {
            return Some(
                json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("method not found: {method}") } }),
            );
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

/// Parses one line and answers it (`None` for blank lines and notifications).
pub fn handle_jsonrpc_line(line: &str, roots: &[PathBuf]) -> Option<String> {
    let t = line.trim();
    if t.is_empty() {
        return None;
    }
    match serde_json::from_str::<Value>(t) {
        Ok(req) => handle_jsonrpc_value_with_roots(&req, roots).map(|v| v.to_string()),
        Err(e) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": format!("parse error: {e}") } }).to_string()),
    }
}

/// Runs the stdio server until EOF.
pub fn run_mcp_stdio(roots: &[PathBuf]) -> io::Result<()> {
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    for line in stdin.lock().lines() {
        if let Some(resp) = handle_jsonrpc_line(&line?, roots) {
            writeln!(stdout, "{resp}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}
