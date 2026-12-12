mod common;

use sculta_rig::math::distance;
use sculta_rig::nif::io::Writer;
use sculta_rig::nif::skeleton::{skeleton_from_nif, skeleton_to_nif};
use sculta_rig::nif::skin::read_skinned_meshes;
use sculta_rig::nif::{BlockData, NiNode, NifFile, BS_VERSION_LE, BS_VERSION_SSE};
use sculta_rig::{Skeleton, Transform};

/// Skeleton NIF with extra non-node blocks (kept as raw bytes) the way real skeletons have them.
fn skeleton_nif(bs_version: u32) -> NifFile {
    let skel = common::skyrim_skeleton(1.0, common::SHOULDER_REF, true);
    let mut nif = skeleton_to_nif(&skel, bs_version).expect("to nif");
    nif.header.author = "test".into();
    // BSXFlags (NiIntegerExtraData: name + value) attached to the root.
    let bsx_name = nif.intern("BSX").expect("intern");
    let mut w = Writer::new();
    w.i32(bsx_name);
    w.u32(0x0B);
    let bsx = nif
        .push_block("BSXFlags", BlockData::Raw(w.buf))
        .expect("push");
    let root = nif.roots[0];
    let root_node = nif.blocks[root as usize].as_node_mut().expect("root node");
    root_node.av.extra_data.push(bsx);
    nif
}

fn bones_equal(a: &Skeleton, b: &Skeleton) {
    assert_eq!(a.len(), b.len());
    for (x, y) in a.bones.iter().zip(&b.bones) {
        assert_eq!(x.name, y.name);
        assert_eq!(x.parent, y.parent, "parent of {}", x.name);
        assert_eq!(x.nif_flags, y.nif_flags);
        assert_eq!(x.local, y.local, "transform of {}", x.name);
    }
}

#[test]
fn sse_skeleton_round_trip_is_identical() {
    let original = skeleton_nif(BS_VERSION_SSE);
    let bytes1 = original.write().expect("write 1");
    let read1 = NifFile::read(&bytes1).expect("read 1");
    let bytes2 = read1.write().expect("write 2");
    let read2 = NifFile::read(&bytes2).expect("read 2");

    assert_eq!(bytes1, bytes2, "write → read → write reproduces the bytes");
    assert_eq!(read1, read2);
    assert_eq!(read1.header.bs_version, 100);
    assert_eq!(read1.header.user_version, 12);
    let s1 = skeleton_from_nif(&read1).expect("skeleton 1").skeleton;
    let s2 = skeleton_from_nif(&read2).expect("skeleton 2").skeleton;
    bones_equal(&s1, &s2);
    // The BSXFlags block survives untouched.
    assert!(read2.blocks.iter().any(|b| b.type_name == "BSXFlags"));
}

#[test]
fn le_skeleton_round_trip_is_identical() {
    let bytes1 = skeleton_nif(BS_VERSION_LE).write().expect("write");
    let read1 = NifFile::read(&bytes1).expect("read");
    assert_eq!(read1.header.bs_version, 83);
    let bytes2 = read1.write().expect("write 2");
    assert_eq!(bytes1, bytes2);
}

#[test]
fn nif_skeleton_matches_source_skeleton() {
    let src = common::skyrim_skeleton(1.0, common::SHOULDER_REF, true);
    let nif = NifFile::read(
        &skeleton_to_nif(&src, BS_VERSION_SSE)
            .expect("nif")
            .write()
            .expect("bytes"),
    )
    .expect("read");
    let back = skeleton_from_nif(&nif).expect("skeleton").skeleton;
    assert_eq!(back.len(), src.len());
    let wa = src.world_positions().expect("w");
    let wb = back.world_positions().expect("w");
    for (i, b) in src.bones.iter().enumerate() {
        let j = back.find(&b.name).expect("bone");
        assert!(distance(wa[i], wb[j]) < 1e-4, "{}", b.name);
    }
}

#[test]
fn rejects_other_versions_and_garbage() {
    let mut bytes = skeleton_nif(BS_VERSION_SSE).write().expect("write");
    assert!(
        NifFile::read(&bytes[..bytes.len() / 2]).is_err(),
        "truncated file"
    );
    // Patch BS version to Fallout 4 (130).
    let line_end = bytes.iter().position(|&b| b == b'\n').expect("line") + 1;
    let bsv_at = line_end + 4 + 1 + 4 + 4;
    bytes[bsv_at..bsv_at + 4].copy_from_slice(&130u32.to_le_bytes());
    assert!(NifFile::read(&bytes).is_err());
    assert!(NifFile::read(b"hello\n").is_err());
}

