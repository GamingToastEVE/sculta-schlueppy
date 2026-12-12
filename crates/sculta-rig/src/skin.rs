//! Skinned meshes: triangle geometry plus per-vertex bone weights.

use crate::math::{Transform, Vec3};
use crate::skeleton::Skeleton;
use crate::RigError;
use sculta_core::PolyMesh;
use serde::{Deserialize, Serialize};

/// One bone influence on a vertex.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Influence {
    /// Index into [`SkinnedMesh::bones`].
    pub bone: u32,
    pub weight: f32,
}

/// A blend shape: per-vertex position offsets (glTF morph target, VRChat viseme, ...).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MorphTarget {
    pub name: String,
    /// One offset per vertex of the mesh.
    pub deltas: Vec<Vec3>,
}

/// Triangle mesh bound to named bones.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SkinnedMesh {
    pub name: String,
    /// Vertex positions in mesh space.
    pub positions: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
    /// Names of the bones this mesh is bound to.
    pub bones: Vec<String>,
    /// Per bone: mesh space → bone space at bind time (glTF inverse bind matrix,
    /// NIF `NiSkinData` bone transform).
    pub inverse_bind: Vec<Transform>,
    /// Per vertex: the bones that move it and their weights.
    pub weights: Vec<Vec<Influence>>,
    /// Blend shapes.
    #[serde(default)]
    pub morphs: Vec<MorphTarget>,
}

/// Bone usage summary for one bone of a skinned mesh.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BoneUsage {
    pub name: String,
    pub vertices: usize,
    pub weight_sum: f64,
}

impl SkinnedMesh {
    /// Checks array lengths and index ranges.
    pub fn validate(&self) -> Result<(), RigError> {
        let nv = self.positions.len();
        if self.weights.len() != nv {
            return Err(RigError::Invalid(format!(
                "mesh '{}': {} weight lists for {nv} vertices",
                self.name,
                self.weights.len()
            )));
        }
        if self.inverse_bind.len() != self.bones.len() {
            return Err(RigError::Invalid(format!(
                "mesh '{}': {} inverse bind transforms for {} bones",
                self.name,
                self.inverse_bind.len(),
                self.bones.len()
            )));
        }
        for t in &self.triangles {
            if t.iter().any(|&i| i as usize >= nv) {
                return Err(RigError::Invalid(format!(
                    "mesh '{}': triangle index out of range",
                    self.name
                )));
            }
        }
        for m in &self.morphs {
            if m.deltas.len() != nv {
                return Err(RigError::Invalid(format!(
                    "mesh '{}': blend shape '{}' has {} offsets for {nv} vertices",
                    self.name,
                    m.name,
                    m.deltas.len()
                )));
            }
        }
        for w in &self.weights {
            if w.iter().any(|inf| inf.bone as usize >= self.bones.len()) {
                return Err(RigError::Invalid(format!(
                    "mesh '{}': influence bone out of range",
                    self.name
                )));
            }
        }
        Ok(())
    }

    /// Adds a bone binding and returns its index (reuses an existing entry of the same name).
    pub fn bind_bone(&mut self, name: &str, inverse_bind: Transform) -> u32 {
        if let Some(i) = self.bones.iter().position(|b| b == name) {
            return i as u32;
        }
        self.bones.push(name.to_string());
        self.inverse_bind.push(inverse_bind);
        (self.bones.len() - 1) as u32
    }

    /// Binds every bone named in `skeleton`'s current pose (inverse of each bone's world).
    pub fn bind_to_skeleton(&mut self, skeleton: &Skeleton) -> Result<(), RigError> {
        let world = skeleton.world_transforms()?;
        for (i, name) in self.bones.iter().enumerate() {
            let Some(bi) = skeleton.find(name) else {
                return Err(RigError::Invalid(format!(
                    "bone '{name}' is not in the skeleton"
                )));
            };
            self.inverse_bind[i] = world[bi].inverse();
        }
        Ok(())
    }

    /// Sets the influence of `bone` on vertex `vertex`, replacing an existing one.
    pub fn set_weight(&mut self, vertex: usize, bone: u32, weight: f32) -> Result<(), RigError> {
        if bone as usize >= self.bones.len() {
            return Err(RigError::Invalid(format!("bone index {bone} out of range")));
        }
        let Some(list) = self.weights.get_mut(vertex) else {
            return Err(RigError::Invalid(format!("vertex {vertex} out of range")));
        };
        list.retain(|i| i.bone != bone);
        if weight > 0.0 {
            list.push(Influence { bone, weight });
        }
        Ok(())
    }

