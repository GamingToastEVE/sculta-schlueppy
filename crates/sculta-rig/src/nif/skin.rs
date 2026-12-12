//! Reading skinned shapes: `BSTriShape` / `BSDynamicTriShape` (SSE) and `NiTriShape` (LE),
//! with `NiSkinInstance` / `BSDismemberSkinInstance`, `NiSkinData` and `NiSkinPartition`.

use super::io::Reader;
use super::{AvObject, BlockData, NifFile};
use crate::math::{Transform, Vec3};
use crate::skin::{Influence, SkinnedMesh};
use crate::RigError;

/// Vertex attribute flags of a `BSVertexDesc` (bits 44.. of the descriptor).
const VA_VERTEX: u64 = 0x001;
const VA_SKINNED: u64 = 0x040;

struct ShapeGeom {
    av: AvObject,
    skin: i32,
    data: i32,
    positions: Vec<Vec3>,
    triangles: Vec<[u32; 3]>,
    /// Vertex count announced by the shape, when the geometry lives elsewhere.
    vertex_count: usize,
}

fn read_tris_u16(r: &mut Reader<'_>, n: usize) -> Result<Vec<[u32; 3]>, RigError> {
    r.check_len(n, 6)?;
    (0..n)
        .map(|_| {
            Ok([
                u32::from(r.u16()?),
                u32::from(r.u16()?),
                u32::from(r.u16()?),
            ])
        })
        .collect()
}

/// Positions from packed SSE vertex data (`BSVertexDataSSE`: positions are full floats).
fn positions_from_vertex_data(data: &[u8], desc: u64) -> Result<Vec<Vec3>, RigError> {
    let size = ((desc & 0xF) * 4) as usize;
    let attrs = desc >> 44;
    if size == 0 || attrs & VA_VERTEX == 0 {
        return Ok(Vec::new());
    }
    if size < 12 || data.len() % size != 0 {
        return Err(RigError::Nif(format!(
            "vertex data of {} bytes does not split into {size}-byte vertices",
            data.len()
        )));
    }
    Ok(data
        .chunks_exact(size)
        .map(|v| {
            let f = |o: usize| f64::from(f32::from_le_bytes([v[o], v[o + 1], v[o + 2], v[o + 3]]));
            [f(0), f(4), f(8)]
        })
        .collect())
}

fn read_bs_tri_shape(bytes: &[u8], bs_version: u32, dynamic: bool) -> Result<ShapeGeom, RigError> {
    let mut r = Reader::new(bytes);
    let av = AvObject::read(&mut r)?;
    let _sphere = [r.f32()?, r.f32()?, r.f32()?, r.f32()?];
    let skin = r.i32()?;
    let _shader = r.i32()?;
    let _alpha = r.i32()?;
    let desc = r.u64()?;
    let num_tris = if bs_version >= 130 {
        r.u32()? as usize
    } else {
        usize::from(r.u16()?)
    };
    let num_verts = usize::from(r.u16()?);
    let data_size = r.u32()? as usize;
    let mut positions = Vec::new();
    let mut triangles = Vec::new();
    if data_size > 0 {
        let raw = r.bytes(data_size)?;
        positions = positions_from_vertex_data(raw, desc)?;
        triangles = read_tris_u16(&mut r, num_tris)?;
    }
    if dynamic {
        if bs_version == 100 {
            let particle_size = r.u32()? as usize;
            if particle_size > 0 {
                r.bytes(num_verts * 6 * 2 + num_tris * 6)?;
            }
        }
        let dyn_size = r.u32()? as usize;
        if dyn_size >= num_verts * 16 && num_verts > 0 {
            let mut dp = Vec::with_capacity(num_verts);
            for _ in 0..dyn_size / 16 {
                let v = [r.f32()?, r.f32()?, r.f32()?, r.f32()?];
                dp.push([f64::from(v[0]), f64::from(v[1]), f64::from(v[2])]);
            }
            dp.truncate(num_verts);
            positions = dp;
        }
    }
    Ok(ShapeGeom {
        av,
        skin,
        data: -1,
        positions,
        triangles,
        vertex_count: num_verts,
    })
}

fn read_ni_tri_shape(bytes: &[u8]) -> Result<ShapeGeom, RigError> {
    let mut r = Reader::new(bytes);
    let av = AvObject::read(&mut r)?;
    let data = r.i32()?;
    let skin = r.i32()?;
    Ok(ShapeGeom {
        av,
        skin,
        data,
        positions: Vec::new(),
        triangles: Vec::new(),
        vertex_count: 0,
    })
}

