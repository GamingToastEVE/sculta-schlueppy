//! glTF 2.0 binary (`.glb`) import and export of skeletons and skinned meshes
//! (`nodes`, `skins`, `inverseBindMatrices`, `JOINTS_n` / `WEIGHTS_n`).

use crate::math::{Transform, Vec3};
use crate::skeleton::{Bone, Skeleton};
use crate::skin::{Influence, MorphTarget, SkinnedMesh};
use crate::RigError;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

const GLB_MAGIC: u32 = 0x4654_6C67;
const CHUNK_JSON: u32 = 0x4E4F_534A;
const CHUNK_BIN: u32 = 0x004E_4942;

/// Rotation that turns Skyrim/Blender Z-up coordinates into glTF Y-up (`(x, y, z) → (x, z, -y)`).
#[must_use]
pub fn z_up_to_y_up() -> Transform {
    Transform {
        rotation: [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
        ..Transform::IDENTITY
    }
}

/// A skeleton with the meshes bound to it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rig {
    pub skeleton: Skeleton,
    pub meshes: Vec<SkinnedMesh>,
}

impl Rig {
    /// Applies a rigid model-space transform to the skeleton and every mesh.
    pub fn transform_model(&mut self, xf: &Transform) {
        self.skeleton.transform_model(xf);
        let inv = xf.inverse();
        for m in &mut self.meshes {
            for p in &mut m.positions {
                *p = xf.apply(*p);
            }
            for ib in &mut m.inverse_bind {
                *ib = ib.compose(&inv);
            }
            let linear = Transform {
                translation: [0.0; 3],
                ..*xf
            };
            for morph in &mut m.morphs {
                for d in &mut morph.deltas {
                    *d = linear.apply(*d);
                }
            }
        }
    }

    /// Scales the whole rig by `k` (e.g. Skyrim units → metres), baking the factor into
    /// bone offsets, vertices and blend shapes so bones keep a scale of 1.
    pub fn scale_uniform(&mut self, k: f64) {
        for b in &mut self.skeleton.bones {
            b.local.translation = crate::math::scale(b.local.translation, k);
        }
        for m in &mut self.meshes {
            for p in &mut m.positions {
                *p = crate::math::scale(*p, k);
            }
            for ib in &mut m.inverse_bind {
                ib.translation = crate::math::scale(ib.translation, k);
            }
            for morph in &mut m.morphs {
                for d in &mut morph.deltas {
                    *d = crate::math::scale(*d, k);
                }
            }
        }
    }
}

#[derive(Default)]
struct BinBuilder {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl BinBuilder {
    fn view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        while self.bin.len() % 4 != 0 {
            self.bin.push(0);
        }
        let mut v = json!({ "buffer": 0, "byteOffset": self.bin.len(), "byteLength": bytes.len() });
        if let Some(t) = target {
            v["target"] = json!(t);
        }
        self.bin.extend_from_slice(bytes);
        self.views.push(v);
        self.views.len() - 1
    }

    fn accessor(
        &mut self,
        bytes: &[u8],
        target: Option<u32>,
        component: u32,
        count: usize,
        ty: &str,
    ) -> usize {
        let view = self.view(bytes, target);
        self.accessors.push(
            json!({ "bufferView": view, "componentType": component, "count": count, "type": ty }),
        );
        self.accessors.len() - 1
    }
}

fn f32s(vals: impl IntoIterator<Item = f64>) -> Vec<u8> {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "glTF stores single-precision floats"
    )]
    let out = vals
        .into_iter()
        .flat_map(|v| (v as f32).to_le_bytes())
        .collect();
    out
}

fn num_arr(v: &[f64]) -> Value {
    Value::Array(v.iter().map(|x| json!(x)).collect())
}