    /// Scales each vertex's weights to sum to 1 (vertices without weights are left alone).
    pub fn normalize_weights(&mut self) {
        for list in &mut self.weights {
            let sum: f32 = list.iter().map(|i| i.weight).sum();
            if sum > 0.0 {
                for inf in list.iter_mut() {
                    inf.weight /= sum;
                }
            }
        }
    }

    /// Keeps the `max` strongest influences per vertex and renormalizes.
    pub fn limit_influences(&mut self, max: usize) {
        for list in &mut self.weights {
            list.sort_by(|a, b| b.weight.total_cmp(&a.weight).then(a.bone.cmp(&b.bone)));
            list.truncate(max);
        }
        self.normalize_weights();
    }

    #[must_use]
    pub fn max_influences(&self) -> usize {
        self.weights.iter().map(Vec::len).max().unwrap_or(0)
    }

    /// Number of vertices without any influence.
    #[must_use]
    pub fn unweighted_vertices(&self) -> usize {
        self.weights.iter().filter(|w| w.is_empty()).count()
    }

    /// Per-bone vertex counts and weight sums.
    #[must_use]
    pub fn bone_usage(&self) -> Vec<BoneUsage> {
        let mut out: Vec<BoneUsage> = self
            .bones
            .iter()
            .map(|n| BoneUsage {
                name: n.clone(),
                vertices: 0,
                weight_sum: 0.0,
            })
            .collect();
        for list in &self.weights {
            for inf in list {
                if let Some(u) = out.get_mut(inf.bone as usize) {
                    u.vertices += 1;
                    u.weight_sum += f64::from(inf.weight);
                }
            }
        }
        out
    }

    /// Index of a blend shape by name (case-insensitive).
    #[must_use]
    pub fn find_morph(&self, name: &str) -> Option<usize> {
        self.morphs
            .iter()
            .position(|m| m.name.eq_ignore_ascii_case(name))
    }

    /// Converts the geometry to a Sculta [`PolyMesh`] (weights are not carried over).
    #[must_use]
    pub fn to_poly_mesh(&self) -> PolyMesh {
        let mut mesh = PolyMesh::new();
        for p in &self.positions {
            mesh.add_vert(sculta_core::math::Vec3::new(p[0], p[1], p[2]));
        }
        for t in &self.triangles {
            mesh.add_face(vec![t[0] as usize, t[1] as usize, t[2] as usize], 0, None);
        }
        mesh
    }

    /// Builds an unweighted skinned mesh from a Sculta [`PolyMesh`] (faces are triangulated).
    #[must_use]
    pub fn from_poly_mesh(name: &str, mesh: &PolyMesh) -> Self {
        let tri = mesh.triangulated();
        let positions: Vec<Vec3> = tri.verts.iter().map(|v| [v.x, v.y, v.z]).collect();
        let triangles = tri
            .faces
            .iter()
            .filter(|f| f.verts.len() == 3)
            .map(|f| [f.verts[0] as u32, f.verts[1] as u32, f.verts[2] as u32])
            .collect();
        let n = positions.len();
        Self {
            name: name.to_string(),
            positions,
            triangles,
            weights: vec![Vec::new(); n],
            ..Self::default()
        }
    }

    /// Assigns each vertex fully to its nearest bone in `skeleton` (a simple rigid bind).
    pub fn bind_nearest_bone(&mut self, skeleton: &Skeleton) -> Result<(), RigError> {
        let world = skeleton.world_transforms()?;
        if world.is_empty() {
            return Err(RigError::Invalid("skeleton has no bones".into()));
        }
        let mut map = Vec::with_capacity(world.len());
        for (bi, b) in skeleton.bones.iter().enumerate() {
            map.push(self.bind_bone(&b.name, world[bi].inverse()));
        }
        for (vi, p) in self.positions.iter().enumerate() {
            let mut best = 0usize;
            let mut best_d = f64::INFINITY;
            for (bi, w) in world.iter().enumerate() {
                let d = crate::math::distance(*p, w.translation);
                if d < best_d {
                    best_d = d;
                    best = bi;
                }
            }
            self.weights[vi] = vec![Influence {
                bone: map[best],
                weight: 1.0,
            }];
        }
        Ok(())
    }
}