/// `NiTriShapeData` vertices, then (best effort) its triangles.
fn read_ni_tri_shape_data(bytes: &[u8]) -> Result<(Vec<Vec3>, Vec<[u32; 3]>), RigError> {
    let mut r = Reader::new(bytes);
    let _group = r.i32()?;
    let nv = usize::from(r.u16()?);
    let _keep = r.u8()?;
    let _compress = r.u8()?;
    let has_verts = r.u8()? != 0;
    let mut positions = Vec::new();
    if has_verts {
        r.check_len(nv, 12)?;
        for _ in 0..nv {
            let v = r.vec3()?;
            positions.push(v.map(f64::from));
        }
    }
    let tris = (|| -> Result<Vec<[u32; 3]>, RigError> {
        let flags = r.u16()?;
        let _material_crc = r.u32()?;
        let has_normals = r.u8()? != 0;
        if has_normals {
            r.bytes(nv * 12)?;
            if flags & 0x1000 != 0 {
                r.bytes(nv * 24)?;
            }
        }
        r.bytes(16)?; // center + radius
        if r.u8()? != 0 {
            r.bytes(nv * 16)?;
        }
        let uv_sets = usize::from(flags & 1);
        r.bytes(uv_sets * nv * 8)?;
        let _consistency = r.u16()?;
        let _additional = r.i32()?;
        let nt = usize::from(r.u16()?);
        let _points = r.u32()?;
        if r.u8()? == 0 {
            return Ok(Vec::new());
        }
        read_tris_u16(&mut r, nt)
    })()
    .unwrap_or_default();
    Ok((positions, tris))
}

struct SkinInstance {
    data: i32,
    partition: i32,
    bones: Vec<i32>,
}

fn read_skin_instance(bytes: &[u8]) -> Result<SkinInstance, RigError> {
    let mut r = Reader::new(bytes);
    let data = r.i32()?;
    let partition = r.i32()?;
    let _root = r.i32()?;
    let bones = r.refs_u32()?;
    Ok(SkinInstance {
        data,
        partition,
        bones,
    })
}

fn read_ni_transform(r: &mut Reader<'_>) -> Result<Transform, RigError> {
    let rot = r.mat3()?;
    let t = r.vec3()?;
    let s = r.f32()?;
    let mut av_rot = [[0.0; 3]; 3];
    for (i, row) in rot.iter().enumerate() {
        for (j, v) in row.iter().enumerate() {
            av_rot[i][j] = f64::from(*v);
        }
    }
    Ok(Transform {
        translation: t.map(f64::from),
        rotation: av_rot,
        scale: f64::from(s),
    })
}

struct SkinData {
    skin_transform: Transform,
    bone_transforms: Vec<Transform>,
    /// Per bone: (vertex, weight); empty when the file stores no weights here.
    weights: Vec<Vec<(u16, f32)>>,
    has_weights: bool,
}

fn read_skin_data(bytes: &[u8]) -> Result<SkinData, RigError> {
    let mut r = Reader::new(bytes);
    let skin_transform = read_ni_transform(&mut r)?;
    let nb = r.count(56)?;
    let has_weights = r.u8()? != 0;
    let mut bone_transforms = Vec::with_capacity(nb);
    let mut weights = Vec::with_capacity(nb);
    for _ in 0..nb {
        bone_transforms.push(read_ni_transform(&mut r)?);
        r.bytes(16)?; // bounding sphere
        let nv = usize::from(r.u16()?);
        let mut list = Vec::new();
        if has_weights {
            r.check_len(nv, 6)?;
            for _ in 0..nv {
                list.push((r.u16()?, r.f32()?));
            }
        }
        weights.push(list);
    }
    Ok(SkinData {
        skin_transform,
        bone_transforms,
        weights,
        has_weights,
    })
}

struct Partition {
    bones: Vec<u16>,
    vertex_map: Vec<u16>,
    weights: Vec<f32>,
    bone_indices: Vec<u8>,
    weights_per_vertex: usize,
    triangles: Vec<[u32; 3]>,
    global_triangles: Vec<[u32; 3]>,
}

struct SkinPartition {
    positions: Vec<Vec3>,
    partitions: Vec<Partition>,
}

