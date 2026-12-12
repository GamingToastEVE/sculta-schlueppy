//! sculta-rig CLI: inspect, compare, merge and convert skeletons (Skyrim .nif and .glb).

use sculta_rig::commands;
use sculta_rig::tools::{CompareReport, MergeOptions, MergeReport, ProportionMode};
use std::path::{Path, PathBuf};
use std::process;

fn print_help() {
    println!(
        "sculta-rig {} — skeletons, skinning, glTF skins and Skyrim NIF (SE/LE)\n\
         \n\
         USAGE:\n\
           sculta-rig info <file.nif|file.glb> [--bones] [--json]\n\
           sculta-rig compare <a> <b> [--top N] [--json]\n\
           sculta-rig merge <target> <reference> (--out <file.nif|file.glb> | --dry-run) [--mode global|parent|none] [--only NAME]... [--force] [--json]\n\
           sculta-rig convert <in.nif|in.glb> --out <out.glb|out.nif> [--y-up] [--force]\n\
           sculta-rig view <file> --out <view.html> [--skeleton <skeleton.nif>] [--compare <other>] [--force]\n\
           sculta-rig serve <file> [--skeleton <skeleton.nif>] [--compare <other>] [--port 8765] [--open]\n\
                                      live viewer on http://127.0.0.1:PORT, reloads when the files change\n\
           sculta-rig avatar check <file> [--skeleton <skeleton.nif>] [--platform pc|quest] [--map human=Bone]... [--json]\n\
           sculta-rig avatar export <file> --out <avatar.vrm|avatar.glb> [--skeleton <skeleton.nif>] [--tpose] [--keep-names]\n\
                                      [--scale <f>] [--name <n>] [--author <a>] [--map human=Bone]... [--force] [--json]\n\
           sculta-rig --mcp [--root DIR]...   (or SCULTA_MCP_ROOT=DIR[:DIR]) limit MCP file access to DIR\n\
           sculta-rig --version | --help\n\
         \n\
         merge inserts bones that exist in <reference> but not in <target> under the reference\n\
         parent with the reference bind transform; target bones are never moved. Input files\n\
         are never overwritten.",
        env!("CARGO_PKG_VERSION")
    );
}

struct Args {
    positional: Vec<String>,
    flags: Vec<String>,
    values: Vec<(String, String)>,
}

const VALUE_FLAGS: &[&str] = &[
    "--out",
    "--top",
    "--mode",
    "--only",
    "--skeleton",
    "--compare",
    "--platform",
    "--map",
    "--scale",
    "--name",
    "--author",
    "--port",
];

fn parse_args(raw: &[String]) -> Result<Args, String> {
    let mut a = Args {
        positional: Vec::new(),
        flags: Vec::new(),
        values: Vec::new(),
    };
    let mut i = 0;
    while i < raw.len() {
        let s = &raw[i];
        if let Some((k, v)) = s.split_once('=').filter(|(k, _)| VALUE_FLAGS.contains(k)) {
            a.values.push((k.to_string(), v.to_string()));
        } else if VALUE_FLAGS.contains(&s.as_str()) {
            let v = raw.get(i + 1).ok_or_else(|| format!("{s} needs a value"))?;
            a.values.push((s.clone(), v.clone()));
            i += 1;
        } else if s.starts_with("--") {
            a.flags.push(s.clone());
        } else {
            a.positional.push(s.clone());
        }
        i += 1;
    }
    Ok(a)
}

impl Args {
    fn flag(&self, f: &str) -> bool {
        self.flags.iter().any(|x| x == f)
    }
    fn value(&self, k: &str) -> Option<&str> {
        self.values
            .iter()
            .rev()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.as_str())
    }
    fn all(&self, k: &str) -> Vec<String> {
        self.values
            .iter()
            .filter(|(n, _)| n == k)
            .map(|(_, v)| v.clone())
            .collect()
    }
    fn check_flags(&self, allowed: &[&str]) -> Result<(), String> {
        match self.flags.iter().find(|f| !allowed.contains(&f.as_str())) {
            Some(f) => Err(format!("unknown option '{f}'")),
            None => Ok(()),
        }
    }
    fn pos(&self, i: usize, what: &str) -> Result<&str, String> {
        self.positional
            .get(i)
            .map(String::as_str)
            .ok_or_else(|| format!("missing {what}"))
    }
}

