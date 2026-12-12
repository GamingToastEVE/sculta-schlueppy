//! Skeleton tools: insert missing bones from a reference skeleton, compare two skeletons,
//! and load/save rigs by file extension.

use crate::gltf::{read_glb, write_glb, Rig};
use crate::math::{self, Vec3};
use crate::nif::skeleton::{skeleton_from_nif, skeleton_to_nif};
use crate::nif::skin::read_skinned_meshes;
use crate::nif::{BlockData, NiNode, NifFile, BS_VERSION_SSE};
use crate::skeleton::{name_key, Skeleton};
use crate::RigError;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;

// ---------------------------------------------------------------- loading

/// A rig read from disk; NIF inputs keep the parsed file and the block of every bone.
#[derive(Debug, Clone)]
pub struct LoadedRig {
    pub rig: Rig,
    pub nif: Option<(NifFile, Vec<i32>)>,
}

fn ext_of(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// Loads a `.nif` (skeleton + shapes) or `.glb` file.
pub fn load_rig(path: &Path) -> Result<LoadedRig, RigError> {
    let bytes = std::fs::read(path)
        .map_err(|e| RigError::Io(format!("cannot read '{}': {e}", path.display())))?;
    match ext_of(path).as_str() {
        "nif" => load_nif_bytes(&bytes),
        "glb" | "vrm" => Ok(LoadedRig {
            rig: read_glb(&bytes)?,
            nif: None,
        }),
        other => Err(RigError::Invalid(format!(
            "unsupported input format '.{other}' (use .nif or .glb)"
        ))),
    }
}

pub fn load_nif_bytes(bytes: &[u8]) -> Result<LoadedRig, RigError> {
    let nif = NifFile::read(bytes)?;
    let ns = skeleton_from_nif(&nif)?;
    let meshes = read_skinned_meshes(&nif)?;
    Ok(LoadedRig {
        rig: Rig {
            skeleton: ns.skeleton,
            meshes,
        },
        nif: Some((nif, ns.blocks)),
    })
}

/// Saves a rig by extension. `.nif` writes the skeleton only (SSE, BS version 100);
/// `y_up` converts Skyrim Z-up to glTF Y-up for `.glb`.
pub fn save_rig(rig: &Rig, path: &Path, y_up: bool) -> Result<(), RigError> {
    let bytes = match ext_of(path).as_str() {
        "glb" => {
            if y_up {
                let mut r = rig.clone();
                r.transform_model(&crate::gltf::z_up_to_y_up());
                write_glb(&r)?
            } else {
                write_glb(rig)?
            }
        }
        "nif" => skeleton_to_nif(&rig.skeleton, BS_VERSION_SSE)?.write()?,
        other => {
            return Err(RigError::Invalid(format!(
                "unsupported output format '.{other}' (use .nif or .glb)"
            )))
        }
    };
    std::fs::write(path, bytes)
        .map_err(|e| RigError::Io(format!("cannot write '{}': {e}", path.display())))
}

// ---------------------------------------------------------------- shared helpers

/// Bone pairs present in both skeletons (case-insensitive names): `(index in a, index in b)`.
#[must_use]
pub fn shared_bones(a: &Skeleton, b: &Skeleton) -> Vec<(usize, usize)> {
    let bi = b.name_index();
    a.bones
        .iter()
        .enumerate()
        .filter_map(|(i, bone)| bi.get(&name_key(&bone.name)).map(|&j| (i, j)))
        .collect()
}

/// Size of `a` relative to `b`: ratio of RMS distances of matched points from their centroids.
#[must_use]
pub fn size_ratio(a: &[Vec3], b: &[Vec3]) -> Option<f64> {
    if a.len() < 3 || a.len() != b.len() {
        return None;
    }
    let rms = |pts: &[Vec3]| {
        let n = pts.len() as f64;
        let c = pts.iter().fold([0.0; 3], |acc, p| math::add(acc, *p));
        let c = math::scale(c, 1.0 / n);
        (pts.iter()
            .map(|p| math::distance(*p, c).powi(2))
            .sum::<f64>()
            / n)
            .sqrt()
    };
    let (ra, rb) = (rms(a), rms(b));
    (rb > 1e-9 && ra > 1e-9).then_some(ra / rb)
}

// ---------------------------------------------------------------- merge

/// How inserted bones are scaled to fit the target skeleton.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ProportionMode {
    /// Copy the reference's local offsets unchanged.
    None,
    /// Scale local offsets by the overall size ratio target / reference (default).
    #[default]
    Global,
    /// Scale by the ratio of the parent bone's own segment length (falls back to global).
    Parent,
}

