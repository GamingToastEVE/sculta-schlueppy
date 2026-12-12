mod common;

use sculta_rig::nif::skeleton::skeleton_to_nif;
use sculta_rig::nif::BS_VERSION_SSE;
use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_sculta-rig");

fn write_fixtures(dir: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let old = dir.join("old_skeleton.nif");
    let reference = dir.join("xpmse_skeleton.nif");
    skeleton_to_nif(&common::skyrim_skeleton(0.91, 9.5, false), BS_VERSION_SSE)
        .expect("nif")
        .write_file(&old)
        .expect("write");
    skeleton_to_nif(&common::skyrim_skeleton(1.0, 13.0, true), BS_VERSION_SSE)
        .expect("nif")
        .write_file(&reference)
        .expect("write");
    (old, reference)
}

#[test]
fn cli_merge_compare_convert() {
    let dir = common::scratch("cli");
    let (old, reference) = write_fixtures(&dir);
    let old_bytes = std::fs::read(&old).expect("read");
    let out = dir.join("merged.nif");

    let run = |args: &[&str]| Command::new(BIN).args(args).output().expect("run");
    let o = run(&[
        "merge",
        old.to_str().expect("p"),
        reference.to_str().expect("p"),
        "--out",
        out.to_str().expect("p"),
        "--json",
    ]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let rep: Value = serde_json::from_slice(&o.stdout).expect("json");
    assert_eq!(rep["added"].as_array().expect("added").len(), 7);
    assert_eq!(
        std::fs::read(&old).expect("read"),
        old_bytes,
        "input untouched"
    );

    // Refuses to overwrite the input or an existing output.
    let o = run(&[
        "merge",
        old.to_str().expect("p"),
        reference.to_str().expect("p"),
        "--out",
        old.to_str().expect("p"),
    ]);
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("refusing to overwrite input"));
    let o = run(&[
        "merge",
        old.to_str().expect("p"),
        reference.to_str().expect("p"),
        "--out",
        out.to_str().expect("p"),
    ]);
    assert!(!o.status.success());

    let o = run(&[
        "compare",
        out.to_str().expect("p"),
        reference.to_str().expect("p"),
        "--json",
    ]);
    assert!(o.status.success());
    let cmp: Value = serde_json::from_slice(&o.stdout).expect("json");
    assert!(
        cmp["only_in_b"].as_array().expect("arr").is_empty(),
        "merged skeleton has every reference bone"
    );

    let o = run(&[
        "compare",
        old.to_str().expect("p"),
        reference.to_str().expect("p"),
    ]);
    assert!(String::from_utf8_lossy(&o.stdout).contains("NPC L UpperArm [LUar]"));

    let glb = dir.join("merged.glb");
    let o = run(&[
        "convert",
        out.to_str().expect("p"),
        "--out",
        glb.to_str().expect("p"),
        "--y-up",
    ]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let o = run(&["info", glb.to_str().expect("p")]);
    let info: Value = serde_json::from_slice(&o.stdout).expect("json");
    assert_eq!(info["bones"], json!(22));

    let html = dir.join("view.html");
    let o = run(&[
        "view",
        out.to_str().expect("p"),
        "--compare",
        old.to_str().expect("p"),
        "--out",
        html.to_str().expect("p"),
    ]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(std::fs::read_to_string(&html)
        .expect("html")
        .contains("L Breast01"));
    let o = run(&["avatar", "check", out.to_str().expect("p"), "--json"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let chk: Value = serde_json::from_slice(&o.stdout).expect("json");
    assert!(
        chk["humanoid"]["missing_required"]
            .as_array()
            .expect("m")
            .iter()
            .any(|m| m == "leftHand"),
        "test skeleton has no hands"
    );
    let vrm = dir.join("a.vrm");
    let o = run(&[
        "avatar",
        "export",
        out.to_str().expect("p"),
        "--out",
        vrm.to_str().expect("p"),
    ]);
    assert!(!o.status.success(), "VRM refuses a skeleton without hands");
    assert!(String::from_utf8_lossy(&o.stderr).contains("leftHand"));

    let o = run(&["merge", "a.nif"]);
    assert_eq!(o.status.code(), Some(2));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mcp_lists_tools_and_compares() {
    let dir = common::scratch("mcp");
    let (old, reference) = write_fixtures(&dir);
    let mut child = Command::new(BIN)
        .args(["--mcp", "--root", dir.to_str().expect("p")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn");
    let reqs = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "rig_compare", "arguments": {"a": old, "b": reference, "top": 3}}}),
        json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "rig_merge_bones", "arguments": {"target": old, "reference": reference, "dry_run": true, "only": ["NPC Anus Deep2"]}}}),
        json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "rig_inspect", "arguments": {"input": "/etc/hostname"}}}),
    ];
    {
        let stdin = child.stdin.as_mut().expect("stdin");
        for r in &reqs {
            writeln!(stdin, "{r}").expect("write");
        }
    }
    drop(child.stdin.take());
    let out = child.wait_with_output().expect("wait");
    let lines: Vec<Value> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).expect("json line"))
        .collect();
    assert_eq!(lines.len(), 5);
    let tools: Vec<&str> = lines[1]["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert_eq!(
        tools,
        [
            "rig_inspect",
            "rig_compare",
            "rig_merge_bones",
            "rig_avatar_check",
            "rig_avatar_export",
            "rig_view",
            "rig_convert"
        ]
    );
    let cmp: Value = serde_json::from_str(
        lines[2]["result"]["content"][0]["text"]
            .as_str()
            .expect("text"),
    )
    .expect("json");
    assert_eq!(cmp["bones"].as_array().expect("bones").len(), 3);
    let merge: Value = serde_json::from_str(
        lines[3]["result"]["content"][0]["text"]
            .as_str()
            .expect("text"),
    )
    .expect("json");
    assert_eq!(merge["added"][0]["name"], json!("NPC Anus Deep2"));
    assert_eq!(
        lines[4]["result"]["isError"],
        json!(true),
        "paths outside --root are refused"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// MCP clients often start the server from another folder; relative paths must then be
/// read from the first `--root`, as `sculta-mcp` does.
#[test]
fn mcp_relative_paths_resolve_inside_root() {
    let dir = common::scratch("mcp_rel");
    write_fixtures(&dir);
    let launch = common::scratch("mcp_rel_launch");
    let mut child = Command::new(BIN)
        .args(["--mcp", "--root", dir.to_str().expect("p")])
        .current_dir(&launch)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn");
    let req = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "rig_compare", "arguments": {"a": "old_skeleton.nif", "b": "xpmse_skeleton.nif"}}});
    writeln!(child.stdin.as_mut().expect("stdin"), "{req}").expect("write");
    drop(child.stdin.take());
    let out = child.wait_with_output().expect("wait");
    let line: Value = serde_json::from_str(
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .next()
            .expect("reply"),
    )
    .expect("json");
    assert_ne!(line["result"]["isError"], json!(true), "{line}");
}