fn bounds(v: &[Vec3]) -> ([f64; 3], [f64; 3]) {
    let mut mn = [f64::INFINITY; 3];
    let mut mx = [f64::NEG_INFINITY; 3];
    for p in v {
        for k in 0..3 {
            mn[k] = mn[k].min(p[k]);
            mx[k] = mx[k].max(p[k]);
        }
    }
    if v.is_empty() {
        return ([0.0; 3], [0.0; 3]);
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "bounds must match the stored f32 values"
    )]
    let round = |a: [f64; 3]| a.map(|x| f64::from(x as f32));
    (round(mn), round(mx))
}

/// Writes a `.glb` with one node per bone, plus one skinned mesh node per mesh.
/// Mesh bones are resolved against `rig.skeleton` by name.
pub fn write_glb(rig: &Rig) -> Result<Vec<u8>, RigError> {
    write_glb_with_extensions(rig, &[])
}

/// Like [`write_glb`], adding top-level glTF extensions (`name`, JSON value), e.g.
/// `VRMC_vrm`. Node layout: bone `i` is node `i`; mesh `k` is node `bones + k` and mesh `k`.
pub fn write_glb_with_extensions(
    rig: &Rig,
    extensions: &[(String, Value)],
) -> Result<Vec<u8>, RigError> {
    let skel = &rig.skeleton;
    skel.validate()?;
    let mut b = BinBuilder::default();
    let mut nodes: Vec<Value> = Vec::new();
    for bone in &skel.bones {
        let mut n = Map::new();
        n.insert("name".into(), json!(bone.name));
        if !bone.local.is_proper_rotation() {
            // Mirrored or skewed rotations (found in real Skyrim skeletons) have no
            // quaternion; glTF allows a plain matrix on non-animated nodes.
            n.insert("matrix".into(), num_arr(&bone.local.to_cols()));
            nodes.push(Value::Object(n));
            continue;
        }
        let (t, q, s) = bone.local.to_trs();
        if t != [0.0; 3] {
            n.insert("translation".into(), num_arr(&t));
        }
        if q != [0.0, 0.0, 0.0, 1.0] {
            n.insert("rotation".into(), num_arr(&q));
        }
        if (s - 1.0).abs() > 0.0 {
            n.insert("scale".into(), num_arr(&[s, s, s]));
        }
        nodes.push(Value::Object(n));
    }
    for (i, bone) in skel.bones.iter().enumerate() {
        if let Some(p) = bone.parent {
            let kids = nodes[p]
                .as_object_mut()
                .map(|o| o.entry("children").or_insert_with(|| json!([])));
            if let Some(Value::Array(a)) = kids {
                a.push(json!(i));
            }
        }
    }
    let mut scene_nodes: Vec<usize> = skel.roots();
    let mut meshes = Vec::new();
    let mut skins = Vec::new();
    for m in &rig.meshes {
        m.validate()?;
        let nv = m.positions.len();
        let mut attrs = Map::new();
        let pos = b.accessor(
            &f32s(m.positions.iter().flatten().copied()),
            Some(34962),
            5126,
            nv,
            "VEC3",
        );
        if nv > 0 {
            let (lo, hi) = bounds(&m.positions);
            b.accessors[pos]["min"] = num_arr(&lo);
            b.accessors[pos]["max"] = num_arr(&hi);
        }
        attrs.insert("POSITION".into(), json!(pos));
        let mut skin_index = None;
        if !m.bones.is_empty() {
            let mut joints = Vec::with_capacity(m.bones.len());
            for name in &m.bones {
                let j = skel.find(name).ok_or_else(|| {
                    RigError::Invalid(format!(
                        "mesh '{}' uses bone '{name}' that is not in the skeleton",
                        m.name
                    ))
                })?;
                joints.push(j);
            }
            let sets = m.max_influences().div_ceil(4).max(1);
            for set in 0..sets {
                let mut jb = Vec::with_capacity(nv * 8);
                let mut wv = Vec::with_capacity(nv * 4);
                for list in &m.weights {
                    let mut sorted = list.clone();
                    sorted.sort_by(|a, b| b.weight.total_cmp(&a.weight));
                    let sum: f32 = sorted.iter().map(|i| i.weight).sum();
                    for k in 0..4 {
                        let (j, w) = sorted.get(set * 4 + k).map_or((0u16, 0.0), |inf| {
                            (
                                u16::try_from(inf.bone).unwrap_or(0),
                                if sum > 0.0 { inf.weight / sum } else { 0.0 },
                            )
                        });
                        jb.extend_from_slice(&j.to_le_bytes());
                        wv.push(f64::from(w));
                    }
                }
                if m.bones.len() > usize::from(u16::MAX) {
                    return Err(RigError::Invalid("too many bones for JOINTS (u16)".into()));
                }
                let ja = b.accessor(&jb, Some(34962), 5123, nv, "VEC4");
                let wa = b.accessor(&f32s(wv), Some(34962), 5126, nv, "VEC4");
                attrs.insert(format!("JOINTS_{set}"), json!(ja));
                attrs.insert(format!("WEIGHTS_{set}"), json!(wa));
            }
            let ibm = b.accessor(
                &f32s(m.inverse_bind.iter().flat_map(Transform::to_cols)),
                None,
                5126,
                m.bones.len(),
                "MAT4",
            );
            skins.push(json!({ "name": m.name, "joints": joints, "inverseBindMatrices": ibm }));
            skin_index = Some(skins.len() - 1);
        }
        let mut prim = json!({ "attributes": Value::Object(attrs), "mode": 4 });
        if !m.triangles.is_empty() {
            let idx: Vec<u8> = m
                .triangles
                .iter()
                .flatten()
                .flat_map(|i| i.to_le_bytes())
                .collect();
            prim["indices"] =
                json!(b.accessor(&idx, Some(34963), 5125, m.triangles.len() * 3, "SCALAR"));
        }
        let mut mesh_json = json!({ "name": m.name, "primitives": [] });
        if !m.morphs.is_empty() {
            let mut targets = Vec::with_capacity(m.morphs.len());
            for morph in &m.morphs {
                let acc = b.accessor(
                    &f32s(morph.deltas.iter().flatten().copied()),
                    Some(34962),
                    5126,
                    nv,
                    "VEC3",
                );
                let (lo, hi) = bounds(&morph.deltas);
                b.accessors[acc]["min"] = num_arr(&lo);
                b.accessors[acc]["max"] = num_arr(&hi);
                targets.push(json!({ "POSITION": acc }));
            }
            prim["targets"] = Value::Array(targets);
            mesh_json["weights"] = Value::Array(m.morphs.iter().map(|_| json!(0.0)).collect());
            mesh_json["extras"] = json!({ "targetNames": m.morphs.iter().map(|t| t.name.clone()).collect::<Vec<_>>() });
        }
        mesh_json["primitives"] = json!([prim]);
        meshes.push(mesh_json);
        let mut node = json!({ "name": m.name, "mesh": meshes.len() - 1 });
        if let Some(s) = skin_index {
            node["skin"] = json!(s);
        }
        nodes.push(node);
        scene_nodes.push(nodes.len() - 1);
    }
    while b.bin.len() % 4 != 0 {
        b.bin.push(0);
    }
    let mut doc = json!({
        "asset": { "version": "2.0", "generator": concat!("sculta-rig ", env!("CARGO_PKG_VERSION")) },
        "scene": 0,
        "scenes": [{ "nodes": scene_nodes }],
        "nodes": nodes,
    });
    if !meshes.is_empty() {
        doc["meshes"] = Value::Array(meshes);
    }
    if !skins.is_empty() {
        doc["skins"] = Value::Array(skins);
    }
    if !extensions.is_empty() {
        doc["extensionsUsed"] = extensions.iter().map(|(n, _)| json!(n)).collect();
        doc["extensions"] = Value::Object(extensions.iter().cloned().collect());
    }
    if !b.bin.is_empty() {
        doc["buffers"] = json!([{ "byteLength": b.bin.len() }]);
        doc["bufferViews"] = Value::Array(b.views);
        doc["accessors"] = Value::Array(b.accessors);
    }
    let mut js = serde_json::to_vec(&doc).map_err(|e| RigError::Gltf(e.to_string()))?;
    while js.len() % 4 != 0 {
        js.push(b' ');
    }
    let total = 12 + 8 + js.len() + if b.bin.is_empty() { 0 } else { 8 + b.bin.len() };
    let u =
        |n: usize| u32::try_from(n).map_err(|_| RigError::Gltf("file larger than 4 GiB".into()));
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&GLB_MAGIC.to_le_bytes());
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&u(total)?.to_le_bytes());
    out.extend_from_slice(&u(js.len())?.to_le_bytes());
    out.extend_from_slice(&CHUNK_JSON.to_le_bytes());
    out.extend_from_slice(&js);
    if !b.bin.is_empty() {
        out.extend_from_slice(&u(b.bin.len())?.to_le_bytes());
        out.extend_from_slice(&CHUNK_BIN.to_le_bytes());
        out.extend_from_slice(&b.bin);
    }
    Ok(out)
}

