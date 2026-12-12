//! Bone hierarchy: names, parents, local transforms, and world-space evaluation.

use crate::math::{Transform, Vec3};
use crate::RigError;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// One bone (joint) of a [`Skeleton`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bone {
    pub name: String,
    /// Index of the parent bone, `None` for a root.
    pub parent: Option<usize>,
    /// Transform relative to the parent (or to the model origin for a root).
    pub local: Transform,
    /// NIF `NiAVObject` flags, kept so a NIF round trip does not lose them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nif_flags: Option<u32>,
}

/// A bone hierarchy. Bones may be listed in any order; parents need not precede children.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Skeleton {
    pub bones: Vec<Bone>,
}

/// Lower-cases a bone name for lookups. Skyrim resolves node names case-insensitively.
#[must_use]
pub fn name_key(name: &str) -> String {
    name.trim().to_ascii_lowercase()
}

impl Skeleton {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.bones.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bones.is_empty()
    }

    /// Appends a bone and returns its index. Names must be unique (case-insensitive).
    pub fn add_bone(
        &mut self,
        name: impl Into<String>,
        parent: Option<usize>,
        local: Transform,
    ) -> Result<usize, RigError> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err(RigError::Invalid("bone name must not be empty".into()));
        }
        if self.find(&name).is_some() {
            return Err(RigError::Invalid(format!("duplicate bone name '{name}'")));
        }
        if let Some(p) = parent {
            if p >= self.bones.len() {
                return Err(RigError::Invalid(format!(
                    "parent index {p} out of range for '{name}'"
                )));
            }
        }
        self.bones.push(Bone {
            name,
            parent,
            local,
            nif_flags: None,
        });
        Ok(self.bones.len() - 1)
    }

    /// Finds a bone by name: exact match first, then case-insensitive.
    #[must_use]
    pub fn find(&self, name: &str) -> Option<usize> {
        self.bones.iter().position(|b| b.name == name).or_else(|| {
            let key = name_key(name);
            self.bones.iter().position(|b| name_key(&b.name) == key)
        })
    }

    /// Name → index map with case-insensitive keys (see [`name_key`]).
    #[must_use]
    pub fn name_index(&self) -> HashMap<String, usize> {
        let mut map = HashMap::with_capacity(self.bones.len());
        for (i, b) in self.bones.iter().enumerate() {
            map.entry(name_key(&b.name)).or_insert(i);
        }
        map
    }

    #[must_use]
    pub fn children(&self, index: usize) -> Vec<usize> {
        (0..self.bones.len())
            .filter(|&i| self.bones[i].parent == Some(index))
            .collect()
    }

    #[must_use]
    pub fn roots(&self) -> Vec<usize> {
        (0..self.bones.len())
            .filter(|&i| self.bones[i].parent.is_none())
            .collect()
    }

    /// Checks unique names, valid parent indices, and the absence of cycles.
    pub fn validate(&self) -> Result<(), RigError> {
        let mut seen = HashMap::new();
        for (i, b) in self.bones.iter().enumerate() {
            if b.name.trim().is_empty() {
                return Err(RigError::Invalid(format!("bone {i} has an empty name")));
            }
            if let Some(prev) = seen.insert(name_key(&b.name), i) {
                return Err(RigError::Invalid(format!(
                    "duplicate bone name '{}' (bones {prev} and {i})",
                    b.name
                )));
            }
            if let Some(p) = b.parent {
                if p >= self.bones.len() {
                    return Err(RigError::Invalid(format!(
                        "bone '{}' has invalid parent {p}",
                        b.name
                    )));
                }
            }
        }
        self.depth_first_order().map(|_| ())
    }

    /// Bones ordered so every parent comes before its children (roots in index order).
    pub fn depth_first_order(&self) -> Result<Vec<usize>, RigError> {
        let n = self.bones.len();
        let mut kids: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut roots = Vec::new();
        for (i, b) in self.bones.iter().enumerate() {
            match b.parent {
                Some(p) if p < n => kids[p].push(i),
                Some(p) => {
                    return Err(RigError::Invalid(format!(
                        "bone '{}' has invalid parent {p}",
                        b.name
                    )))
                }
                None => roots.push(i),
            }
        }
        let mut order = Vec::with_capacity(n);
        let mut stack: Vec<usize> = roots.into_iter().rev().collect();
        while let Some(i) = stack.pop() {
            order.push(i);
            stack.extend(kids[i].iter().rev());
        }
        if order.len() != n {
            return Err(RigError::Invalid("bone hierarchy contains a cycle".into()));
        }
        Ok(order)
    }

    /// World (model-space) transform of every bone.
    pub fn world_transforms(&self) -> Result<Vec<Transform>, RigError> {
        let order = self.depth_first_order()?;
        let mut world = vec![Transform::IDENTITY; self.bones.len()];
        for i in order {
            let b = &self.bones[i];
            world[i] = match b.parent {
                Some(p) => world[p].compose(&b.local),
                None => b.local,
            };
        }
        Ok(world)
    }

    /// World position of every bone.
    pub fn world_positions(&self) -> Result<Vec<Vec3>, RigError> {
        Ok(self
            .world_transforms()?
            .iter()
            .map(|t| t.translation)
            .collect())
    }

    /// World transform of one bone by name.
    pub fn world_of(&self, name: &str) -> Result<Option<Transform>, RigError> {
        let Some(i) = self.find(name) else {
            return Ok(None);
        };
        Ok(Some(self.world_transforms()?[i]))
    }

    /// Sets a bone's local transform so its world transform becomes `world`.
    pub fn set_world(&mut self, index: usize, world: Transform) -> Result<(), RigError> {
        let parent_world = match self.bones.get(index).and_then(|b| b.parent) {
            Some(p) => self.world_transforms()?[p],
            None => Transform::IDENTITY,
        };
        let Some(bone) = self.bones.get_mut(index) else {
            return Err(RigError::Invalid(format!(
                "bone index {index} out of range"
            )));
        };
        bone.local = parent_world.inverse().compose(&world);
        Ok(())
    }

    /// Applies a rigid model-space transform to the whole skeleton (changes root locals only).
    pub fn transform_model(&mut self, xf: &Transform) {
        for b in &mut self.bones {
            if b.parent.is_none() {
                b.local = xf.compose(&b.local);
            }
        }
    }

    /// Path of bone names from the root down to `index` (inclusive).
    #[must_use]
    pub fn path(&self, index: usize) -> Vec<String> {
        let mut out = Vec::new();
        let mut cur = Some(index);
        let mut guard = 0;
        while let Some(i) = cur {
            if i >= self.bones.len() || guard > self.bones.len() {
                break;
            }
            out.push(self.bones[i].name.clone());
            cur = self.bones[i].parent;
            guard += 1;
        }
        out.reverse();
        out
    }
}
