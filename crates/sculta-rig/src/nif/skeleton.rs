//! NIF node hierarchy ↔ [`Skeleton`].

use super::{BlockData, NiNode, NifFile};
use crate::skeleton::{Bone, Skeleton};
use crate::RigError;
use std::collections::HashSet;

/// A skeleton read from a NIF plus the block each bone came from.
#[derive(Debug, Clone)]
pub struct NifSkeleton {
    pub skeleton: Skeleton,
    /// `blocks[i]` is the block reference of bone `i`.
    pub blocks: Vec<i32>,
}

/// Every node block of `nif` becomes a bone. Parents come from node child lists; bones are
/// ordered depth-first from the footer roots, then any unreachable nodes in block order.
pub fn skeleton_from_nif(nif: &NifFile) -> Result<NifSkeleton, RigError> {
    let n = nif.blocks.len();
    let mut parent: Vec<Option<usize>> = vec![None; n];
    for (i, b) in nif.blocks.iter().enumerate() {
        if let Some(node) = b.as_node() {
            for &c in &node.children {
                if let Ok(ci) = usize::try_from(c) {
                    if ci < n
                        && ci != i
                        && nif.blocks[ci].as_node().is_some()
                        && parent[ci].is_none()
                    {
                        parent[ci] = Some(i);
                    }
                }
            }
        }
    }
    // Depth-first order from the roots, following child lists.
    let mut order = Vec::new();
    let mut visited = vec![false; n];
    let mut starts: Vec<usize> = nif
        .roots
        .iter()
        .filter_map(|&r| usize::try_from(r).ok())
        .collect();
    starts.extend((0..n).filter(|&i| parent[i].is_none()));
    for s in starts {
        if s >= n || visited[s] || nif.blocks[s].as_node().is_none() || parent[s].is_some() {
            continue;
        }
        let mut stack = vec![s];
        while let Some(i) = stack.pop() {
            if visited[i] {
                continue;
            }
            visited[i] = true;
            order.push(i);
            if let Some(node) = nif.blocks[i].as_node() {
                for &c in node.children.iter().rev() {
                    if let Ok(ci) = usize::try_from(c) {
                        if ci < n && !visited[ci] && parent[ci] == Some(i) {
                            stack.push(ci);
                        }
                    }
                }
            }
        }
    }
    // Nodes inside a parent cycle are not reachable from a root; treat them as roots.
    for i in 0..n {
        if !visited[i] && nif.blocks[i].as_node().is_some() {
            visited[i] = true;
            parent[i] = None;
            order.push(i);
        }
    }

    let mut bone_of_block = vec![usize::MAX; n];
    for (bi, &blk) in order.iter().enumerate() {
        bone_of_block[blk] = bi;
    }
    let mut skeleton = Skeleton::new();
    let mut used = HashSet::new();
    let mut blocks = Vec::with_capacity(order.len());
    for &blk in &order {
        let Some(node) = nif.blocks[blk].as_node() else {
            continue;
        };
        let mut name = nif.string(node.av.name).unwrap_or("").to_string();
        if name.trim().is_empty() {
            name = format!("{} #{blk}", nif.blocks[blk].type_name);
        }
        if !used.insert(crate::skeleton::name_key(&name)) {
            name = format!("{name} #{blk}");
            used.insert(crate::skeleton::name_key(&name));
        }
        skeleton.bones.push(Bone {
            name,
            parent: parent[blk].map(|p| bone_of_block[p]),
            local: node.av.transform(),
            nif_flags: Some(node.av.flags),
        });
        blocks.push(i32::try_from(blk).map_err(|_| RigError::Nif("too many blocks".into()))?);
    }
    Ok(NifSkeleton { skeleton, blocks })
}

/// Builds a new NIF containing one `NiNode` per bone (`bs_version` 100 = SSE, 83 = LE).
pub fn skeleton_to_nif(skeleton: &Skeleton, bs_version: u32) -> Result<NifFile, RigError> {
    skeleton.validate()?;
    let mut nif = NifFile::new(bs_version);
    let order = skeleton.depth_first_order()?;
    let mut block_of = vec![-1i32; skeleton.len()];
    for &i in &order {
        let b = &skeleton.bones[i];
        let name = nif.intern(&b.name)?;
        let mut node = NiNode::new(name);
        node.av.set_transform(&b.local);
        if let Some(f) = b.nif_flags {
            node.av.flags = f;
        }
        let r = nif.push_block("NiNode", BlockData::Node(node))?;
        block_of[i] = r;
        match b.parent {
            Some(p) => {
                let pr = block_of[p];
                if let Some(pn) = usize::try_from(pr)
                    .ok()
                    .and_then(|pi| nif.blocks[pi].as_node_mut())
                {
                    pn.children.push(r);
                }
            }
            None => nif.roots.push(r),
        }
    }
    Ok(nif)
}