/// Skinned body NIF: root node, two bone nodes, a BSTriShape, a dismember skin instance,
/// skin data and (optionally) a skin partition holding the vertices.
fn skinned_nif(inline_data: bool, weights_in_skin_data: bool) -> (NifFile, Vec<Transform>) {
    let mut nif = NifFile::new(BS_VERSION_SSE);
    let root_name = nif.intern("femalebody_1.nif").expect("s");
    let root = nif
        .push_block("BSFadeNode", BlockData::Node(NiNode::new(root_name)))
        .expect("root");
    nif.roots.push(root);
    let mut bone_world = Vec::new();
    let mut bone_refs = Vec::new();
    for (name, z) in [("NPC Spine2 [Spn2]", 95.0f32), ("L Breast01", 97.0)] {
        let n = nif.intern(name).expect("s");
        let mut node = NiNode::new(n);
        node.av.translation = [0.0, 0.0, z];
        bone_world.push(node.av.transform());
        let r = nif
            .push_block("NiNode", BlockData::Node(node))
            .expect("bone");
        bone_refs.push(r);
    }
    let positions = [
        [0.0, 0.0, 95.0],
        [1.0, 0.0, 95.0],
        [0.0, 3.0, 97.0],
        [1.0, 3.0, 97.0],
    ];
    let tris = [[0u16, 1, 2], [1, 3, 2]];
    let skin = [
        [(0u8, 1.0f32), (0, 0.0), (0, 0.0), (0, 0.0)],
        [(0, 0.75), (1, 0.25), (0, 0.0), (0, 0.0)],
        [(1, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)],
        [(1, 0.5), (0, 0.5), (0, 0.0), (0, 0.0)],
    ];
    let shape_ref = nif.blocks.len() as i32;
    let skin_ref = shape_ref + 1;
    let data_ref = shape_ref + 2;
    let part_ref = shape_ref + 3;
    let name = nif.intern("3BA").expect("s");
    nif.push_block(
        "BSTriShape",
        BlockData::Raw(common::bs_tri_shape(
            name,
            skin_ref,
            &positions,
            &tris,
            &skin,
            inline_data,
        )),
    )
    .expect("shape");
    nif.push_block(
        "BSDismemberSkinInstance",
        BlockData::Raw(common::dismember_skin_instance(
            data_ref, part_ref, root, &bone_refs,
        )),
    )
    .expect("skin");
    let per_bone = vec![
        vec![(0u16, 1.0f32), (1, 0.75), (3, 0.5)],
        vec![(1, 0.25), (2, 1.0), (3, 0.5)],
    ];
    nif.push_block(
        "NiSkinData",
        BlockData::Raw(common::skin_data(
            &bone_world,
            &per_bone,
            weights_in_skin_data,
        )),
    )
    .expect("data");
    nif.push_block(
        "NiSkinPartition",
        BlockData::Raw(common::skin_partition(&positions, &tris, &skin, &[0, 1])),
    )
    .expect("part");
    let root_node = nif.blocks[root as usize].as_node_mut().expect("root");
    root_node.children.push(shape_ref);
    root_node.children.extend(&bone_refs);
    (nif, bone_world)
}

fn check_body(nif: &NifFile, bone_world: &[Transform]) {
    let meshes = read_skinned_meshes(nif).expect("meshes");
    assert_eq!(meshes.len(), 1);
    let m = &meshes[0];
    assert_eq!(m.name, "3BA");
    assert_eq!(
        m.bones,
        vec!["NPC Spine2 [Spn2]".to_string(), "L Breast01".to_string()]
    );
    assert_eq!(m.positions.len(), 4);
    assert_eq!(m.positions[3], [1.0, 3.0, 97.0]);
    assert_eq!(m.triangles, vec![[0, 1, 2], [1, 3, 2]]);
    let weight = |v: usize, b: u32| {
        m.weights[v]
            .iter()
            .find(|i| i.bone == b)
            .map_or(0.0, |i| i.weight)
    };
    assert_eq!(weight(0, 0), 1.0);
    assert_eq!(weight(1, 0), 0.75);
    assert_eq!(weight(1, 1), 0.25);
    assert_eq!(weight(2, 1), 1.0);
    assert_eq!(weight(3, 0), 0.5);
    assert_eq!(m.unweighted_vertices(), 0);
    for (ib, w) in m.inverse_bind.iter().zip(bone_world) {
        assert!(ib.max_abs_diff(&w.inverse()) < 1e-6);
    }
    m.validate().expect("valid");
}

#[test]
fn reads_sse_skinned_shape_with_inline_vertices() {
    let (nif, bw) = skinned_nif(true, true);
    let nif = NifFile::read(&nif.write().expect("write")).expect("read");
    check_body(&nif, &bw);
}

#[test]
fn reads_sse_skinned_shape_from_skin_partition() {
    // Vertices only in NiSkinPartition and weights only in the partition (no NiSkinData weights).
    let (nif, bw) = skinned_nif(false, false);
    let bytes = nif.write().expect("write");
    let nif = NifFile::read(&bytes).expect("read");
    check_body(&nif, &bw);
    // Round trip keeps raw shape blocks byte-identical.
    assert_eq!(nif.write().expect("write 2"), bytes);
}

#[test]
fn skinned_nif_converts_to_glb() {
    let (nif, _) = skinned_nif(false, true);
    let loaded = sculta_rig::tools::load_nif_bytes(&nif.write().expect("write")).expect("load");
    let glb = sculta_rig::write_glb(&loaded.rig).expect("glb");
    let back = sculta_rig::read_glb(&glb).expect("read glb");
    assert_eq!(back.meshes.len(), 1);
    assert_eq!(back.meshes[0].bones.len(), 2);
    assert_eq!(back.meshes[0].unweighted_vertices(), 0);
}