fn read_skin_partition(bytes: &[u8], bs_version: u32) -> Result<SkinPartition, RigError> {
    let mut r = Reader::new(bytes);
    let np = r.count(10)?;
    let sse = bs_version == 100;
    let mut positions = Vec::new();
    if sse {
        let data_size = r.u32()? as usize;
        let _vertex_size = r.u32()?;
        let desc = r.u64()?;
        if data_size > 0 {
            let raw = r.bytes(data_size)?;
            positions = positions_from_vertex_data(raw, desc)?;
        }
    }
    let mut partitions = Vec::with_capacity(np);
    for _ in 0..np {
        let nv = usize::from(r.u16()?);
        let nt = usize::from(r.u16()?);
        let nb = usize::from(r.u16()?);
        let ns = usize::from(r.u16()?);
        let nw = usize::from(r.u16()?);
        let bones = (0..nb).map(|_| r.u16()).collect::<Result<Vec<_>, _>>()?;
        let vertex_map = if r.u8()? != 0 {
            (0..nv).map(|_| r.u16()).collect::<Result<Vec<_>, _>>()?
        } else {
            Vec::new()
        };
        let weights = if r.u8()? != 0 {
            r.check_len(nv * nw, 4)?;
            (0..nv * nw)
                .map(|_| r.f32())
                .collect::<Result<Vec<_>, _>>()?
        } else {
            Vec::new()
        };
        let strip_lengths = (0..ns).map(|_| r.u16()).collect::<Result<Vec<_>, _>>()?;
        let mut triangles = Vec::new();
        if r.u8()? != 0 {
            if ns == 0 {
                triangles = read_tris_u16(&mut r, nt)?;
            } else {
                for len in strip_lengths {
                    let strip = (0..len).map(|_| r.u16()).collect::<Result<Vec<_>, _>>()?;
                    for k in 2..strip.len() {
                        let (a, b, c) = (strip[k - 2], strip[k - 1], strip[k]);
                        if a == b || b == c || a == c {
                            continue;
                        }
                        let t = if k % 2 == 0 { [a, b, c] } else { [a, c, b] };
                        triangles.push(t.map(u32::from));
                    }
                }
            }
        }
        let bone_indices = if r.u8()? != 0 {
            r.bytes(nv * nw)?.to_vec()
        } else {
            Vec::new()
        };
        let mut global_triangles = Vec::new();
        if sse {
            let _lod = r.u8()?;
            let _global_vb = r.u8()?;
            let _desc = r.u64()?;
            global_triangles = read_tris_u16(&mut r, nt)?;
        }
        partitions.push(Partition {
            bones,
            vertex_map,
            weights,
            bone_indices,
            weights_per_vertex: nw,
            triangles,
            global_triangles,
        });
    }
    Ok(SkinPartition {
        positions,
        partitions,
    })
}

fn raw<'a>(nif: &'a NifFile, r: i32, want: &[&str]) -> Option<&'a [u8]> {
    let b = nif.block(r)?;
    if !want.contains(&b.type_name.as_str()) {
        return None;
    }
    match &b.data {
        BlockData::Raw(bytes) => Some(bytes),
        BlockData::Node(_) => None,
    }
}

