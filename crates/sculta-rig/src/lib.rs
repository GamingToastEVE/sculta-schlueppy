//! sculta-rig: opt-in rigging addon for Sculta.
//!
//! - [`skeleton`]: bone hierarchy with local transforms and world-space evaluation.
//! - [`skin`]: skinned meshes with per-vertex bone weights.
//! - [`gltf`]: `.glb` import/export of skeletons, skins and weights.
//! - [`nif`]: Skyrim NIF (SE: BS version 100, LE: BS version 83) skeleton read/write and
//!   skinned-shape read.
//! - [`tools`]: insert missing bones from a reference skeleton, compare two skeletons.

pub mod avatar;
pub mod commands;
pub mod gltf;
pub mod humanoid;
pub mod live;
pub mod math;
pub mod mcp;
pub mod nif;
pub mod skeleton;
pub mod skin;
pub mod tools;
pub mod viewer;

pub use gltf::{read_glb, write_glb, Rig};
pub use math::Transform;
pub use skeleton::{Bone, Skeleton};
pub use skin::{Influence, MorphTarget, SkinnedMesh};

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum RigError {
    #[error("invalid rig: {0}")]
    Invalid(String),
    #[error("NIF: {0}")]
    Nif(String),
    #[error("glTF: {0}")]
    Gltf(String),
    #[error("{0}")]
    Io(String),
}
