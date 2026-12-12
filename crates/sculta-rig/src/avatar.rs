//! VRChat / VRM avatar helpers: humanoid check, VRChat performance rank, visemes, T-pose,
//! facing direction, and VRM 1.0 (`.vrm`) export.
//!
//! VRChat itself loads avatars from Unity; a `.vrm` from here imports into Unity with UniVRM
//! (humanoid avatar set up automatically), a `.glb` into Blender. VRChat-only components
//! (PhysBones, contacts, expression menus) are added in Unity.

use crate::gltf::{write_glb_with_extensions, z_up_to_y_up, Rig};
use crate::humanoid::{HumanoidMap, MappingReport};
use crate::math::{self, Transform, Vec3};
use crate::skeleton::Skeleton;
use crate::RigError;
use serde::Serialize;
use serde_json::{json, Map, Value};

// ---------------------------------------------------------------- performance rank

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum Rank {
    Excellent,
    Good,
    Medium,
    Poor,
    VeryPoor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Pc,
    Quest,
}

impl Platform {
    pub fn parse(s: &str) -> Result<Self, RigError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "pc" | "windows" => Ok(Self::Pc),
            "quest" | "android" | "mobile" => Ok(Self::Quest),
            other => Err(RigError::Invalid(format!(
                "unknown platform '{other}' (pc, quest)"
            ))),
        }
    }
}

/// Upper limits for Excellent, Good, Medium, Poor (anything above is Very Poor).
/// Values follow VRChat's published performance ranking tables; VRChat may change them.
fn limits(platform: Platform, stat: &str) -> [usize; 4] {
    match (platform, stat) {
        (Platform::Pc, "triangles") => [32_000, 70_000, 70_000, 70_000],
        (Platform::Pc, "skinned_meshes") => [1, 2, 8, 16],
        (Platform::Pc, "meshes") => [4, 8, 16, 24],
        (Platform::Pc, "material_slots") => [4, 8, 16, 32],
        (Platform::Pc, "bones") => [75, 150, 256, 400],
        (Platform::Quest, "triangles") => [7_500, 10_000, 15_000, 20_000],
        (Platform::Quest, "skinned_meshes" | "meshes") => [1, 1, 2, 2],
        (Platform::Quest, "material_slots") => [1, 1, 2, 4],
        (Platform::Quest, "bones") => [75, 90, 150, 150],
        _ => [usize::MAX; 4],
    }
}

fn rank_of(value: usize, l: [usize; 4]) -> Rank {
    [Rank::Excellent, Rank::Good, Rank::Medium, Rank::Poor]
        .into_iter()
        .zip(l)
        .find(|(_, lim)| value <= *lim)
        .map_or(Rank::VeryPoor, |(r, _)| r)
}

