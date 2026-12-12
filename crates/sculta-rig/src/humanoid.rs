//! Humanoid bone mapping (Unity Humanoid / VRM 1.0 bone names) with automatic detection
//! of Skyrim, Mixamo, Blender/Rigify, VRoid and Unity/VRChat naming schemes.

use crate::skeleton::Skeleton;
use crate::RigError;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};

/// One humanoid bone: VRM 1.0 name, whether VRM/Unity require it, and name aliases.
/// Aliases are normalized (see [`normalize_name`]); `{s}` is replaced by the side letter
/// (`l`/`r`); side-less aliases of sided bones also match with left/right prefixes or
/// suffixes (`LeftArm`, `arm.L`, `L_Arm`, ...).
struct HumanBoneDef {
    name: &'static str,
    required: bool,
    /// Expected humanoid ancestors (the first one that is mapped must be an ancestor).
    parents: &'static [&'static str],
    aliases: &'static [&'static str],
}

macro_rules! hb {
    ($name:expr, $req:expr, [$($p:expr),*], [$($a:expr),*]) => {
        HumanBoneDef { name: $name, required: $req, parents: &[$($p),*], aliases: &[$($a),*] }
    };
}

const CENTER: &[HumanBoneDef] = &[
    hb!("hips", true, [], ["hips", "hip", "pelvis", "npcpelvispelv"]),
    hb!(
        "spine",
        true,
        ["hips"],
        [
            "spine",
            "spine0",
            "spine00",
            "spine01",
            "abdomen",
            "npcspinespn0"
        ]
    ),
    hb!(
        "chest",
        false,
        ["spine"],
        ["chest", "spine1", "spine02", "npcspine1spn1"]
    ),
    hb!(
        "upperChest",
        false,
        ["chest"],
        ["upperchest", "spine2", "spine03", "npcspine2spn2"]
    ),
    hb!(
        "neck",
        false,
        ["upperChest", "chest", "spine"],
        ["neck", "neck1", "neck01", "npcneckneck"]
    ),
    hb!(
        "head",
        true,
        ["neck", "upperChest", "chest", "spine"],
        ["head", "npcheadhead"]
    ),
    hb!("jaw", false, ["head"], ["jaw", "npcjaw"]),
];

