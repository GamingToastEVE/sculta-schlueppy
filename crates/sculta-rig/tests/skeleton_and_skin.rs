mod common;

use sculta_rig::math::{axis_angle, distance, Transform};
use sculta_rig::{Influence, Skeleton, SkinnedMesh};

#[test]
fn world_positions_follow_parent_rotation_and_scale() {
    let mut s = Skeleton::new();
    let mut root = Transform::from_translation([0.0, 0.0, 10.0]);
    root.rotation = axis_angle([0.0, 0.0, 1.0], 90f64.to_radians());
    root.scale = 2.0;
    let r = s.add_bone("root", None, root).expect("root");
    let c = s
        .add_bone(
            "child",
            Some(r),
            Transform::from_translation([1.0, 0.0, 0.0]),
        )
        .expect("child");
    let w = s.world_positions().expect("world");
    // x axis rotated to +y, doubled by the parent's scale.
    assert!(distance(w[c], [0.0, 2.0, 10.0]) < 1e-9, "{:?}", w[c]);
}

#[test]
fn set_world_round_trips() {
    let mut s = common::skyrim_skeleton(1.0, common::SHOULDER_REF, false);
    let i = s.find("NPC L UpperArm [LUar]").expect("bone");
    let mut target = s.world_transforms().expect("world")[i];
    target.translation[0] += 1.5;
    s.set_world(i, target).expect("set");
    let after = s.world_transforms().expect("world")[i];
    assert!(after.max_abs_diff(&target) < 1e-9);
}

#[test]
fn rejects_duplicates_and_cycles() {
    let mut s = Skeleton::new();
    s.add_bone("A", None, Transform::IDENTITY).expect("a");
    assert!(
        s.add_bone("a", None, Transform::IDENTITY).is_err(),
        "names are case-insensitive"
    );
    s.add_bone("B", Some(0), Transform::IDENTITY).expect("b");
    s.bones[0].parent = Some(1);
    assert!(s.validate().is_err());
    assert!(s.world_transforms().is_err());
}

#[test]
fn find_is_case_insensitive() {
    let s = common::skyrim_skeleton(1.0, common::SHOULDER_REF, true);
    assert_eq!(s.find("npc spine2 [spn2]"), s.find("NPC Spine2 [Spn2]"));
    assert!(s.find("missing").is_none());
}

#[test]
fn weights_normalize_and_limit() {
    let mut m = SkinnedMesh {
        name: "m".into(),
        positions: vec![[0.0; 3]; 2],
        bones: (0..6).map(|i| format!("b{i}")).collect(),
        inverse_bind: vec![Transform::IDENTITY; 6],
        weights: vec![Vec::new(); 2],
        ..SkinnedMesh::default()
    };
    for b in 0..6 {
        m.set_weight(0, b, (b + 1) as f32).expect("weight");
    }
    m.set_weight(1, 2, 3.0).expect("weight");
    m.limit_influences(4);
    assert_eq!(m.weights[0].len(), 4);
    let sum: f32 = m.weights[0].iter().map(|i| i.weight).sum();
    assert!((sum - 1.0).abs() < 1e-6);
    assert_eq!(
        m.weights[0][0],
        Influence {
            bone: 5,
            weight: 6.0 / 18.0
        }
    );
    assert_eq!(
        m.weights[1],
        vec![Influence {
            bone: 2,
            weight: 1.0
        }]
    );
    assert_eq!(m.max_influences(), 4);
    m.validate().expect("valid");
}

#[test]
fn poly_mesh_conversion_and_nearest_bone_bind() {
    let mut pm = sculta_core::PolyMesh::new();
    for p in [
        [0.0, 0.0, 0.0],
        [10.0, 0.0, 0.0],
        [0.0, 0.0, 100.0],
        [10.0, 0.0, 100.0],
    ] {
        pm.add_vert(sculta_core::math::Vec3::new(p[0], p[1], p[2]));
    }
    pm.add_face(vec![0, 1, 3, 2], 0, None);
    let mut m = SkinnedMesh::from_poly_mesh("quad", &pm);
    assert_eq!(m.triangles.len(), 2);
    let s = common::skyrim_skeleton(1.0, common::SHOULDER_REF, false);
    m.bind_nearest_bone(&s).expect("bind");
    m.validate().expect("valid");
    assert_eq!(m.unweighted_vertices(), 0);
    let low = &m.bones[m.weights[0][0].bone as usize];
    let high = &m.bones[m.weights[2][0].bone as usize];
    assert_ne!(low, high, "feet and head go to different bones");
    let back = m.to_poly_mesh();
    assert_eq!(back.verts.len(), 4);
    assert_eq!(back.faces.len(), 2);
}
