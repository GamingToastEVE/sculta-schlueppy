//! Skyrim NIF files (Gamebryo 20.2.0.7): Skyrim SE (BS version 100) and Skyrim LE
//! (BS version 83).
//!
//! The reader keeps every block. Node blocks (`NiNode`, `BSFadeNode`, ...) are decoded into
//! [`NiNode`]; all other blocks stay as raw bytes and are written back unchanged, so a
//! read → write cycle reproduces the file. New blocks are only ever appended, which keeps
//! every existing block reference valid.

pub mod io;
pub mod skeleton;
pub mod skin;

use crate::RigError;
use io::{Reader, Writer};
use serde::Serialize;

/// Gamebryo file version 20.2.0.7.
pub const VERSION_20_2_0_7: u32 = 0x1402_0007;
/// BS (Bethesda stream) version of Skyrim Special Edition / Anniversary Edition / VR.
pub const BS_VERSION_SSE: u32 = 100;
/// BS version of Skyrim Legendary Edition.
pub const BS_VERSION_LE: u32 = 83;

/// Block types that start with the full `NiNode` layout.
pub const NODE_TYPES: &[&str] = &[
    "NiNode",
    "BSFadeNode",
    "BSLeafAnimNode",
    "BSTreeNode",
    "BSMultiBoundNode",
    "BSOrderedNode",
    "BSValueNode",
    "BSBlastNode",
    "BSDamageStage",
    "BSRangeNode",
    "BSDebrisNode",
    "NiBillboardNode",
    "NiSwitchNode",
    "NiLODNode",
    "NiSortAdjustNode",
];

#[must_use]
pub fn is_node_type(name: &str) -> bool {
    NODE_TYPES.contains(&name)
}

/// File header (block type list and block sizes are rebuilt when writing).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NifHeader {
    /// First line, e.g. `Gamebryo File Format, Version 20.2.0.7`.
    pub version_line: String,
    pub version: u32,
    pub endian: u8,
    pub user_version: u32,
    pub bs_version: u32,
    pub author: String,
    pub process_script: String,
    pub export_script: String,
    pub max_filepath: Option<String>,
    /// Block type names in file order.
    pub block_types: Vec<String>,
    /// String table; blocks refer to entries by index.
    pub strings: Vec<String>,
    pub groups: Vec<u32>,
}

impl NifHeader {
    /// Fresh Skyrim header (`bs_version` 100 for SSE, 83 for LE).
    #[must_use]
    pub fn skyrim(bs_version: u32) -> Self {
        Self {
            version_line: "Gamebryo File Format, Version 20.2.0.7".into(),
            version: VERSION_20_2_0_7,
            endian: 1,
            user_version: 12,
            bs_version,
            author: "sculta-rig".into(),
            process_script: String::new(),
            export_script: String::new(),
            max_filepath: None,
            block_types: Vec::new(),
            strings: Vec::new(),
            groups: Vec::new(),
        }
    }

    #[must_use]
    pub fn is_sse(&self) -> bool {
        self.bs_version == BS_VERSION_SSE
    }
}

/// `NiObjectNET` + `NiAVObject` fields shared by nodes and shapes.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AvObject {
    /// Index into the header string table (`-1` = none).
    pub name: i32,
    pub extra_data: Vec<i32>,
    pub controller: i32,
    pub flags: u32,
    pub translation: [f32; 3],
    /// Row-major rotation, applied as `R * v`.
    pub rotation: [[f32; 3]; 3],
    pub scale: f32,
    pub collision: i32,
}

impl AvObject {
    pub fn read(r: &mut Reader<'_>) -> Result<Self, RigError> {
        let name = r.i32()?;
        let extra_data = r.refs_u32()?;
        let controller = r.i32()?;
        let flags = r.u32()?;
        let translation = r.vec3()?;
        let rotation = r.mat3()?;
        let scale = r.f32()?;
        let collision = r.i32()?;
        Ok(Self {
            name,
            extra_data,
            controller,
            flags,
            translation,
            rotation,
            scale,
            collision,
        })
    }

    pub fn write(&self, w: &mut Writer) -> Result<(), RigError> {
        w.i32(self.name);
        w.refs_u32(&self.extra_data)?;
        w.i32(self.controller);
        w.u32(self.flags);
        w.vec3(self.translation);
        w.mat3(self.rotation);
        w.f32(self.scale);
        w.i32(self.collision);
        Ok(())
    }