fn fmt3(v: [f64; 3]) -> String {
    format!("({:.3}, {:.3}, {:.3})", v[0], v[1], v[2])
}

fn print_compare(r: &CompareReport) {
    println!("bones: A={} B={} shared={}", r.bones_a, r.bones_b, r.shared);
    if let Some(s) = r.size_ratio {
        println!("size A/B: {s:.4} ({:+.1}%)", (s - 1.0) * 100.0);
    }
    println!(
        "extent A: {}  extent B: {}",
        fmt3(r.extent_a),
        fmt3(r.extent_b)
    );
    println!(
        "distance: mean={:.3} max={:.3}",
        r.mean_distance, r.max_distance
    );
    if !r.only_in_a.is_empty() {
        println!(
            "only in A ({}): {}",
            r.only_in_a.len(),
            r.only_in_a.join(", ")
        );
    }
    if !r.only_in_b.is_empty() {
        println!(
            "only in B ({}): {}",
            r.only_in_b.len(),
            r.only_in_b.join(", ")
        );
    }
    for m in &r.parent_mismatches {
        println!(
            "parent differs: {} (A: {:?}, B: {:?})",
            m.bone, m.parent_in_target, m.parent_in_reference
        );
    }
    if !r.widths.is_empty() {
        println!("left/right widths (A vs B):");
        for w in &r.widths {
            println!(
                "  {:<32} {:>9.3} {:>9.3}  A/B={:.3}",
                w.left, w.width_a, w.width_b, w.ratio
            );
        }
    }
    println!("largest differences:");
    for d in &r.bones {
        let ratio = d
            .segment_ratio
            .map_or_else(String::new, |x| format!("  segment A/B={x:.3}"));
        println!(
            "  {:<32} {:>9.3}  delta={}{ratio}",
            d.name,
            d.distance,
            fmt3(d.delta)
        );
    }
}

fn print_merge(r: &MergeReport, out: Option<&Path>) {
    println!(
        "target={} reference={} shared={} mode={:?} global_scale={:.4}",
        r.target_bones, r.reference_bones, r.shared_bones, r.mode, r.global_scale
    );
    if let Some((a, b)) = &r.root_alias {
        println!("root '{a}' (reference) matched to '{b}' (target)");
    }
    println!("added {} bone(s):", r.added.len());
    for a in &r.added {
        println!(
            "  + {:<32} parent={:<28} world={} x{:.3}",
            a.name,
            a.parent.as_deref().unwrap_or("-"),
            fmt3(a.world_position),
            a.scale_factor
        );
    }
    for m in &r.parent_mismatches {
        println!(
            "note: '{}' has parent {:?} in target but {:?} in reference (kept)",
            m.bone, m.parent_in_target, m.parent_in_reference
        );
    }
    for u in &r.unknown_only {
        println!("warning: --only '{u}' is not in the reference");
    }
    match out {
        Some(o) => println!("wrote {}", o.display()),
        None => println!("dry run: nothing written"),
    }
}

fn json_out<T: serde::Serialize>(v: &T) -> Result<(), String> {
    println!(
        "{}",
        serde_json::to_string_pretty(v).map_err(|e| e.to_string())?
    );
    Ok(())
}

