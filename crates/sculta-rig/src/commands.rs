//! Command implementations shared by the CLI and the MCP server.

use crate::nif::NifFile;
use crate::tools::{
    compare_skeletons, load_rig, merge_missing_bones, merge_missing_bones_nif, save_rig,
    CompareReport, MergeOptions, MergeReport,
};
use crate::{Rig, RigError};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::Path;

/// Refuses to write over an input file, and over an existing file unless `force`.
pub fn check_output(out: &Path, inputs: &[&Path], force: bool) -> Result<(), RigError> {
    let canon = |p: &Path| std::fs::canonicalize(p).ok();
    if let Some(co) = canon(out) {
        if inputs.iter().any(|i| canon(i).as_ref() == Some(&co)) {
            return Err(RigError::Invalid(format!(
                "refusing to overwrite input file '{}'",
                out.display()
            )));
        }
        if !force {
            return Err(RigError::Invalid(format!(
                "'{}' already exists (pass --force / force: true to overwrite)",
                out.display()
            )));
        }
    }
    Ok(())
}

#[derive(Serialize)]
struct MeshInfo {
    name: String,
    vertices: usize,
    triangles: usize,
    bones: usize,
    max_influences: usize,
    unweighted_vertices: usize,
}

/// Summary of a `.nif` or `.glb` file.
pub fn inspect(path: &Path, list_bones: bool) -> Result<Value, RigError> {
    let loaded = load_rig(path)?;
    let skel = &loaded.rig.skeleton;
    let world = skel.world_positions()?;
    let mut v = json!({
        "file": path.display().to_string(),
        "bones": skel.len(),
        "roots": skel.roots().iter().map(|&r| skel.bones[r].name.clone()).collect::<Vec<_>>(),
        "meshes": loaded.rig.meshes.iter().map(|m| MeshInfo {
            name: m.name.clone(),
            vertices: m.positions.len(),
            triangles: m.triangles.len(),
            bones: m.bones.len(),
            max_influences: m.max_influences(),
            unweighted_vertices: m.unweighted_vertices(),
        }).collect::<Vec<_>>(),
    });
    if let Some((nif, _)) = &loaded.nif {
        v["nif"] = nif_summary(nif);
    }
    if list_bones {
        v["bone_list"] = skel
            .bones
            .iter()
            .enumerate()
            .map(|(i, b)| {
                json!({
                    "name": b.name,
                    "parent": b.parent.map(|p| skel.bones[p].name.clone()),
                    "world": world[i],
                })
            })
            .collect();
    }
    Ok(v)
}

fn nif_summary(nif: &NifFile) -> Value {
    let h = &nif.header;
    json!({
        "game": match h.bs_version { 100 => "Skyrim SE", 83 => "Skyrim LE", _ => "unknown" },
        "bs_version": h.bs_version,
        "user_version": h.user_version,
        "blocks": nif.blocks.len(),
        "strings": h.strings.len(),
        "block_types": nif.block_type_counts().into_iter().map(|(n, c)| json!([n, c])).collect::<Vec<_>>(),
    })
}

/// Compares two skeletons (`top` limits the per-bone list; 0 = all).
pub fn compare(a: &Path, b: &Path, top: usize) -> Result<CompareReport, RigError> {
    let ra = load_rig(a)?;
    let rb = load_rig(b)?;
    let mut rep = compare_skeletons(&ra.rig.skeleton, &rb.rig.skeleton)?;
    if top > 0 {
        rep.bones.truncate(top);
    }
    Ok(rep)
}

/// Inserts missing bones from `reference` into `target`. When `out` is given the result is
/// written there (`.nif` keeps every block of a NIF target; `.glb` writes the skeleton).
pub fn merge(
    target: &Path,
    reference: &Path,
    out: Option<&Path>,
    opts: &MergeOptions,
    force: bool,
) -> Result<MergeReport, RigError> {
    if let Some(o) = out {
        check_output(o, &[target, reference], force)?;
    }
    let t = load_rig(target)?;
    let r = load_rig(reference)?;
    let out_is_nif = out.is_some_and(|o| {
        o.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("nif"))
    });
    match (&t.nif, &r.nif, out) {
        (Some((tn, _)), Some((rn, _)), Some(o)) if out_is_nif => {
            let (nif, rep) = merge_missing_bones_nif(tn, rn, opts)?;
            nif.write_file(o)?;
            Ok(rep)
        }
        _ => {
            let (skel, rep) = merge_missing_bones(&t.rig.skeleton, &r.rig.skeleton, opts)?;
            if let Some(o) = out {
                save_rig(
                    &Rig {
                        skeleton: skel,
                        meshes: Vec::new(),
                    },
                    o,
                    false,
                )?;
            }
            Ok(rep)
        }
    }
}

/// Converts between `.nif` and `.glb` (`y_up` rotates Skyrim Z-up into glTF Y-up).
pub fn convert(input: &Path, out: &Path, y_up: bool, force: bool) -> Result<Value, RigError> {
    check_output(out, &[input], force)?;
    let loaded = load_rig(input)?;
    save_rig(&loaded.rig, out, y_up)?;
    Ok(json!({
        "out": out.display().to_string(),
        "bones": loaded.rig.skeleton.len(),
        "meshes": loaded.rig.meshes.len(),
    }))
}