struct Doc<'a> {
    json: Value,
    bin: &'a [u8],
}

fn gerr(msg: impl Into<String>) -> RigError {
    RigError::Gltf(msg.into())
}

fn idx(v: &Value, key: &str) -> Option<usize> {
    v.get(key)
        .and_then(Value::as_u64)
        .and_then(|x| usize::try_from(x).ok())
}

fn floats<const N: usize>(v: Option<&Value>, default: [f64; N]) -> [f64; N] {
    let mut out = default;
    if let Some(Value::Array(a)) = v {
        for (o, x) in out.iter_mut().zip(a) {
            if let Some(f) = x.as_f64() {
                *o = f;
            }
        }
    }
    out
}

impl Doc<'_> {
    /// Reads accessor `a` as `count` rows of `comps` f64 values.
    fn accessor(&self, a: usize) -> Result<(Vec<f64>, usize), RigError> {
        let acc = self.json["accessors"]
            .get(a)
            .ok_or_else(|| gerr(format!("accessor {a} missing")))?;
        if acc.get("sparse").is_some() {
            return Err(gerr("sparse accessors are not supported"));
        }
        let comps = match acc["type"].as_str().unwrap_or("") {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            "MAT4" => 16,
            other => return Err(gerr(format!("accessor type '{other}' is not supported"))),
        };
        let count = idx(acc, "count").unwrap_or(0);
        let ct = acc["componentType"].as_u64().unwrap_or(0);
        let csize = match ct {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            _ => return Err(gerr(format!("component type {ct} is not supported"))),
        };
        let normalized = acc["normalized"].as_bool().unwrap_or(false);
        let Some(vi) = idx(acc, "bufferView") else {
            return Ok((vec![0.0; count * comps], comps));
        };
        let view = self.json["bufferViews"]
            .get(vi)
            .ok_or_else(|| gerr(format!("bufferView {vi} missing")))?;
        if idx(view, "buffer").unwrap_or(0) != 0 {
            return Err(gerr("only the GLB binary buffer is supported"));
        }
        let base = idx(view, "byteOffset").unwrap_or(0) + idx(acc, "byteOffset").unwrap_or(0);
        let stride = idx(view, "byteStride").unwrap_or(comps * csize);
        let mut out = Vec::with_capacity(count * comps);
        for e in 0..count {
            for c in 0..comps {
                let o = base + e * stride + c * csize;
                let b = self
                    .bin
                    .get(o..o + csize)
                    .ok_or_else(|| gerr("accessor reads past the buffer"))?;
                let v = match ct {
                    5120 => {
                        let x = f64::from(i8::from_le_bytes([b[0]]));
                        if normalized {
                            (x / 127.0).max(-1.0)
                        } else {
                            x
                        }
                    }
                    5121 => {
                        let x = f64::from(b[0]);
                        if normalized {
                            x / 255.0
                        } else {
                            x
                        }
                    }
                    5122 => {
                        let x = f64::from(i16::from_le_bytes([b[0], b[1]]));
                        if normalized {
                            (x / 32767.0).max(-1.0)
                        } else {
                            x
                        }
                    }
                    5123 => {
                        let x = f64::from(u16::from_le_bytes([b[0], b[1]]));
                        if normalized {
                            x / 65535.0
                        } else {
                            x
                        }
                    }
                    5125 => f64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
                    _ => f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
                };
                out.push(v);
            }
        }
        Ok((out, comps))
    }
}

