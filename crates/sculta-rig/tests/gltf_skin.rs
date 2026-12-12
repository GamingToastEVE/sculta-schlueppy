mod common;

use sculta_rig::gltf::{read_glb, write_glb, z_up_to_y_up, Rig};
use sculta_rig::math::distance;
use sculta_rig::{Influence, SkinnedMesh};

fn sample_rig() -> Rig {
    let skeleton = common::skyrim_skeleton(1.0, common::SHOULDER_REF, true);
    let mut mesh = SkinnedMesh {
        name: "body".into(),
        positions: vec![
            [0.0, 5.0, 95.0],
            [5.0, 5.0, 95.0],
            [0.0, 5.0, 100.0],
            [3.0, 0.0, 60.0],
        ],
        triangles: vec![[0, 1, 2], [0, 3, 1]],
        weights: vec![Vec::new(); 4],
        ..SkinnedMesh::default()
    };
    let spine = mesh.bind_bone("NPC Spine2 [Spn2]", sculta_rig::Transform::IDENTITY);
    let breast = mesh.bind_bone("L Breast02", sculta_rig::Transform::IDENTITY);
    let thigh = mesh.bind_bone("NPC L Thigh [LThg]", sculta_rig::Transform::IDENTITY);
    mesh.bind_to_skeleton(&skeleton).expect("bind");
    mesh.weights[0] = vec![Influence {
        bone: spine,
        weight: 1.0,
    }];
    mesh.weights[1] = vec![
        Influence {
            bone: spine,
            weight: 0.25,
        },
        Influence {
            bone: breast,
            weight: 0.75,
        },
    ];
    mesh.weights[2] = vec![Influence {
        bone: breast,
        weight: 1.0,
    }];
    mesh.weights[3] = vec![
        Influence {
            bone: thigh,
            weight: 0.5,
        },
        Influence {
            bone: spine,
            weight: 0.5,
        },
    ];
    Rig {
        skeleton,
        meshes: vec![mesh],
    }
}

#[test]
fn glb_round_trip_keeps_bones_and_weights() {
    let rig = sample_rig();
    let bytes = write_glb(&rig).expect("write");
    let back = read_glb(&bytes).expect("read");

    assert_eq!(back.skeleton.len(), rig.skeleton.len());
    let wa = rig.skeleton.world_positions().expect("world");
    let wb = back.skeleton.world_positions().expect("world");
    for (i, bone) in rig.skeleton.bones.iter().enumerate() {
        let j = back.skeleton.find(&bone.name).expect("bone kept");
        assert!(
            distance(wa[i], wb[j]) < 1e-4,
            "{}: {:?} vs {:?}",
            bone.name,
            wa[i],
            wb[j]
        );
        let pa = bone.parent.map(|p| rig.skeleton.bones[p].name.clone());
        let pb = back.skeleton.bones[j]
            .parent
            .map(|p| back.skeleton.bones[p].name.clone());
        assert_eq!(pa, pb, "parent of {}", bone.name);
    }

    let (m0, m1) = (&rig.meshes[0], &back.meshes[0]);
    assert_eq!(m1.name, "body");
    assert_eq!(m1.bones, m0.bones);
    assert_eq!(m1.triangles, m0.triangles);
    for (a, b) in m0.positions.iter().zip(&m1.positions) {
        assert!(distance(*a, *b) < 1e-4);
    }
    for (a, b) in m0.inverse_bind.iter().zip(&m1.inverse_bind) {
        assert!(a.max_abs_diff(b) < 1e-4);
    }
    for (wa, wb) in m0.weights.iter().zip(&m1.weights) {
        let mut wa = wa.clone();
        let mut wb = wb.clone();
        wa.sort_by_key(|i| i.bone);
        wb.sort_by_key(|i| i.bone);
        assert_eq!(wa.len(), wb.len());
        for (x, y) in wa.iter().zip(&wb) {
            assert_eq!(x.bone, y.bone);
            assert!((x.weight - y.weight).abs() < 1e-6);
        }
    }
}

#[test]
fn y_up_conversion_is_reversible() {
    let rig = sample_rig();
    let mut up = rig.clone();
    up.transform_model(&z_up_to_y_up());
    let head = up
        .skeleton
        .world_of("NPC Head [Head]")
        .expect("ok")
        .expect("head");
    assert!(
        head.translation[1] > 90.0,
        "height moved to +Y: {:?}",
        head.translation
    );
    let back = read_glb(&write_glb(&up).expect("write")).expect("read");
    let mut down = back;
    down.transform_model(&z_up_to_y_up().inverse());
    let a = rig.skeleton.world_positions().expect("w");
    let b = down.skeleton.world_positions().expect("w");
    for (i, bone) in rig.skeleton.bones.iter().enumerate() {
        let j = down.skeleton.find(&bone.name).expect("bone");
        assert!(distance(a[i], b[j]) < 1e-4, "{}", bone.name);
    }
    for (x, y) in rig.meshes[0]
        .positions
        .iter()
        .zip(&down.meshes[0].positions)
    {
        assert!(distance(*x, *y) < 1e-4);
    }
}

#[test]
fn skeleton_only_glb() {
    let mut rig = sample_rig();
    rig.meshes.clear();
    let back = read_glb(&write_glb(&rig).expect("write")).expect("read");
    assert_eq!(back.skeleton.len(), rig.skeleton.len());
    assert!(back.meshes.is_empty());
}

#[test]
fn mesh_with_unknown_bone_is_rejected() {
    let mut rig = sample_rig();
    rig.meshes[0].bones[0] = "Not A Bone".into();
    assert!(write_glb(&rig).is_err());
}

#[test]
fn rejects_non_glb() {
    assert!(read_glb(b"not a glb file at all").is_err());
}

/// Skyrim skeletons contain mirrored (det = -1) and even skewed bone rotations, e.g. the
/// `HDT Pussy ... Left` bones of older XPMSE-based skeletons. A quaternion cannot hold
/// those, so they must survive a glTF round trip some other way.
#[test]
fn mirrored_and_skewed_bones_survive_glb() {
    use sculta_rig::{Skeleton, Transform};
    let mut skel = Skeleton::new();
    let root = skel
        .add_bone("Root", None, Transform::from_translation([0.0, 0.0, 60.0]))
        .expect("root");
    let mirrored = Transform {
        translation: [1.0, 2.0, 3.0],
        rotation: [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        scale: 0.9,
    };
    let m = skel.add_bone("Mirrored", Some(root), mirrored).expect("m");
    let skewed = Transform {
        translation: [-1.8, 0.0, 0.0],
        rotation: [[0.8, 0.5, 0.0], [0.3, -0.6, 0.2], [0.0, 0.1, 0.9]],
        scale: 1.0,
    };
    let s = skel.add_bone("Skewed", Some(m), skewed).expect("s");
    skel.add_bone("Tip", Some(s), Transform::from_translation([2.0, 1.0, 0.5]))
        .expect("tip");
    let rig = Rig {
        skeleton: skel,
        meshes: Vec::new(),
    };
    let back = read_glb(&write_glb(&rig).expect("write")).expect("read");
    let a = rig.skeleton.world_transforms().expect("a");
    let b = back.skeleton.world_transforms().expect("b");
    for (i, (x, y)) in a.iter().zip(&b).enumerate() {
        let (px, py) = (x.apply([1.0, 2.0, 3.0]), y.apply([1.0, 2.0, 3.0]));
        assert!(
            distance(px, py) < 1e-5,
            "bone {} moved: {px:?} vs {py:?}",
            rig.skeleton.bones[i].name
        );
    }
}