impl ProportionMode {
    pub fn parse(s: &str) -> Result<Self, RigError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "none" | "copy" => Ok(Self::None),
            "global" => Ok(Self::Global),
            "parent" => Ok(Self::Parent),
            other => Err(RigError::Invalid(format!(
                "unknown proportion mode '{other}' (none, global, parent)"
            ))),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct MergeOptions {
    pub mode: ProportionMode,
    /// Only insert these reference bones (plus their missing ancestors). Empty = all.
    pub only: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AddedBone {
    pub name: String,
    pub parent: Option<String>,
    /// Local translation after proportion scaling.
    pub local_translation: Vec3,
    pub world_position: Vec3,
    /// Factor applied to the reference's local translation.
    pub scale_factor: f64,
    /// Index in the merged skeleton.
    #[serde(skip)]
    pub bone_index: usize,
    /// Index in the reference skeleton.
    #[serde(skip)]
    pub reference_index: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ParentMismatch {
    pub bone: String,
    pub parent_in_target: Option<String>,
    pub parent_in_reference: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MergeReport {
    pub target_bones: usize,
    pub reference_bones: usize,
    pub shared_bones: usize,
    pub mode: ProportionMode,
    /// Target size / reference size over shared bones (1.0 when not measurable).
    pub global_scale: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root_alias: Option<(String, String)>,
    pub added: Vec<AddedBone>,
    pub parent_mismatches: Vec<ParentMismatch>,
    /// `only` entries that name no reference bone.
    pub unknown_only: Vec<String>,
}

/// Inserts every reference bone that the target lacks, under the same parent as in the
/// reference, with the reference's local (bind) transform scaled per `opts.mode`.
/// Existing target bones are never moved, so the target keeps its proportions.
pub fn merge_missing_bones(
    target: &Skeleton,
    reference: &Skeleton,
    opts: &MergeOptions,
) -> Result<(Skeleton, MergeReport), RigError> {
    target.validate()?;
    reference.validate()?;
    let tw = target.world_positions()?;
    let rw = reference.world_positions()?;
    let t_index = target.name_index();
    let mut map: Vec<Option<usize>> = reference
        .bones
        .iter()
        .map(|b| t_index.get(&name_key(&b.name)).copied())
        .collect();

    let mut root_alias = None;
    let (t_roots, r_roots) = (target.roots(), reference.roots());
    if let ([tr], [rr]) = (t_roots.as_slice(), r_roots.as_slice()) {
        if map[*rr].is_none() {
            map[*rr] = Some(*tr);
            root_alias = Some((
                reference.bones[*rr].name.clone(),
                target.bones[*tr].name.clone(),
            ));
        }
    }

    let pairs: Vec<(usize, usize)> = map
        .iter()
        .enumerate()
        .filter_map(|(r, t)| t.map(|t| (t, r)))
        .collect();
    let k = size_ratio(
        &pairs.iter().map(|&(t, _)| tw[t]).collect::<Vec<_>>(),
        &pairs.iter().map(|&(_, r)| rw[r]).collect::<Vec<_>>(),
    )
    .unwrap_or(1.0);

    // Which reference bones to insert.
    let mut wanted: Vec<bool> = vec![opts.only.is_empty(); reference.len()];
    let mut unknown_only = Vec::new();
    for name in &opts.only {
        match reference.find(name) {
            Some(i) => {
                let mut cur = Some(i);
                while let Some(c) = cur {
                    if wanted[c] {
                        break;
                    }
                    wanted[c] = true;
                    cur = reference.bones[c].parent;
                }
            }
            None => unknown_only.push(name.clone()),
        }
    }

    let segment =
        |s: &Skeleton, w: &[Vec3], i: usize| s.bones[i].parent.map(|p| math::distance(w[i], w[p]));
    let mut out = target.clone();
    let mut added = Vec::new();
    for r in reference.depth_first_order()? {
        if map[r].is_some() || !wanted[r] {
            continue;
        }
        let rb = &reference.bones[r];
        let parent = match rb.parent {
            Some(p) => match map[p] {
                Some(tp) => Some(tp),
                None => continue, // parent was filtered out
            },
            None => None,
        };
        let factor = match opts.mode {
            ProportionMode::None => 1.0,
            ProportionMode::Global => k,
            ProportionMode::Parent => {
                let ratio = match (rb.parent, parent) {
                    (Some(rp), Some(tp)) if tp < target.len() => {
                        match (segment(target, &tw, tp), segment(reference, &rw, rp)) {
                            (Some(a), Some(b)) if b > 1e-6 => Some(a / b),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                ratio.filter(|x| (0.25..=4.0).contains(x)).unwrap_or(k)
            }
        };
        let mut local = rb.local;
        local.translation = math::scale(local.translation, factor);
        let idx = out.bones.len();
        out.bones.push(crate::skeleton::Bone {
            name: rb.name.clone(),
            parent,
            local,
            nif_flags: rb.nif_flags,
        });
        map[r] = Some(idx);
        added.push(AddedBone {
            name: rb.name.clone(),
            parent: parent.map(|p| out.bones[p].name.clone()),
            local_translation: local.translation,
            world_position: [0.0; 3],
            scale_factor: factor,
            bone_index: idx,
            reference_index: r,
        });
    }
    let ow = out.world_positions()?;
    for a in &mut added {
        a.world_position = ow[a.bone_index];
    }

    let mut parent_mismatches = Vec::new();
    for (t, r) in pairs {
        let tp = target.bones[t]
            .parent
            .map(|p| name_key(&target.bones[p].name));
        let rp = reference.bones[r]
            .parent
            .and_then(|p| map[p])
            .map(|p| name_key(&out.bones[p].name));
        if tp != rp {
            parent_mismatches.push(ParentMismatch {
                bone: target.bones[t].name.clone(),
                parent_in_target: target.bones[t].parent.map(|p| target.bones[p].name.clone()),
                parent_in_reference: reference.bones[r]
                    .parent
                    .map(|p| reference.bones[p].name.clone()),
            });
        }
    }
    let shared = map
        .iter()
        .take(reference.len())
        .filter(|m| m.is_some())
        .count()
        - added.len();
    Ok((
        out,
        MergeReport {
            target_bones: target.len(),
            reference_bones: reference.len(),
            shared_bones: shared,
            mode: opts.mode,
            global_scale: k,
            root_alias,
            added,
            parent_mismatches,
            unknown_only,
        },
    ))
}

/// NIF version of [`merge_missing_bones`]: returns a copy of `target` with one new node block
/// appended per inserted bone (flags and node type copied from the reference node). All
/// existing blocks keep their bytes and indices.
pub fn merge_missing_bones_nif(
    target: &NifFile,
    reference: &NifFile,
    opts: &MergeOptions,
) -> Result<(NifFile, MergeReport), RigError> {
    let ts = skeleton_from_nif(target)?;
    let rs = skeleton_from_nif(reference)?;
    let (merged, report) = merge_missing_bones(&ts.skeleton, &rs.skeleton, opts)?;
    let mut out = target.clone();
    let mut block_of: Vec<i32> = ts.blocks;
    block_of.resize(merged.len(), -1);
    for a in &report.added {
        let bone = &merged.bones[a.bone_index];
        let ref_block = rs.blocks[a.reference_index];
        let type_name = reference
            .block(ref_block)
            .map_or("NiNode", |b| b.type_name.as_str())
            .to_string();
        let mut node = NiNode::new(out.intern(&bone.name)?);
        if let Some(rn) = reference.node(ref_block) {
            node.av.flags = rn.av.flags;
            node.tail.clone_from(&rn.tail);
        }
        node.av.set_transform(&bone.local);
        let r = out.push_block(&type_name, BlockData::Node(node))?;
        block_of[a.bone_index] = r;
        match bone.parent {
            Some(p) => {
                let pr = block_of[p];
                let pn = usize::try_from(pr)
                    .ok()
                    .and_then(|i| out.blocks.get_mut(i))
                    .and_then(crate::nif::NifBlock::as_node_mut)
                    .ok_or_else(|| {
                        RigError::Nif(format!("parent of '{}' has no node block", bone.name))
                    })?;
                pn.children.push(r);
            }
            None => out.roots.push(r),
        }
    }
    Ok((out, report))
}

// ---------------------------------------------------------------- compare

#[derive(Debug, Clone, Serialize)]
pub struct BoneDiff {
    pub name: String,
    pub position_a: Vec3,
    pub position_b: Vec3,
    /// `position_b - position_a`.
    pub delta: Vec3,
    pub distance: f64,
    /// Distance to the parent bone (segment length) in each skeleton.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub segment_a: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub segment_b: Option<f64>,
    /// `segment_a / segment_b`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub segment_ratio: Option<f64>,
}

/// Distance between a left/right bone pair (e.g. shoulder width).
#[derive(Debug, Clone, Serialize)]
pub struct PairWidth {
    pub left: String,
    pub right: String,
    pub width_a: f64,
    pub width_b: f64,
    /// `width_a / width_b`.
    pub ratio: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CompareReport {
    pub bones_a: usize,
    pub bones_b: usize,
    pub shared: usize,
    pub only_in_a: Vec<String>,
    pub only_in_b: Vec<String>,
    /// Size of A relative to B over shared bones (RMS spread from the centroid).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_ratio: Option<f64>,
    /// Bounding box size of the shared bones in A and in B.
    pub extent_a: Vec3,
    pub extent_b: Vec3,
    pub mean_distance: f64,
    pub max_distance: f64,
    pub parent_mismatches: Vec<ParentMismatch>,
    pub widths: Vec<PairWidth>,
    /// Shared bones sorted by distance, largest first.
    pub bones: Vec<BoneDiff>,
}

/// Name of the right-side counterpart of a left-side bone name (`NPC L Thigh [LThg]`,
/// `L Breast01`, `NPC LB Anus2`, `hand.L`, `LeftArm`), if the name looks left-sided.
#[must_use]
pub fn mirror_name(left: &str) -> Option<String> {
    let mut s = left.to_string();
    for (from, to) in [
        (" L ", " R "),
        ("[L", "[R"),
        (" LB ", " RB "),
        (" LT ", " RT "),
    ] {
        s = s.replace(from, to);
    }
    if let Some(rest) = s.strip_prefix("L ") {
        s = format!("R {rest}");
    }
    if s == left {
        for (suffix, rep) in [(".L", ".R"), ("_L", "_R"), (".l", ".r"), ("_l", "_r")] {
            if let Some(stem) = left.strip_suffix(suffix) {
                s = format!("{stem}{rep}");
                break;
            }
        }
    }
    if s == left && left.contains("Left") {
        s = left.replacen("Left", "Right", 1);
    }
    (s != left).then_some(s)
}

/// Compares world positions, segment lengths and left/right widths of two skeletons.
pub fn compare_skeletons(a: &Skeleton, b: &Skeleton) -> Result<CompareReport, RigError> {
    let aw = a.world_positions()?;
    let bw = b.world_positions()?;
    let pairs = shared_bones(a, b);
    let a_keys: HashSet<String> = a.bones.iter().map(|x| name_key(&x.name)).collect();
    let b_keys: HashSet<String> = b.bones.iter().map(|x| name_key(&x.name)).collect();
    let only_in_a = a
        .bones
        .iter()
        .filter(|x| !b_keys.contains(&name_key(&x.name)))
        .map(|x| x.name.clone())
        .collect();
    let only_in_b = b
        .bones
        .iter()
        .filter(|x| !a_keys.contains(&name_key(&x.name)))
        .map(|x| x.name.clone())
        .collect();
    let pa: Vec<Vec3> = pairs.iter().map(|&(i, _)| aw[i]).collect();
    let pb: Vec<Vec3> = pairs.iter().map(|&(_, j)| bw[j]).collect();
    let extent = |pts: &[Vec3]| {
        if pts.is_empty() {
            return [0.0; 3];
        }
        let mut mn = [f64::INFINITY; 3];
        let mut mx = [f64::NEG_INFINITY; 3];
        for p in pts {
            for k in 0..3 {
                mn[k] = mn[k].min(p[k]);
                mx[k] = mx[k].max(p[k]);
            }
        }
        math::sub(mx, mn)
    };
    let seg =
        |s: &Skeleton, w: &[Vec3], i: usize| s.bones[i].parent.map(|p| math::distance(w[i], w[p]));
    let mut bones: Vec<BoneDiff> = pairs
        .iter()
        .map(|&(i, j)| {
            let (sa, sb) = (seg(a, &aw, i), seg(b, &bw, j));
            BoneDiff {
                name: a.bones[i].name.clone(),
                position_a: aw[i],
                position_b: bw[j],
                delta: math::sub(bw[j], aw[i]),
                distance: math::distance(aw[i], bw[j]),
                segment_a: sa,
                segment_b: sb,
                segment_ratio: match (sa, sb) {
                    (Some(x), Some(y)) if y > 1e-9 => Some(x / y),
                    _ => None,
                },
            }
        })
        .collect();
    let mean_distance = if bones.is_empty() {
        0.0
    } else {
        bones.iter().map(|d| d.distance).sum::<f64>() / bones.len() as f64
    };
    let max_distance = bones.iter().map(|d| d.distance).fold(0.0, f64::max);
    bones.sort_by(|x, y| y.distance.total_cmp(&x.distance));

    let b_index: HashMap<String, usize> = b.name_index();
    let a_index: HashMap<String, usize> = a.name_index();
    let mut parent_mismatches = Vec::new();
    for &(i, j) in &pairs {
        let pa_name = a.bones[i].parent.map(|p| a.bones[p].name.clone());
        let pb_name = b.bones[j].parent.map(|p| b.bones[p].name.clone());
        if pa_name.as_deref().map(name_key) != pb_name.as_deref().map(name_key) {
            parent_mismatches.push(ParentMismatch {
                bone: a.bones[i].name.clone(),
                parent_in_target: pa_name,
                parent_in_reference: pb_name,
            });
        }
    }
    let mut widths = Vec::new();
    for &(i, j) in &pairs {
        let left = &a.bones[i].name;
        let Some(right) = mirror_name(left) else {
            continue;
        };
        let (Some(&ri), Some(&rj)) = (
            a_index.get(&name_key(&right)),
            b_index.get(&name_key(&right)),
        ) else {
            continue;
        };
        let wa = math::distance(aw[i], aw[ri]);
        let wb = math::distance(bw[j], bw[rj]);
        widths.push(PairWidth {
            left: left.clone(),
            right: a.bones[ri].name.clone(),
            width_a: wa,
            width_b: wb,
            ratio: if wb > 1e-9 { wa / wb } else { 0.0 },
        });
    }
    Ok(CompareReport {
        bones_a: a.len(),
        bones_b: b.len(),
        shared: pairs.len(),
        only_in_a,
        only_in_b,
        size_ratio: size_ratio(&pa, &pb),
        extent_a: extent(&pa),
        extent_b: extent(&pb),
        mean_distance,
        max_distance,
        parent_mismatches,
        widths,
        bones,
    })
}