/// Side-less definitions; `left`/`right` versions are generated.
const SIDED: &[HumanBoneDef] = &[
    hb!("Eye", false, ["head"], ["eye", "npc{s}eye"]),
    hb!(
        "UpperLeg",
        true,
        ["hips"],
        ["upperleg", "upleg", "thigh", "leg", "npc{s}thigh{s}thg"]
    ),
    hb!(
        "LowerLeg",
        true,
        ["UpperLeg"],
        [
            "lowerleg",
            "knee",
            "calf",
            "shin",
            "leg",
            "npc{s}calf{s}clf"
        ]
    ),
    hb!(
        "Foot",
        true,
        ["LowerLeg"],
        ["foot", "ankle", "npc{s}foot{s}ft"]
    ),
    hb!(
        "Toes",
        false,
        ["Foot"],
        ["toes", "toe", "toebase", "toe0", "npc{s}toe0{s}toe"]
    ),
    hb!(
        "Shoulder",
        false,
        ["upperChest", "chest", "spine"],
        ["shoulder", "clavicle", "npc{s}clavicle{s}clv"]
    ),
    hb!(
        "UpperArm",
        true,
        ["Shoulder", "upperChest", "chest", "spine"],
        ["upperarm", "arm", "npc{s}upperarm{s}uar"]
    ),
    hb!(
        "LowerArm",
        true,
        ["UpperArm"],
        ["lowerarm", "forearm", "elbow", "npc{s}forearm{s}lar"]
    ),
    hb!(
        "Hand",
        true,
        ["LowerArm"],
        ["hand", "wrist", "npc{s}hand{s}hnd"]
    ),
    hb!(
        "ThumbMetacarpal",
        false,
        ["Hand"],
        [
            "thumbmetacarpal",
            "thumb1",
            "thumb01",
            "handthumb1",
            "thumbproximal0",
            "npc{s}finger00{s}f00"
        ]
    ),
    hb!(
        "ThumbProximal",
        false,
        ["ThumbMetacarpal"],
        [
            "thumbproximal",
            "thumb2",
            "thumb02",
            "handthumb2",
            "npc{s}finger01{s}f01"
        ]
    ),
    hb!(
        "ThumbDistal",
        false,
        ["ThumbProximal"],
        [
            "thumbdistal",
            "thumb3",
            "thumb03",
            "handthumb3",
            "npc{s}finger02{s}f02"
        ]
    ),
    hb!(
        "IndexProximal",
        false,
        ["Hand"],
        [
            "indexproximal",
            "index1",
            "index01",
            "handindex1",
            "indexfinger1",
            "npc{s}finger10{s}f10"
        ]
    ),
    hb!(
        "IndexIntermediate",
        false,
        ["IndexProximal"],
        [
            "indexintermediate",
            "index2",
            "index02",
            "handindex2",
            "indexfinger2",
            "npc{s}finger11{s}f11"
        ]
    ),
    hb!(
        "IndexDistal",
        false,
        ["IndexIntermediate"],
        [
            "indexdistal",
            "index3",
            "index03",
            "handindex3",
            "indexfinger3",
            "npc{s}finger12{s}f12"
        ]
    ),
    hb!(
        "MiddleProximal",
        false,
        ["Hand"],
        [
            "middleproximal",
            "middle1",
            "middle01",
            "handmiddle1",
            "middlefinger1",
            "npc{s}finger20{s}f20"
        ]
    ),
    hb!(
        "MiddleIntermediate",
        false,
        ["MiddleProximal"],
        [
            "middleintermediate",
            "middle2",
            "middle02",
            "handmiddle2",
            "middlefinger2",
            "npc{s}finger21{s}f21"
        ]
    ),
    hb!(
        "MiddleDistal",
        false,
        ["MiddleIntermediate"],
        [
            "middledistal",
            "middle3",
            "middle03",
            "handmiddle3",
            "middlefinger3",
            "npc{s}finger22{s}f22"
        ]
    ),
    hb!(
        "RingProximal",
        false,
        ["Hand"],
        [
            "ringproximal",
            "ring1",
            "ring01",
            "handring1",
            "ringfinger1",
            "npc{s}finger30{s}f30"
        ]
    ),
    hb!(
        "RingIntermediate",
        false,
        ["RingProximal"],
        [
            "ringintermediate",
            "ring2",
            "ring02",
            "handring2",
            "ringfinger2",
            "npc{s}finger31{s}f31"
        ]
    ),
    hb!(
        "RingDistal",
        false,
        ["RingIntermediate"],
        [
            "ringdistal",
            "ring3",
            "ring03",
            "handring3",
            "ringfinger3",
            "npc{s}finger32{s}f32"
        ]
    ),
    hb!(
        "LittleProximal",
        false,
        ["Hand"],
        [
            "littleproximal",
            "little1",
            "little01",
            "pinky1",
            "pinky01",
            "handpinky1",
            "littlefinger1",
            "npc{s}finger40{s}f40"
        ]
    ),
    hb!(
        "LittleIntermediate",
        false,
        ["LittleProximal"],
        [
            "littleintermediate",
            "little2",
            "little02",
            "pinky2",
            "pinky02",
            "handpinky2",
            "littlefinger2",
            "npc{s}finger41{s}f41"
        ]
    ),
    hb!(
        "LittleDistal",
        false,
        ["LittleIntermediate"],
        [
            "littledistal",
            "little3",
            "little03",
            "pinky3",
            "pinky03",
            "handpinky3",
            "littlefinger3",
            "npc{s}finger42{s}f42"
        ]
    ),
];

/// A humanoid bone definition resolved for one side.
#[derive(Debug, Clone)]
struct Def {
    name: String,
    required: bool,
    parents: Vec<String>,
    aliases: Vec<String>,
}

fn sided_name(side: &str, base: &str) -> String {
    format!("{side}{base}")
}