#[derive(Debug, Clone, Serialize)]
pub struct StatRank {
    pub stat: String,
    pub value: usize,
    pub rank: Rank,
    /// Limit for "Good" on this platform.
    pub good_limit: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Performance {
    pub platform: Platform,
    pub overall: Rank,
    pub stats: Vec<StatRank>,
    /// This crate does not track materials; one slot per mesh is assumed.
    pub material_slots_estimated: bool,
}

/// VRChat performance rank from the rig's counts.
#[must_use]
pub fn performance(rig: &Rig, platform: Platform) -> Performance {
    let skinned = rig.meshes.iter().filter(|m| !m.bones.is_empty()).count();
    let values = [
        (
            "triangles",
            rig.meshes.iter().map(|m| m.triangles.len()).sum(),
        ),
        ("skinned_meshes", skinned),
        ("meshes", rig.meshes.len() - skinned),
        ("material_slots", rig.meshes.len()),
        ("bones", rig.skeleton.len()),
    ];
    let stats: Vec<StatRank> = values
        .iter()
        .map(|&(stat, value)| {
            let l = limits(platform, stat);
            StatRank {
                stat: stat.into(),
                value,
                rank: rank_of(value, l),
                good_limit: l[1],
            }
        })
        .collect();
    let overall = stats
        .iter()
        .map(|s| s.rank)
        .max()
        .unwrap_or(Rank::Excellent);
    Performance {
        platform,
        overall,
        stats,
        material_slots_estimated: true,
    }
}

// ---------------------------------------------------------------- visemes

/// Blend shape names the VRChat SDK detects automatically for lip sync.
pub const VRCHAT_VISEMES: [&str; 15] = [
    "vrc.v_sil",
    "vrc.v_pp",
    "vrc.v_ff",
    "vrc.v_th",
    "vrc.v_dd",
    "vrc.v_kk",
    "vrc.v_ch",
    "vrc.v_ss",
    "vrc.v_nn",
    "vrc.v_rr",
    "vrc.v_aa",
    "vrc.v_e",
    "vrc.v_ih",
    "vrc.v_oh",
    "vrc.v_ou",
];

/// Eye blink blend shapes VRChat uses for eye tracking.
pub const VRCHAT_EYELIDS: [&str; 4] = [
    "vrc.blink_left",
    "vrc.blink_right",
    "vrc.lowerlid_left",
    "vrc.lowerlid_right",
];

#[derive(Debug, Clone, Serialize)]
pub struct VisemeReport {
    pub blend_shapes: usize,
    pub visemes_found: Vec<String>,
    pub visemes_missing: Vec<String>,
    pub eyelids_found: Vec<String>,
}

#[must_use]
pub fn visemes(rig: &Rig) -> VisemeReport {
    let has = |n: &str| rig.meshes.iter().any(|m| m.find_morph(n).is_some());
    let (found, missing): (Vec<&str>, Vec<&str>) = VRCHAT_VISEMES.iter().partition(|v| has(v));
    VisemeReport {
        blend_shapes: rig.meshes.iter().map(|m| m.morphs.len()).sum(),
        visemes_found: found.into_iter().map(str::to_string).collect(),
        visemes_missing: missing.into_iter().map(str::to_string).collect(),
        eyelids_found: VRCHAT_EYELIDS
            .iter()
            .filter(|v| has(v))
            .map(|v| (*v).to_string())
            .collect(),
    }
}

// ---------------------------------------------------------------- pose

/// Guesses whether a humanoid skeleton is Z-up (`Some(true)`) or Y-up (`Some(false)`) from
/// the hips → head direction; `None` without both bones.
pub fn detect_z_up(skel: &Skeleton) -> Result<Option<bool>, RigError> {
    let map = HumanoidMap::detect(skel, &[])?;
    let (Some(h), Some(hd)) = (map.get("hips"), map.get("head")) else {
        return Ok(None);
    };
    let w = skel.world_positions()?;
    let d = math::sub(w[hd], w[h]);
    Ok(Some(d[2].abs() > d[1].abs()))
}

fn horizontal(v: Vec3, up: Vec3) -> Vec3 {
    math::sub(v, math::scale(up, math::dot(v, up)))
}

/// Direction the character faces: horizontal average of foot → toes, if both are mapped.
pub fn facing(skel: &Skeleton, map: &HumanoidMap, up: Vec3) -> Result<Option<Vec3>, RigError> {
    let w = skel.world_positions()?;
    let mut sum = [0.0; 3];
    let mut n = 0;
    for side in ["left", "right"] {
        if let (Some(f), Some(t)) = (
            map.get(&format!("{side}Foot")),
            map.get(&format!("{side}Toes")),
        ) {
            sum = math::add(sum, horizontal(math::sub(w[t], w[f]), up));
            n += 1;
        }
    }
    Ok(if n == 0 { None } else { math::normalize(sum) })
}

#[derive(Debug, Clone, Serialize)]
pub struct ArmPose {
    pub side: String,
    /// Angle of the upper arm below the horizontal plane (0 = T-pose, ~45 = A-pose).
    pub drop_deg: f64,
    /// Elbow bend (0 = straight).
    pub elbow_deg: Option<f64>,
}

fn angle_deg(a: Vec3, b: Vec3) -> Option<f64> {
    let (a, b) = (math::normalize(a)?, math::normalize(b)?);
    Some(math::dot(a, b).clamp(-1.0, 1.0).acos().to_degrees())
}

/// How far the arms are from a T-pose.
pub fn arm_pose(skel: &Skeleton, map: &HumanoidMap, up: Vec3) -> Result<Vec<ArmPose>, RigError> {
    let w = skel.world_positions()?;
    let mut out = Vec::new();
    for side in ["left", "right"] {
        let (Some(u), Some(l)) = (
            map.get(&format!("{side}UpperArm")),
            map.get(&format!("{side}LowerArm")),
        ) else {
            continue;
        };
        let dir = math::sub(w[l], w[u]);
        let Some(d) = math::normalize(dir) else {
            continue;
        };
        let drop_deg = (-math::dot(d, up)).clamp(-1.0, 1.0).asin().to_degrees();
        let elbow_deg = map
            .get(&format!("{side}Hand"))
            .and_then(|h| angle_deg(dir, math::sub(w[h], w[l])));
        out.push(ArmPose {
            side: side.into(),
            drop_deg,
            elbow_deg,
        });
    }
    Ok(out)
}

/// Makes `posed` the new rest pose: skinned vertices and blend shapes are deformed into the
/// pose (linear blend skinning) and the inverse bind transforms are reset to it.
pub fn apply_pose_as_rest(rig: &mut Rig, posed: Skeleton) -> Result<(), RigError> {
    let world = posed.world_transforms()?;
    for m in &mut rig.meshes {
        if m.bones.is_empty() {
            continue;
        }
        let mut skin = Vec::with_capacity(m.bones.len());
        let mut new_ib = Vec::with_capacity(m.bones.len());
        for (k, name) in m.bones.iter().enumerate() {
            let bi = posed.find(name).ok_or_else(|| {
                RigError::Invalid(format!("mesh '{}' uses unknown bone '{name}'", m.name))
            })?;
            skin.push(world[bi].compose(&m.inverse_bind[k]));
            new_ib.push(world[bi].inverse());
        }
        for (vi, p) in m.positions.iter_mut().enumerate() {
            let infl = &m.weights[vi];
            let total: f64 = infl.iter().map(|i| f64::from(i.weight)).sum();
            if total <= 0.0 {
                continue;
            }
            let mut acc = [0.0; 3];
            for i in infl {
                acc = math::add(
                    acc,
                    math::scale(skin[i.bone as usize].apply(*p), f64::from(i.weight) / total),
                );
            }
            for morph in &mut m.morphs {
                let d = morph.deltas[vi];
                let mut dacc = [0.0; 3];
                for i in infl {
                    let lin = Transform {
                        translation: [0.0; 3],
                        ..skin[i.bone as usize]
                    };
                    dacc = math::add(dacc, math::scale(lin.apply(d), f64::from(i.weight) / total));
                }
                morph.deltas[vi] = dacc;
            }
            *p = acc;
        }
        m.inverse_bind = new_ib;
    }
    rig.skeleton = posed;
    Ok(())
}

/// Rotates both arms (upper arm, forearm, hand) to point straight sideways and makes that the
/// rest pose. `up` is the model's up axis.
pub fn apply_t_pose(rig: &mut Rig, map: &HumanoidMap, up: Vec3) -> Result<(), RigError> {
    let mut posed = rig.skeleton.clone();
    let w = posed.world_positions()?;
    let (Some(lu), Some(ru)) = (map.get("leftUpperArm"), map.get("rightUpperArm")) else {
        return Err(RigError::Invalid(
            "T-pose needs leftUpperArm and rightUpperArm".into(),
        ));
    };
    let lateral = math::normalize(horizontal(math::sub(w[lu], w[ru]), up))
        .ok_or_else(|| RigError::Invalid("upper arms are at the same place".into()))?;
    for (side, dir) in [("left", lateral), ("right", math::scale(lateral, -1.0))] {
        let chain: Vec<usize> = ["UpperArm", "LowerArm", "Hand", "MiddleProximal"]
            .iter()
            .map_while(|b| map.get(&format!("{side}{b}")))
            .collect();
        for pair in chain.windows(2) {
            let world = posed.world_transforms()?;
            let cur = math::sub(world[pair[1]].translation, world[pair[0]].translation);
            let r = math::rotation_between(cur, dir);
            let mut t = world[pair[0]];
            t.rotation = math::mat_mul(&r, &t.rotation);
            posed.set_world(pair[0], t)?;
        }
    }
    apply_pose_as_rest(rig, posed)
}

/// Replaces the rig's skeleton with `skeleton` (e.g. a full skeleton.nif for a body NIF
/// whose own bone nodes are flat). Bones used by meshes but missing from `skeleton` are
/// added as roots at their bind position.
pub fn attach_skeleton(rig: &mut Rig, skeleton: Skeleton) -> Result<Vec<String>, RigError> {
    let mut s = skeleton;
    let mut added = Vec::new();
    for m in &rig.meshes {
        for (k, name) in m.bones.iter().enumerate() {
            if s.find(name).is_none() {
                s.add_bone(name.clone(), None, m.inverse_bind[k].inverse())?;
                added.push(name.clone());
            }
        }
    }
    rig.skeleton = s;
    Ok(added)
}

// ---------------------------------------------------------------- check

#[derive(Debug, Clone, Serialize)]
pub struct AvatarCheck {
    pub humanoid: MappingReport,
    pub performance: Performance,
    pub visemes: VisemeReport,
    pub arms: Vec<ArmPose>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub facing: Option<Vec3>,
    pub warnings: Vec<String>,
}

/// Full avatar check. `up` is the model's up axis (`[0,0,1]` for Skyrim NIF, `[0,1,0]` for glTF).
pub fn check(
    rig: &Rig,
    map: &HumanoidMap,
    platform: Platform,
    up: Vec3,
) -> Result<AvatarCheck, RigError> {
    let humanoid = map.report(&rig.skeleton);
    let arms = arm_pose(&rig.skeleton, map, up)?;
    let facing = facing(&rig.skeleton, map, up)?;
    let performance = performance(rig, platform);
    let visemes = visemes(rig);
    let mut warnings = Vec::new();
    if !humanoid.missing_required.is_empty() {
        warnings.push(format!(
            "missing required humanoid bones: {}",
            humanoid.missing_required.join(", ")
        ));
    }
    for a in &arms {
        if a.drop_deg.abs() > 10.0 {
            warnings.push(format!(
                "{} arm is {:.0}° from a T-pose (use --tpose on export)",
                a.side, a.drop_deg
            ));
        }
    }
    if visemes.visemes_found.is_empty() {
        warnings.push(
            "no VRChat viseme blend shapes (vrc.v_aa ...): lip sync will use jaw bone only".into(),
        );
    }
    for m in &rig.meshes {
        let u = m.unweighted_vertices();
        if !m.bones.is_empty() && u > 0 {
            warnings.push(format!(
                "mesh '{}' has {u} vertices without bone weights",
                m.name
            ));
        }
        if m.max_influences() > 4 {
            warnings.push(format!(
                "mesh '{}' has up to {} influences per vertex; Unity uses 4",
                m.name,
                m.max_influences()
            ));
        }
    }
    if rig.meshes.iter().any(|m| m.bones.is_empty()) {
        warnings.push("unskinned meshes count as extra meshes in VRChat's rank".into());
    }
    Ok(AvatarCheck {
        humanoid,
        performance,
        visemes,
        arms,
        facing,
        warnings,
    })
}

// ---------------------------------------------------------------- VRM export

/// VRM 1.0 `meta` fields (license fields use the most restrictive VRM defaults).
#[derive(Debug, Clone)]
pub struct VrmMeta {
    pub name: String,
    pub version: String,
    pub authors: Vec<String>,
}

impl Default for VrmMeta {
    fn default() -> Self {
        Self {
            name: "Avatar".into(),
            version: "1.0".into(),
            authors: vec!["unknown".into()],
        }
    }
}

#[derive(Debug, Clone)]
pub struct AvatarExportOptions {
    /// Input up axis is Z (Skyrim/Blender); converts to glTF Y-up.
    pub z_up: bool,
    /// Uniform scale applied first (e.g. 0.0142875 for Skyrim units → metres).
    pub scale: f64,
    pub t_pose: bool,
    /// Rename humanoid bones to Unity names (`Hips`, `LeftUpperArm`, ...).
    pub rename: bool,
    /// Write the `VRMC_vrm` extension (a `.vrm`); otherwise a plain `.glb`.
    pub vrm: bool,
    pub meta: VrmMeta,
}

impl Default for AvatarExportOptions {
    fn default() -> Self {
        Self {
            z_up: false,
            scale: 1.0,
            t_pose: false,
            rename: true,
            vrm: true,
            meta: VrmMeta::default(),
        }
    }
}

/// Skyrim length unit in metres (1 unit = 1/70 yard).
pub const SKYRIM_UNIT_M: f64 = 0.014_287_5;

/// VRM expression preset → candidate blend shape names.
const EXPRESSIONS: &[(&str, &[&str])] = &[
    ("aa", &["vrc.v_aa", "aa", "a"]),
    ("ih", &["vrc.v_ih", "ih", "i"]),
    ("ou", &["vrc.v_ou", "ou", "u"]),
    ("ee", &["vrc.v_e", "ee", "e"]),
    ("oh", &["vrc.v_oh", "oh", "o"]),
    ("blink", &["vrc.blink", "blink"]),
    ("blinkLeft", &["vrc.blink_left", "blinkleft", "blink_l"]),
    ("blinkRight", &["vrc.blink_right", "blinkright", "blink_r"]),
    ("happy", &["happy", "joy", "smile"]),
    ("angry", &["angry"]),
    ("sad", &["sad", "sorrow"]),
    ("relaxed", &["relaxed", "fun"]),
    ("surprised", &["surprised"]),
];

#[derive(Debug, Clone, Serialize)]
pub struct AvatarExportReport {
    pub humanoid: MappingReport,
    pub renamed: usize,
    pub rotated_to_face_z: bool,
    pub t_pose: bool,
    pub expressions: Vec<String>,
    pub height_m: f64,
}

/// Prepares `rig` (Y-up, facing +Z, optional T-pose and Unity names) and writes a `.vrm`
/// (or `.glb`). The humanoid map is detected after the axis change.
pub fn export_avatar(
    rig: &Rig,
    overrides: &[(String, String)],
    opts: &AvatarExportOptions,
) -> Result<(Vec<u8>, AvatarExportReport), RigError> {
    let mut rig = rig.clone();
    if (opts.scale - 1.0).abs() > 0.0 {
        rig.scale_uniform(opts.scale);
    }
    if opts.z_up {
        rig.transform_model(&z_up_to_y_up());
    }
    let up = [0.0, 1.0, 0.0];
    let mut map = HumanoidMap::detect(&rig.skeleton, overrides)?;
    let humanoid = map.report(&rig.skeleton);
    if opts.vrm && !humanoid.missing_required.is_empty() {
        return Err(RigError::Invalid(format!(
            "VRM needs these humanoid bones: {} (map them with --map name=Bone)",
            humanoid.missing_required.join(", ")
        )));
    }
    let mut rotated = false;
    if let Some(f) = facing(&rig.skeleton, &map, up)? {
        let r = math::rotation_between(f, [0.0, 0.0, 1.0]);
        if math::dot(f, [0.0, 0.0, 1.0]) < 0.999 {
            rig.transform_model(&Transform {
                rotation: r,
                ..Transform::IDENTITY
            });
            rotated = true;
        }
    }
    if opts.t_pose {
        apply_t_pose(&mut rig, &map, up)?;
    }
    let mut renamed = 0;
    if opts.rename {
        let renames = map.rename_to_unity(&mut rig.skeleton);
        renamed = renames.len();
        for m in &mut rig.meshes {
            for b in &mut m.bones {
                if let Some((_, new)) = renames.iter().find(|(old, _)| old == b) {
                    b.clone_from(new);
                }
            }
        }
        map = HumanoidMap::detect(&rig.skeleton, &[])?;
        for (h, &bi) in &humanoid_indices(&humanoid, &rig.skeleton) {
            map.bones.insert(h.clone(), bi);
        }
    }
    let w = rig.skeleton.world_positions()?;
    let height_m = w.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max)
        - w.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);

    let mut expressions = Vec::new();
    let mut ext = Vec::new();
    if opts.vrm {
        let bones_n = rig.skeleton.len();
        let mut human = Map::new();
        for (h, &bi) in &map.bones {
            human.insert(h.clone(), json!({ "node": bi }));
        }
        let mut preset = Map::new();
        for (expr, names) in EXPRESSIONS {
            let found = rig.meshes.iter().enumerate().find_map(|(mi, m)| {
                names
                    .iter()
                    .find_map(|n| m.find_morph(n))
                    .map(|ti| (mi, ti))
            });
            if let Some((mi, ti)) = found {
                preset.insert((*expr).into(), json!({ "morphTargetBinds": [{ "node": bones_n + mi, "index": ti, "weight": 1.0 }] }));
                expressions.push((*expr).to_string());
            }
        }
        let mut vrm = json!({
            "specVersion": "1.0",
            "meta": {
                "name": opts.meta.name,
                "version": opts.meta.version,
                "authors": opts.meta.authors,
                "licenseUrl": "https://vrm.dev/licenses/1.0/",
                "avatarPermission": "onlyAuthor",
                "allowExcessivelyViolentUsage": false,
                "allowExcessivelySexualUsage": false,
                "commercialUsage": "personalNonProfit",
                "allowPoliticalOrReligiousUsage": false,
                "allowAntisocialOrHateUsage": false,
                "creditNotation": "required",
                "allowRedistribution": false,
                "modification": "prohibited"
            },
            "humanoid": { "humanBones": Value::Object(human) },
        });
        if !preset.is_empty() {
            vrm["expressions"] = json!({ "preset": Value::Object(preset) });
        }
        ext.push(("VRMC_vrm".to_string(), vrm));
    }
    let bytes = write_glb_with_extensions(&rig, &ext)?;
    Ok((
        bytes,
        AvatarExportReport {
            humanoid: map.report(&rig.skeleton),
            renamed,
            rotated_to_face_z: rotated,
            t_pose: opts.t_pose,
            expressions,
            height_m,
        },
    ))
}

/// Re-resolves a mapping report's bones after renaming (humanoid name → index by new name).
fn humanoid_indices(
    rep: &MappingReport,
    skel: &Skeleton,
) -> std::collections::BTreeMap<String, usize> {
    rep.mapped
        .keys()
        .filter_map(|h| {
            skel.find(&crate::humanoid::unity_name(h))
                .map(|i| (h.clone(), i))
        })
        .collect()
}