    #[must_use]
    pub fn transform(&self) -> crate::math::Transform {
        let mut rot = [[0.0f64; 3]; 3];
        for (i, row) in self.rotation.iter().enumerate() {
            for (j, v) in row.iter().enumerate() {
                rot[i][j] = f64::from(*v);
            }
        }
        crate::math::Transform {
            translation: self.translation.map(f64::from),
            rotation: rot,
            scale: f64::from(self.scale),
        }
    }

    pub fn set_transform(&mut self, t: &crate::math::Transform) {
        self.translation = t.translation.map(|v| v as f32);
        for (i, row) in t.rotation.iter().enumerate() {
            for (j, v) in row.iter().enumerate() {
                self.rotation[i][j] = *v as f32;
            }
        }
        self.scale = t.scale as f32;
    }
}

/// A decoded node block.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NiNode {
    pub av: AvObject,
    pub children: Vec<i32>,
    pub effects: Vec<i32>,
    /// Fields of node subclasses (e.g. `NiBillboardNode`) after the `NiNode` part, kept as is.
    pub tail: Vec<u8>,
}

impl NiNode {
    #[must_use]
    pub fn new(name: i32) -> Self {
        Self {
            av: AvObject {
                name,
                extra_data: Vec::new(),
                controller: -1,
                flags: 14,
                translation: [0.0; 3],
                rotation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                scale: 1.0,
                collision: -1,
            },
            children: Vec::new(),
            effects: Vec::new(),
            tail: Vec::new(),
        }
    }

    fn read(bytes: &[u8]) -> Result<Self, RigError> {
        let mut r = Reader::new(bytes);
        let av = AvObject::read(&mut r)?;
        let children = r.refs_u32()?;
        let effects = r.refs_u32()?;
        let tail = r.bytes(r.remaining())?.to_vec();
        Ok(Self {
            av,
            children,
            effects,
            tail,
        })
    }