fn defs() -> Vec<Def> {
    let mut out: Vec<Def> = CENTER
        .iter()
        .map(|d| Def {
            name: d.name.into(),
            required: d.required,
            parents: d.parents.iter().map(|p| (*p).to_string()).collect(),
            aliases: d.aliases.iter().map(|a| (*a).to_string()).collect(),
        })
        .collect();
    for (side, letter, word) in [("left", "l", "left"), ("right", "r", "right")] {
        for d in SIDED {
            let mut aliases = Vec::new();
            for a in d.aliases {
                if a.contains("{s}") {
                    aliases.push(a.replace("{s}", letter));
                } else {
                    for v in [
                        format!("{word}{a}"),
                        format!("{a}{word}"),
                        format!("{letter}{a}"),
                        format!("{a}{letter}"),
                    ] {
                        aliases.push(v);
                    }
                }
            }
            let parents = d
                .parents
                .iter()
                .map(|p| {
                    if p.starts_with(char::is_uppercase) {
                        sided_name(side, p)
                    } else {
                        (*p).to_string()
                    }
                })
                .collect();
            out.push(Def {
                name: sided_name(side, d.name),
                required: d.required,
                parents,
                aliases,
            });
        }
    }
    out
}

/// Every VRM 1.0 humanoid bone name, in mapping order.
#[must_use]
pub fn human_bone_names() -> Vec<String> {
    defs().into_iter().map(|d| d.name).collect()
}

/// Names VRM 1.0 / Unity Humanoid cannot do without.
#[must_use]
pub fn required_bone_names() -> Vec<String> {
    defs()
        .into_iter()
        .filter(|d| d.required)
        .map(|d| d.name)
        .collect()
}

/// Lower-case letters and digits only, with common rig prefixes removed
/// (`mixamorig:`, `J_Bip_C_`, `Bip01`, `DEF-`, `ValveBiped.`).
#[must_use]
pub fn normalize_name(name: &str) -> String {
    let after_colon = name.rsplit(':').next().unwrap_or(name);
    let mut n: String = after_colon
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    for prefix in [
        "mixamorig",
        "jbipc",
        "jbip",
        "valvebipedbip01",
        "valvebiped",
        "bip001",
        "bip01",
        "def",
    ] {
        if let Some(rest) = n.strip_prefix(prefix) {
            if !rest.is_empty() {
                n = rest.to_string();
                break;
            }
        }
    }
    n
}

/// Unity-style bone name for a VRM humanoid name (`leftUpperArm` → `LeftUpperArm`).
#[must_use]
pub fn unity_name(vrm_name: &str) -> String {
    let mut c = vrm_name.chars();
    c.next().map_or_else(String::new, |f| {
        let mut out = f.to_ascii_uppercase().to_string();
        out.push_str(c.as_str());
        out
    })
}

/// Humanoid bone name → skeleton bone index.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct HumanoidMap {
    pub bones: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct MappingReport {
    /// Humanoid name → skeleton bone name.
    pub mapped: BTreeMap<String, String>,
    pub missing_required: Vec<String>,
    pub hierarchy_issues: Vec<String>,
}

impl HumanoidMap {
    /// Detects humanoid bones by name. `overrides` (`humanoid name`, `skeleton bone name`)
    /// win over detection.
    pub fn detect(skel: &Skeleton, overrides: &[(String, String)]) -> Result<Self, RigError> {
        let all = defs();
        let valid: HashSet<&str> = all.iter().map(|d| d.name.as_str()).collect();
        let mut map = Self::default();
        let mut used = HashSet::new();
        for (h, bone) in overrides {
            let Some(hname) = all
                .iter()
                .find(|d| d.name.eq_ignore_ascii_case(h))
                .map(|d| d.name.clone())
            else {
                return Err(RigError::Invalid(format!(
                    "unknown humanoid bone '{h}' (valid: {})",
                    valid.iter().copied().collect::<Vec<_>>().join(", ")
                )));
            };
            let bi = skel.find(bone).ok_or_else(|| {
                RigError::Invalid(format!("bone '{bone}' is not in the skeleton"))
            })?;
            map.bones.insert(hname, bi);
            used.insert(bi);
        }
        let mut by_norm: HashMap<String, usize> = HashMap::new();
        for (i, b) in skel.bones.iter().enumerate() {
            by_norm.entry(normalize_name(&b.name)).or_insert(i);
        }
        for d in &all {
            if map.bones.contains_key(&d.name) {
                continue;
            }
            if let Some(&bi) = d
                .aliases
                .iter()
                .filter_map(|a| by_norm.get(a))
                .find(|bi| !used.contains(*bi))
            {
                map.bones.insert(d.name.clone(), bi);
                used.insert(bi);
            }
        }
        Ok(map)
    }