fn node_local(n: &Value) -> Transform {
    if let Some(Value::Array(m)) = n.get("matrix") {
        let mut cols = [0.0; 16];
        for (o, x) in cols.iter_mut().zip(m) {
            *o = x.as_f64().unwrap_or(0.0);
        }
        return Transform::from_cols(&cols);
    }
    Transform::from_trs(
        floats(n.get("translation"), [0.0; 3]),
        floats(n.get("rotation"), [0.0, 0.0, 0.0, 1.0]),
        floats(n.get("scale"), [1.0; 3]),
    )
}

/// Reads a `.glb`: skin joints and all nodes without a mesh become the skeleton; every mesh
/// node becomes a [`SkinnedMesh`].
pub fn read_glb(bytes: &[u8]) -> Result<Rig, RigError> {
    let rd = |o: usize| -> Result<u32, RigError> {
        bytes
            .get(o..o + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .ok_or_else(|| gerr("truncated GLB"))
    };
    if rd(0)? != GLB_MAGIC {
        return Err(gerr("not a binary glTF (.glb) file"));
    }
    let mut off = 12;
    let mut json_val = None;
    let mut bin: &[u8] = &[];
    while off + 8 <= bytes.len() {
        let len = rd(off)? as usize;
        let ty = rd(off + 4)?;
        let data = bytes
            .get(off + 8..off + 8 + len)
            .ok_or_else(|| gerr("truncated GLB chunk"))?;
        match ty {
            CHUNK_JSON => {
                json_val = Some(
                    serde_json::from_slice::<Value>(data)
                        .map_err(|e| gerr(format!("bad JSON chunk: {e}")))?,
                )
            }
            CHUNK_BIN => bin = data,
            _ => {}
        }
        off += 8 + len;
    }
    let doc = Doc {
        json: json_val.ok_or_else(|| gerr("GLB has no JSON chunk"))?,
        bin,
    };
    let empty = Vec::new();
    let nodes = doc.json["nodes"].as_array().unwrap_or(&empty);
    let n = nodes.len();
    let mut parent = vec![None; n];
    for (i, node) in nodes.iter().enumerate() {
        if let Some(Value::Array(kids)) = node.get("children") {
            for k in kids
                .iter()
                .filter_map(Value::as_u64)
                .filter_map(|k| usize::try_from(k).ok())
            {
                if k < n && parent[k].is_none() && k != i {
                    parent[k] = Some(i);
                }
            }
        }
    }
    // World transforms (parent before child via memoized walk; cycles are cut).
    let mut world: Vec<Option<Transform>> = vec![None; n];
    for i in 0..n {
        let mut chain = vec![i];
        let mut cur = parent[i];
        while let Some(p) = cur {
            if world[p].is_some() || chain.contains(&p) || chain.len() > n {
                break;
            }
            chain.push(p);
            cur = parent[p];
        }
        for &c in chain.iter().rev() {
            if world[c].is_some() {
                continue;
            }
            let local = node_local(&nodes[c]);
            world[c] = Some(match parent[c].and_then(|p| world[p]) {
                Some(pw) => pw.compose(&local),
                None => local,
            });
        }
    }
    let world: Vec<Transform> = world.into_iter().map(Option::unwrap_or_default).collect();

    let skins = doc.json["skins"].as_array().unwrap_or(&empty);
    let mut joint_set: HashSet<usize> = HashSet::new();
    for s in skins {
        if let Some(Value::Array(j)) = s.get("joints") {
            joint_set.extend(
                j.iter()
                    .filter_map(Value::as_u64)
                    .filter_map(|x| usize::try_from(x).ok())
                    .filter(|&x| x < n),
            );
        }
    }
    // Every node without a mesh is a bone too, so unweighted bones (and their parents)
    // are kept; skin joints that carry a mesh stay bones as well.
    joint_set.extend((0..n).filter(|&i| nodes[i].get("mesh").is_none()));
    let node_name = |i: usize| {
        nodes[i]["name"]
            .as_str()
            .map_or_else(|| format!("node{i}"), str::to_string)
    };

    // Bones in node order (as written); parent = nearest bone ancestor.
    let mut skeleton = Skeleton::new();
    let mut bone_of_node: HashMap<usize, usize> = HashMap::new();
    let mut used = HashSet::new();
    let mut ordered: Vec<usize> = joint_set.iter().copied().collect();
    ordered.sort_unstable();
    for &i in &ordered {
        bone_of_node.insert(i, skeleton.bones.len());
        let mut name = node_name(i);
        if !used.insert(crate::skeleton::name_key(&name)) {
            name = format!("{name} #{i}");
            used.insert(crate::skeleton::name_key(&name));
        }
        skeleton.bones.push(Bone {
            name,
            parent: None,
            local: world[i],
            nif_flags: None,
        });
    }
    for &i in &ordered {
        let mut cur = parent[i];
        let mut guard = 0;
        while let Some(p) = cur {
            if joint_set.contains(&p) || guard > n {
                break;
            }
            cur = parent[p];
            guard += 1;
        }
        if let (Some(p), Some(&bi)) = (cur.filter(|p| joint_set.contains(p)), bone_of_node.get(&i))
        {
            let pb = bone_of_node[&p];
            skeleton.bones[bi].parent = Some(pb);
            skeleton.bones[bi].local = world[p].inverse().compose(&world[i]);
        }
    }

    let mut meshes = Vec::new();
    for (ni, node) in nodes.iter().enumerate() {
        let Some(mi) = idx(node, "mesh") else {
            continue;
        };
        let mesh_json = doc.json["meshes"]
            .get(mi)
            .ok_or_else(|| gerr(format!("mesh {mi} missing")))?;
        let skin = idx(node, "skin").and_then(|s| skins.get(s));
        let mut sm = SkinnedMesh {
            name: node["name"]
                .as_str()
                .or_else(|| mesh_json["name"].as_str())
                .map_or_else(|| format!("mesh{ni}"), str::to_string),
            ..SkinnedMesh::default()
        };
        if let Some(s) = skin {
            let joints: Vec<usize> = s["joints"]
                .as_array()
                .unwrap_or(&empty)
                .iter()
                .filter_map(Value::as_u64)
                .filter_map(|x| usize::try_from(x).ok())
                .collect();
            for &j in &joints {
                let bi = bone_of_node
                    .get(&j)
                    .ok_or_else(|| gerr(format!("skin joint {j} is not a node")))?;
                sm.bones.push(skeleton.bones[*bi].name.clone());
            }
            sm.inverse_bind = match idx(s, "inverseBindMatrices") {
                Some(a) => {
                    let (v, comps) = doc.accessor(a)?;
                    if comps != 16 || v.len() / 16 != joints.len() {
                        return Err(gerr("inverseBindMatrices count does not match joints"));
                    }
                    v.chunks(16)
                        .map(|c| {
                            let mut m = [0.0; 16];
                            m.copy_from_slice(c);
                            Transform::from_cols(&m)
                        })
                        .collect()
                }
                None => vec![Transform::IDENTITY; joints.len()],
            };
        }
        let mesh_world = if skin.is_some() {
            Transform::IDENTITY
        } else {
            world[ni]
        };
        for prim in mesh_json["primitives"].as_array().unwrap_or(&empty) {
            if prim["mode"].as_u64().unwrap_or(4) != 4 {
                continue;
            }
            let attrs = &prim["attributes"];
            let Some(pa) = idx(attrs, "POSITION") else {
                continue;
            };
            let (pv, _) = doc.accessor(pa)?;
            let base = sm.positions.len();
            let count = pv.len() / 3;
            sm.positions.extend(
                pv.chunks(3)
                    .map(|c| mesh_world.apply([c[0], c[1], c[2]]) as Vec3),
            );
            sm.weights
                .extend(std::iter::repeat_with(Vec::new).take(count));
            let base32 = u32::try_from(base).map_err(|_| gerr("too many vertices"))?;
            match idx(prim, "indices") {
                Some(ia) => {
                    let (iv, _) = doc.accessor(ia)?;
                    #[expect(
                        clippy::cast_possible_truncation,
                        reason = "indices are integer-valued and range-checked below"
                    )]
                    let tris = iv.chunks_exact(3).map(|c| {
                        [
                            c[0] as u32 + base32,
                            c[1] as u32 + base32,
                            c[2] as u32 + base32,
                        ]
                    });
                    sm.triangles.extend(tris);
                }
                None => {
                    for k in (0..count / 3).map(|k| u32::try_from(k * 3).unwrap_or(0) + base32) {
                        sm.triangles.push([k, k + 1, k + 2]);
                    }
                }
            }
            let names = mesh_json["extras"]["targetNames"].as_array();
            for (t, target) in prim["targets"]
                .as_array()
                .unwrap_or(&empty)
                .iter()
                .enumerate()
            {
                if sm.morphs.len() <= t {
                    let name = names
                        .and_then(|n| n.get(t))
                        .and_then(Value::as_str)
                        .map_or_else(|| format!("morph{t}"), str::to_string);
                    sm.morphs.push(MorphTarget {
                        name,
                        deltas: Vec::new(),
                    });
                }
                let morph = &mut sm.morphs[t];
                morph.deltas.resize(base, [0.0; 3]);
                if let Some(acc) = idx(target, "POSITION") {
                    let (dv, _) = doc.accessor(acc)?;
                    let lin = Transform {
                        translation: [0.0; 3],
                        ..mesh_world
                    };
                    morph
                        .deltas
                        .extend(dv.chunks(3).map(|c| lin.apply([c[0], c[1], c[2]])));
                }
                morph.deltas.resize(base + count, [0.0; 3]);
            }
            if skin.is_some() {
                let mut set = 0;
                while let (Some(ja), Some(wa)) = (
                    idx(attrs, &format!("JOINTS_{set}")),
                    idx(attrs, &format!("WEIGHTS_{set}")),
                ) {
                    let (jv, _) = doc.accessor(ja)?;
                    let (wv, _) = doc.accessor(wa)?;
                    for (v, (js, ws)) in jv.chunks(4).zip(wv.chunks(4)).enumerate() {
                        for (&j, &w) in js.iter().zip(ws) {
                            #[expect(
                                clippy::cast_possible_truncation,
                                reason = "joint indices are small integers"
                            )]
                            let (bone, weight) = (j as u32, w as f32);
                            if weight > 0.0 && (bone as usize) < sm.bones.len() {
                                sm.weights[base + v].push(Influence { bone, weight });
                            }
                        }
                    }
                    set += 1;
                }
            }
        }
        let nv = sm.positions.len();
        for morph in &mut sm.morphs {
            morph.deltas.resize(nv, [0.0; 3]);
        }
        sm.triangles
            .retain(|t| t.iter().all(|&k| (k as usize) < nv));
        meshes.push(sm);
    }
    Ok(Rig { skeleton, meshes })
}