/// Reads every triangle shape of the file. Shapes without a skin come back with no bones.
pub fn read_skinned_meshes(nif: &NifFile) -> Result<Vec<SkinnedMesh>, RigError> {
    let bsv = nif.header.bs_version;
    let mut out = Vec::new();
    for (i, b) in nif.blocks.iter().enumerate() {
        let BlockData::Raw(bytes) = &b.data else {
            continue;
        };
        let ctx = |e: RigError| RigError::Nif(format!("block {i} ({}): {e}", b.type_name));
        let mut geom = match b.type_name.as_str() {
            "BSTriShape" | "BSMeshLODTriShape" => {
                read_bs_tri_shape(bytes, bsv, false).map_err(ctx)?
            }
            "BSDynamicTriShape" => read_bs_tri_shape(bytes, bsv, true).map_err(ctx)?,
            "NiTriShape" => read_ni_tri_shape(bytes).map_err(ctx)?,
            _ => continue,
        };
        if geom.data >= 0 {
            if let Some(d) = raw(nif, geom.data, &["NiTriShapeData"]) {
                let (p, t) = read_ni_tri_shape_data(d)
                    .map_err(|e| RigError::Nif(format!("NiTriShapeData {}: {e}", geom.data)))?;
                geom.positions = p;
                geom.triangles = t;
            }
        }
        let name = nif
            .string(geom.av.name)
            .map_or_else(|| format!("{} #{i}", b.type_name), str::to_string);
        let mut mesh = SkinnedMesh {
            name,
            ..SkinnedMesh::default()
        };

        let skin = raw(
            nif,
            geom.skin,
            &["NiSkinInstance", "BSDismemberSkinInstance"],
        )
        .map(read_skin_instance)
        .transpose()
        .map_err(|e| RigError::Nif(format!("skin instance {}: {e}", geom.skin)))?;
        let mut partition = None;
        let mut data = None;
        if let Some(si) = &skin {
            partition = raw(nif, si.partition, &["NiSkinPartition"])
                .map(|p| read_skin_partition(p, bsv))
                .transpose()
                .map_err(|e| RigError::Nif(format!("NiSkinPartition {}: {e}", si.partition)))?;
            data = raw(nif, si.data, &["NiSkinData"])
                .map(read_skin_data)
                .transpose()
                .map_err(|e| RigError::Nif(format!("NiSkinData {}: {e}", si.data)))?;
        }
        if geom.positions.is_empty() {
            if let Some(p) = &partition {
                geom.positions = p.positions.clone();
            }
        }
        if geom.triangles.is_empty() {
            if let Some(p) = &partition {
                for part in &p.partitions {
                    if !part.global_triangles.is_empty() {
                        geom.triangles.extend(&part.global_triangles);
                    } else {
                        for t in &part.triangles {
                            let m = |k: u32| {
                                part.vertex_map.get(k as usize).map_or(k, |&g| u32::from(g))
                            };
                            geom.triangles.push([m(t[0]), m(t[1]), m(t[2])]);
                        }
                    }
                }
            }
        }
        let nv = geom.positions.len().max(geom.vertex_count);
        if geom.positions.len() < nv {
            geom.positions.resize(nv, [0.0; 3]);
        }
        mesh.positions = geom.positions;
        mesh.triangles = geom
            .triangles
            .into_iter()
            .filter(|t| t.iter().all(|&k| (k as usize) < nv))
            .collect();
        mesh.weights = vec![Vec::new(); nv];

        if let Some(si) = &skin {
            for (k, &br) in si.bones.iter().enumerate() {
                let bname = nif
                    .block_name(br)
                    .map_or_else(|| format!("bone{k}"), str::to_string);
                mesh.bones.push(bname);
                let ib = data
                    .as_ref()
                    .and_then(|d| {
                        d.bone_transforms
                            .get(k)
                            .map(|bt| bt.compose(&d.skin_transform))
                    })
                    .unwrap_or(Transform::IDENTITY);
                mesh.inverse_bind.push(ib);
            }
            let nb = mesh.bones.len();
            let add = |v: usize, bone: usize, w: f32, mesh: &mut SkinnedMesh| {
                if w > 0.0 && v < nv && bone < nb {
                    let list = &mut mesh.weights[v];
                    if !list.iter().any(|inf| inf.bone as usize == bone) {
                        list.push(Influence {
                            bone: bone as u32,
                            weight: w,
                        });
                    }
                }
            };
            match (&data, &partition) {
                (Some(d), _) if d.has_weights => {
                    for (bone, list) in d.weights.iter().enumerate() {
                        for &(v, w) in list {
                            add(usize::from(v), bone, w, &mut mesh);
                        }
                    }
                }
                (_, Some(p)) => {
                    for part in &p.partitions {
                        let nw = part.weights_per_vertex;
                        if nw == 0 || part.weights.len() != part.bone_indices.len() {
                            continue;
                        }
                        for (j, (ws, bis)) in part
                            .weights
                            .chunks(nw)
                            .zip(part.bone_indices.chunks(nw))
                            .enumerate()
                        {
                            let v = part.vertex_map.get(j).map_or(j, |&g| usize::from(g));
                            for (&w, &bi) in ws.iter().zip(bis) {
                                if let Some(&global) = part.bones.get(usize::from(bi)) {
                                    add(v, usize::from(global), w, &mut mesh);
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        out.push(mesh);
    }
    Ok(out)
}

/// `true` when a `BSVertexDesc` marks vertices as skinned.
#[must_use]
pub fn desc_is_skinned(desc: u64) -> bool {
    (desc >> 44) & VA_SKINNED != 0
}