    #[must_use]
    pub fn get(&self, human: &str) -> Option<usize> {
        self.bones.get(human).copied()
    }

    /// Lists mapped bones, missing required bones and hierarchy problems.
    #[must_use]
    pub fn report(&self, skel: &Skeleton) -> MappingReport {
        let mut rep = MappingReport::default();
        for (h, &bi) in &self.bones {
            if let Some(b) = skel.bones.get(bi) {
                rep.mapped.insert(h.clone(), b.name.clone());
            }
        }
        for d in defs() {
            if d.required && !self.bones.contains_key(&d.name) {
                rep.missing_required.push(d.name.clone());
            }
            let Some(&child) = self.bones.get(&d.name) else {
                continue;
            };
            if let Some(parent_h) = d.parents.iter().find(|p| self.bones.contains_key(*p)) {
                let parent = self.bones[parent_h];
                if !is_ancestor(skel, parent, child) {
                    rep.hierarchy_issues.push(format!(
                        "{} ('{}') is not below {} ('{}')",
                        d.name, skel.bones[child].name, parent_h, skel.bones[parent].name
                    ));
                }
            }
        }
        rep
    }

    /// Renames mapped skeleton bones to Unity humanoid names (`LeftUpperArm`, ...). Other
    /// bones that already use such a name get a `_orig` suffix. Returns old → new names.
    pub fn rename_to_unity(&self, skel: &mut Skeleton) -> Vec<(String, String)> {
        let targets: HashMap<usize, String> = self
            .bones
            .iter()
            .map(|(h, &bi)| (bi, unity_name(h)))
            .collect();
        let target_names: HashSet<String> =
            targets.values().map(|n| n.to_ascii_lowercase()).collect();
        let mut renames = Vec::new();
        for (i, b) in skel.bones.iter_mut().enumerate() {
            if !targets.contains_key(&i) && target_names.contains(&b.name.to_ascii_lowercase()) {
                let new = format!("{}_orig", b.name);
                renames.push((b.name.clone(), new.clone()));
                b.name = new;
            }
        }
        for (i, new) in targets {
            if let Some(b) = skel.bones.get_mut(i) {
                if b.name != new {
                    renames.push((b.name.clone(), new.clone()));
                    b.name = new;
                }
            }
        }
        renames
    }
}

/// `true` when `ancestor` is a strict ancestor of `bone`.
#[must_use]
pub fn is_ancestor(skel: &Skeleton, ancestor: usize, bone: usize) -> bool {
    let mut cur = skel.bones.get(bone).and_then(|b| b.parent);
    let mut guard = 0;
    while let Some(p) = cur {
        if p == ancestor {
            return true;
        }
        guard += 1;
        if guard > skel.len() {
            return false;
        }
        cur = skel.bones.get(p).and_then(|b| b.parent);
    }
    false
}

/// Parses `human=Bone Name` overrides.
pub fn parse_overrides(items: &[String]) -> Result<Vec<(String, String)>, RigError> {
    items
        .iter()
        .map(|s| {
            s.split_once('=')
                .map(|(h, b)| (h.trim().to_string(), b.trim().to_string()))
                .filter(|(h, b)| !h.is_empty() && !b.is_empty())
                .ok_or_else(|| {
                    RigError::Invalid(format!(
                        "mapping '{s}' must look like leftUpperArm=Bone Name"
                    ))
                })
        })
        .collect()
}