fn run(raw: &[String]) -> Result<(), String> {
    let Some(cmd) = raw.first() else {
        print_help();
        return Ok(());
    };
    let rest = &raw[1..];
    match cmd.as_str() {
        "--help" | "-h" | "help" => {
            print_help();
            Ok(())
        }
        "--version" | "-V" => {
            println!("sculta-rig {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "--mcp" => {
            let roots = sculta_core::fs_roots::parse_mcp_root_args(
                rest,
                std::env::var(sculta_core::fs_roots::ROOT_ENV).ok(),
            )?;
            start_inside_roots(&roots)?;
            sculta_rig::mcp::run_mcp_stdio(&roots).map_err(|e| e.to_string())
        }
        "info" => {
            let a = parse_args(rest)?;
            a.check_flags(&["--bones", "--json"])?;
            let v = commands::inspect(Path::new(a.pos(0, "input file")?), a.flag("--bones"))
                .map_err(|e| e.to_string())?;
            json_out(&v)
        }
        "compare" => {
            let a = parse_args(rest)?;
            a.check_flags(&["--json"])?;
            let top = a
                .value("--top")
                .map(str::parse::<usize>)
                .transpose()
                .map_err(|e| format!("--top: {e}"))?
                .unwrap_or(25);
            let r = commands::compare(
                Path::new(a.pos(0, "skeleton A")?),
                Path::new(a.pos(1, "skeleton B")?),
                top,
            )
            .map_err(|e| e.to_string())?;
            if a.flag("--json") {
                json_out(&r)
            } else {
                print_compare(&r);
                Ok(())
            }
        }
        "merge" => {
            let a = parse_args(rest)?;
            a.check_flags(&["--json", "--dry-run", "--force"])?;
            let out = a.value("--out").map(PathBuf::from);
            if out.is_none() && !a.flag("--dry-run") {
                return Err("merge needs --out <file> or --dry-run".into());
            }
            let out = if a.flag("--dry-run") { None } else { out };
            let mode = a
                .value("--mode")
                .map(ProportionMode::parse)
                .transpose()
                .map_err(|e| e.to_string())?
                .unwrap_or_default();
            let opts = MergeOptions {
                mode,
                only: a.all("--only"),
            };
            let r = commands::merge(
                Path::new(a.pos(0, "target")?),
                Path::new(a.pos(1, "reference")?),
                out.as_deref(),
                &opts,
                a.flag("--force"),
            )
            .map_err(|e| e.to_string())?;
            if a.flag("--json") {
                json_out(&r)
            } else {
                print_merge(&r, out.as_deref());
                Ok(())
            }
        }
        "convert" => {
            let a = parse_args(rest)?;
            a.check_flags(&["--y-up", "--force"])?;
            let out = a.value("--out").ok_or("convert needs --out <file>")?;
            let v = commands::convert(
                Path::new(a.pos(0, "input file")?),
                Path::new(out),
                a.flag("--y-up"),
                a.flag("--force"),
            )
            .map_err(|e| e.to_string())?;
            json_out(&v)
        }
        "view" => {
            let a = parse_args(rest)?;
            a.check_flags(&["--force"])?;
            let out = a.value("--out").ok_or("view needs --out <file.html>")?;
            let v = commands::view(
                Path::new(a.pos(0, "input file")?),
                a.value("--skeleton").map(Path::new),
                a.value("--compare").map(Path::new),
                Path::new(out),
                a.flag("--force"),
            )
            .map_err(|e| e.to_string())?;
            json_out(&v)
        }
        "serve" => {
            let a = parse_args(rest)?;
            a.check_flags(&["--open"])?;
            let port = a
                .value("--port")
                .map(str::parse::<u16>)
                .transpose()
                .map_err(|e| format!("--port: {e}"))?
                .unwrap_or(8765);
            let sources = sculta_rig::live::LiveSources {
                input: PathBuf::from(a.pos(0, "input file")?),
                skeleton: a.value("--skeleton").map(PathBuf::from),
                compare: a.value("--compare").map(PathBuf::from),
            };
            let listener = sculta_rig::live::bind(port).map_err(|e| e.to_string())?;
            let url = format!(
                "http://127.0.0.1:{}/",
                listener.local_addr().map_err(|e| e.to_string())?.port()
            );
            println!("live viewer: {url}  (only reachable from this computer; Ctrl+C to stop)");
            if a.flag("--open") {
                sculta_rig::live::open_browser(&url);
            }
            sculta_rig::live::serve(&listener, &sources, None).map_err(|e| e.to_string())
        }
        "avatar" => run_avatar(rest),
        other => Err(format!("unknown command '{other}' (see --help)")),
    }
}

fn print_avatar_check(c: &sculta_rig::avatar::AvatarCheck) {
    println!("humanoid bones mapped: {}", c.humanoid.mapped.len());
    for (h, b) in &c.humanoid.mapped {
        println!("  {h:<22} <- {b}");
    }
    if !c.humanoid.missing_required.is_empty() {
        println!(
            "missing required: {}",
            c.humanoid.missing_required.join(", ")
        );
    }
    for i in &c.humanoid.hierarchy_issues {
        println!("hierarchy: {i}");
    }
    println!(
        "performance ({:?}): {:?}",
        c.performance.platform, c.performance.overall
    );
    for s in &c.performance.stats {
        println!(
            "  {:<16} {:>7}  {:?} (Good <= {})",
            s.stat, s.value, s.rank, s.good_limit
        );
    }
    println!(
        "visemes: {}/15 found, blend shapes: {}",
        c.visemes.visemes_found.len(),
        c.visemes.blend_shapes
    );
    for a in &c.arms {
        println!(
            "{} arm: {:.1}° below horizontal{}",
            a.side,
            a.drop_deg,
            a.elbow_deg
                .map_or_else(String::new, |e| format!(", elbow {e:.1}°"))
        );
    }
    for w in &c.warnings {
        println!("warning: {w}");
    }
}

fn run_avatar(rest: &[String]) -> Result<(), String> {
    let Some(sub) = rest.first() else {
        return Err("missing avatar subcommand (check, export)".into());
    };
    let a = parse_args(&rest[1..])?;
    let overrides =
        sculta_rig::humanoid::parse_overrides(&a.all("--map")).map_err(|e| e.to_string())?;
    let skeleton = a.value("--skeleton").map(Path::new);
    match sub.as_str() {
        "check" => {
            a.check_flags(&["--json"])?;
            let platform =
                sculta_rig::avatar::Platform::parse(a.value("--platform").unwrap_or("pc"))
                    .map_err(|e| e.to_string())?;
            let c = commands::avatar_check(
                Path::new(a.pos(0, "input file")?),
                skeleton,
                &overrides,
                platform,
            )
            .map_err(|e| e.to_string())?;
            if a.flag("--json") {
                json_out(&c)
            } else {
                print_avatar_check(&c);
                Ok(())
            }
        }
        "export" => {
            a.check_flags(&["--json", "--tpose", "--keep-names", "--force"])?;
            let out = a
                .value("--out")
                .ok_or("avatar export needs --out <file.vrm|file.glb>")?;
            let scale = a
                .value("--scale")
                .map(str::parse::<f64>)
                .transpose()
                .map_err(|e| format!("--scale: {e}"))?;
            let mut meta = sculta_rig::avatar::VrmMeta::default();
            if let Some(n) = a.value("--name") {
                meta.name = n.into();
            }
            if let Some(au) = a.value("--author") {
                meta.authors = vec![au.into()];
            }
            let opts = sculta_rig::avatar::AvatarExportOptions {
                t_pose: a.flag("--tpose"),
                rename: !a.flag("--keep-names"),
                meta,
                ..Default::default()
            };
            let r = commands::avatar_export(
                Path::new(a.pos(0, "input file")?),
                skeleton,
                Path::new(out),
                &overrides,
                opts,
                scale,
                a.flag("--force"),
            )
            .map_err(|e| e.to_string())?;
            if a.flag("--json") {
                json_out(&r)
            } else {
                println!(
                    "wrote {out}: {} humanoid bones, {} renamed, height {:.2} m, T-pose: {}, turned to face +Z: {}, expressions: {}",
                    r.humanoid.mapped.len(),
                    r.renamed,
                    r.height_m,
                    r.t_pose,
                    r.rotated_to_face_z,
                    if r.expressions.is_empty() { "none".into() } else { r.expressions.join(", ") }
                );
                Ok(())
            }
        }
        other => Err(format!(
            "unknown avatar subcommand '{other}' (check, export)"
        )),
    }
}

// MCP clients can launch the server from another folder; like `sculta-mcp`, enter the
// first root so relative tool paths are read from there.
fn start_inside_roots(roots: &[PathBuf]) -> Result<(), String> {
    let Some(first) = roots.first() else {
        return Ok(());
    };
    let cwd =
        std::env::current_dir().map_err(|e| format!("cannot resolve launch directory: {e}"))?;
    let real = sculta_core::fs_roots::canonical_path(&cwd)?;
    if roots.iter().any(|root| real.starts_with(root)) {
        return Ok(());
    }
    std::env::set_current_dir(first)
        .map_err(|e| format!("cannot enter --root '{}': {e}", first.display()))
}

fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = run(&raw) {
        eprintln!("error: {e}");
        process::exit(
            if e.starts_with("unknown") || e.starts_with("missing") || e.contains("needs") {
                2
            } else {
                1
            },
        );
    }
}