    fn write(&self, w: &mut Writer) -> Result<(), RigError> {
        self.av.write(w)?;
        w.refs_u32(&self.children)?;
        w.refs_u32(&self.effects)?;
        w.bytes(&self.tail);
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum BlockData {
    Node(NiNode),
    /// Undecoded block bytes, written back verbatim.
    Raw(#[serde(skip)] Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NifBlock {
    pub type_name: String,
    /// High bit of the block type index (PhysX flag), preserved on write.
    pub type_flag: u16,
    pub data: BlockData,
}

impl NifBlock {
    #[must_use]
    pub fn as_node(&self) -> Option<&NiNode> {
        match &self.data {
            BlockData::Node(n) => Some(n),
            BlockData::Raw(_) => None,
        }
    }

    pub fn as_node_mut(&mut self) -> Option<&mut NiNode> {
        match &mut self.data {
            BlockData::Node(n) => Some(n),
            BlockData::Raw(_) => None,
        }
    }

    /// Block bytes: raw blocks as stored, decoded blocks re-encoded.
    pub fn bytes(&self) -> Result<Vec<u8>, RigError> {
        match &self.data {
            BlockData::Raw(b) => Ok(b.clone()),
            BlockData::Node(n) => {
                let mut w = Writer::new();
                n.write(&mut w)?;
                Ok(w.buf)
            }
        }
    }
}

/// A whole NIF file.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NifFile {
    pub header: NifHeader,
    pub blocks: Vec<NifBlock>,
    /// Root block references from the footer.
    pub roots: Vec<i32>,
}

impl NifFile {
    /// Empty Skyrim file (`bs_version` 100 for SSE, 83 for LE).
    #[must_use]
    pub fn new(bs_version: u32) -> Self {
        Self {
            header: NifHeader::skyrim(bs_version),
            blocks: Vec::new(),
            roots: Vec::new(),
        }
    }

    pub fn read_file(path: &std::path::Path) -> Result<Self, RigError> {
        let bytes = std::fs::read(path)
            .map_err(|e| RigError::Io(format!("cannot read '{}': {e}", path.display())))?;
        Self::read(&bytes)
    }

    /// Parses a NIF from bytes.
    pub fn read(bytes: &[u8]) -> Result<Self, RigError> {
        let mut r = Reader::new(bytes);
        let version_line = r.line()?;
        if !version_line.starts_with("Gamebryo File Format")
            && !version_line.starts_with("NetImmerse File Format")
        {
            return Err(RigError::Nif("not a NIF file (unknown header line)".into()));
        }
        let version = r.u32()?;
        if version != VERSION_20_2_0_7 {
            return Err(RigError::Nif(format!(
                "unsupported NIF version {}.{}.{}.{} (only 20.2.0.7: Skyrim LE/SE)",
                version >> 24,
                (version >> 16) & 0xFF,
                (version >> 8) & 0xFF,
                version & 0xFF
            )));
        }
        let endian = r.u8()?;
        if endian != 1 {
            return Err(RigError::Nif(
                "big-endian NIF files are not supported".into(),
            ));
        }
        let user_version = r.u32()?;
        let num_blocks = r.count(6)?;
        let bs_version = r.u32()?;
        if !(35..=129).contains(&bs_version) {
            return Err(RigError::Nif(format!(
                "unsupported BS version {bs_version} (Skyrim LE is 83, Skyrim SE is 100)"
            )));
        }
        let author = r.export_string()?;
        let process_script = r.export_string()?;
        let export_script = r.export_string()?;
        let max_filepath = if bs_version >= 103 {
            Some(r.export_string()?)
        } else {
            None
        };
        let num_types = r.u16()? as usize;
        let block_types = (0..num_types)
            .map(|_| r.sized_string())
            .collect::<Result<Vec<_>, _>>()?;
        let mut type_index = Vec::with_capacity(num_blocks);
        for _ in 0..num_blocks {
            type_index.push(r.u16()?);
        }
        let mut sizes = Vec::with_capacity(num_blocks);
        for _ in 0..num_blocks {
            sizes.push(r.u32()? as usize);
        }
        let num_strings = r.count(4)?;
        let _max_len = r.u32()?;
        let strings = (0..num_strings)
            .map(|_| r.sized_string())
            .collect::<Result<Vec<_>, _>>()?;
        let num_groups = r.count(4)?;
        let groups = (0..num_groups)
            .map(|_| r.u32())
            .collect::<Result<Vec<_>, _>>()?;

        let mut blocks = Vec::with_capacity(num_blocks);
        for (i, (&ti, &size)) in type_index.iter().zip(&sizes).enumerate() {
            let type_flag = ti & 0x8000;
            let type_name = block_types
                .get(usize::from(ti & 0x7FFF))
                .cloned()
                .ok_or_else(|| RigError::Nif(format!("block {i} has invalid type index {ti}")))?;
            let raw = r.bytes(size)?;
            let data = if is_node_type(&type_name) {
                BlockData::Node(
                    NiNode::read(raw)
                        .map_err(|e| RigError::Nif(format!("block {i} ({type_name}): {e}")))?,
                )
            } else {
                BlockData::Raw(raw.to_vec())
            };
            blocks.push(NifBlock {
                type_name,
                type_flag,
                data,
            });
        }
        let num_roots = r.count(4)?;
        let roots = (0..num_roots)
            .map(|_| r.i32())
            .collect::<Result<Vec<_>, _>>()?;
        let header = NifHeader {
            version_line,
            version,
            endian,
            user_version,
            bs_version,
            author,
            process_script,
            export_script,
            max_filepath,
            block_types,
            strings,
            groups,
        };
        Ok(Self {
            header,
            blocks,
            roots,
        })
    }

    /// Serializes the file.
    pub fn write(&self) -> Result<Vec<u8>, RigError> {
        let h = &self.header;
        let mut types = h.block_types.clone();
        let mut type_index = Vec::with_capacity(self.blocks.len());
        let mut bodies = Vec::with_capacity(self.blocks.len());
        for b in &self.blocks {
            let ti = match types.iter().position(|t| *t == b.type_name) {
                Some(i) => i,
                None => {
                    types.push(b.type_name.clone());
                    types.len() - 1
                }
            };
            let ti = u16::try_from(ti)
                .ok()
                .filter(|&v| v < 0x8000)
                .ok_or_else(|| RigError::Nif("too many block types".into()))?;
            type_index.push(ti | b.type_flag);
            bodies.push(b.bytes()?);
        }
        let mut w = Writer::new();
        w.bytes(&io::latin1_bytes(&h.version_line));
        w.u8(b'\n');
        w.u32(h.version);
        w.u8(h.endian);
        w.u32(h.user_version);
        w.len_u32(self.blocks.len())?;
        w.u32(h.bs_version);
        w.export_string(&h.author)?;
        w.export_string(&h.process_script)?;
        w.export_string(&h.export_script)?;
        if h.bs_version >= 103 {
            w.export_string(h.max_filepath.as_deref().unwrap_or(""))?;
        }
        let nt =
            u16::try_from(types.len()).map_err(|_| RigError::Nif("too many block types".into()))?;
        w.u16(nt);
        for t in &types {
            w.sized_string(t)?;
        }
        for ti in &type_index {
            w.u16(*ti);
        }
        for b in &bodies {
            w.len_u32(b.len())?;
        }
        w.len_u32(h.strings.len())?;
        let max_len = h
            .strings
            .iter()
            .map(|s| io::latin1_bytes(s).len())
            .max()
            .unwrap_or(0);
        w.len_u32(max_len)?;
        for s in &h.strings {
            w.sized_string(s)?;
        }
        w.len_u32(h.groups.len())?;
        for g in &h.groups {
            w.u32(*g);
        }
        for b in &bodies {
            w.bytes(b);
        }
        w.len_u32(self.roots.len())?;
        for r in &self.roots {
            w.i32(*r);
        }
        Ok(w.buf)
    }

    pub fn write_file(&self, path: &std::path::Path) -> Result<(), RigError> {
        let bytes = self.write()?;
        std::fs::write(path, bytes)
            .map_err(|e| RigError::Io(format!("cannot write '{}': {e}", path.display())))
    }

    /// String table entry for a string index (`None` for `-1` or out of range).
    #[must_use]
    pub fn string(&self, index: i32) -> Option<&str> {
        usize::try_from(index)
            .ok()
            .and_then(|i| self.header.strings.get(i))
            .map(String::as_str)
    }

    /// Index of `s` in the string table, adding it when missing.
    pub fn intern(&mut self, s: &str) -> Result<i32, RigError> {
        let i = match self.header.strings.iter().position(|x| x == s) {
            Some(i) => i,
            None => {
                self.header.strings.push(s.to_string());
                self.header.strings.len() - 1
            }
        };
        i32::try_from(i).map_err(|_| RigError::Nif("string table too large".into()))
    }

    /// Appends a block and returns its reference.
    pub fn push_block(&mut self, type_name: &str, data: BlockData) -> Result<i32, RigError> {
        self.blocks.push(NifBlock {
            type_name: type_name.to_string(),
            type_flag: 0,
            data,
        });
        i32::try_from(self.blocks.len() - 1).map_err(|_| RigError::Nif("too many blocks".into()))
    }

    /// Block by reference (`None` for `-1` or out of range).
    #[must_use]
    pub fn block(&self, r: i32) -> Option<&NifBlock> {
        usize::try_from(r).ok().and_then(|i| self.blocks.get(i))
    }

    #[must_use]
    pub fn node(&self, r: i32) -> Option<&NiNode> {
        self.block(r).and_then(NifBlock::as_node)
    }

    /// Name of a block that starts with `NiObjectNET` (nodes and shapes).
    #[must_use]
    pub fn block_name(&self, r: i32) -> Option<&str> {
        let b = self.block(r)?;
        match &b.data {
            BlockData::Node(n) => self.string(n.av.name),
            BlockData::Raw(bytes) if bytes.len() >= 4 => {
                let idx = i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                self.string(idx)
            }
            BlockData::Raw(_) => None,
        }
    }

    /// Counts blocks per type name, in first-appearance order.
    #[must_use]
    pub fn block_type_counts(&self) -> Vec<(String, usize)> {
        let mut out: Vec<(String, usize)> = Vec::new();
        for b in &self.blocks {
            match out.iter_mut().find(|(n, _)| *n == b.type_name) {
                Some((_, c)) => *c += 1,
                None => out.push((b.type_name.clone(), 1)),
            }
        }
        out
    }
}
