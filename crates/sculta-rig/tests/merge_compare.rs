mod common;

use sculta_rig::math::distance;
use sculta_rig::nif::skeleton::{skeleton_from_nif, skeleton_to_nif};
use sculta_rig::nif::{NifFile, BS_VERSION_SSE};
use sculta_rig::tools::{
    compare_skeletons, merge_missing_bones, merge_missing_bones_nif, mirror_name, MergeOptions,
    ProportionMode,
};

const PHYSICS: [&str; 7] = [
    "L Breast01",
    "L Breast02",
    "L Breast03",
    "R Breast01",
    "R Breast02",
    "R Breast03",
    "NPC Anus Deep2",
];

fn old_and_reference() -> (sculta_rig::Skeleton, sculta_rig::Skeleton) {
    // Old follower skeleton: 9% smaller, narrow shoulders, no physics bones.
    (
        common::skyrim_skeleton(0.91, 9.5, false),
        common::skyrim_skeleton(1.0, 13.0, true),
    )
}

#[test]
fn inserts_missing_bones_under_reference_parents() {
    let (old, reference) = old_and_reference();
    let (merged, rep) =
        merge_missing_bones(&old, &reference, &MergeOptions::default()).expect("merge");
    merged.validate().expect("valid");
    assert_eq!(rep.added.len(), PHYSICS.len());
    for name in PHYSICS {
        let i = merged
            .find(name)
            .unwrap_or_else(|| panic!("{name} inserted"));
        let parent = merged.bones[i].parent.map(|p| merged.bones[p].name.clone());
        let r = reference.find(name).expect("ref");
        let ref_parent = reference.bones[r]
            .parent
            .map(|p| reference.bones[p].name.clone());
        assert_eq!(parent, ref_parent, "parent of {name}");
    }
    // Existing bones keep their exact transforms (proportions and narrow shoulders stay).
    for (i, b) in old.bones.iter().enumerate() {
        assert_eq!(merged.bones[i], *b);
    }
    assert!(
        rep.global_scale > 0.8 && rep.global_scale < 1.0,
        "{}",
        rep.global_scale
    );
    assert!(rep.parent_mismatches.is_empty());
}

#[test]
fn proportion_modes_scale_inserted_offsets() {
    let (old, reference) = old_and_reference();
    let off = |mode| {
        let (m, _) = merge_missing_bones(
            &old,
            &reference,
            &MergeOptions {
                mode,
                only: Vec::new(),
            },
        )
        .expect("merge");
        m.bones[m.find("L Breast01").expect("b")].local.translation
    };
    let none = off(ProportionMode::None);
    let global = off(ProportionMode::Global);
    let parent = off(ProportionMode::Parent);
    assert_eq!(
        none,
        reference.bones[reference.find("L Breast01").expect("b")]
            .local
            .translation
    );
    assert!(global[1] < none[1]);
    // Spine2's own segment is exactly 0.91× in the old skeleton.
    assert!((parent[1] / none[1] - 0.91).abs() < 1e-9, "{parent:?}");
}

#[test]
fn only_filter_pulls_in_ancestors() {
    let (old, reference) = old_and_reference();
    let opts = MergeOptions {
        mode: ProportionMode::Global,
        only: vec!["l breast03".into(), "Nope".into()],
    };
    let (merged, rep) = merge_missing_bones(&old, &reference, &opts).expect("merge");
    let names: Vec<_> = rep.added.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["L Breast01", "L Breast02", "L Breast03"]);
    assert_eq!(rep.unknown_only, vec!["Nope".to_string()]);
    assert!(merged.find("R Breast01").is_none());
}

#[test]
fn nif_merge_appends_nodes_and_keeps_existing_blocks() {
    let (old, reference) = old_and_reference();
    let mut old_nif = skeleton_to_nif(&old, BS_VERSION_SSE).expect("old nif");
    let ref_nif = skeleton_to_nif(&reference, BS_VERSION_SSE).expect("ref nif");
    // Different root names, as between two real skeleton files.
    old_nif.header.strings[0] = "skeleton_female.nif".into();
    let old_bytes = old_nif.write().expect("write old");
    let old_nif = NifFile::read(&old_bytes).expect("read old");

    let (out, rep) =
        merge_missing_bones_nif(&old_nif, &ref_nif, &MergeOptions::default()).expect("merge");
    assert_eq!(
        rep.root_alias,
        Some((
            "skeleton.nif".to_string(),
            "skeleton_female.nif".to_string()
        ))
    );
    assert_eq!(rep.added.len(), PHYSICS.len());
    assert_eq!(out.blocks.len(), old_nif.blocks.len() + PHYSICS.len());
    // Old blocks are unchanged except for parents that gained children.
    let parents: Vec<i32> = vec![
        old_nif
            .blocks
            .iter()
            .position(|b| {
                b.as_node()
                    .is_some_and(|n| old_nif.string(n.av.name) == Some("NPC Spine2 [Spn2]"))
            })
            .expect("spine2") as i32,
        old_nif
            .blocks
            .iter()
            .position(|b| {
                b.as_node()
                    .is_some_and(|n| old_nif.string(n.av.name) == Some("NPC Pelvis [Pelv]"))
            })
            .expect("pelvis") as i32,
    ];
    for (i, b) in old_nif.blocks.iter().enumerate() {
        if !parents.contains(&(i as i32)) {
            assert_eq!(&out.blocks[i], b, "block {i} untouched");
        }
    }
    // Written file reads back with the new bones at the expected world positions.
    let back = NifFile::read(&out.write().expect("write")).expect("read");
    let skel = skeleton_from_nif(&back).expect("skel").skeleton;
    let world = skel.world_positions().expect("w");
    for a in &rep.added {
        let i = skel.find(&a.name).expect("bone");
        assert!(distance(world[i], a.world_position) < 1e-3, "{}", a.name);
    }
    // Merging again adds nothing.
    let (_, again) =
        merge_missing_bones_nif(&back, &ref_nif, &MergeOptions::default()).expect("merge 2");
    assert!(again.added.is_empty());
}

#[test]
fn compare_reports_size_widths_and_missing() {
    let (old, reference) = old_and_reference();
    let rep = compare_skeletons(&old, &reference).expect("compare");
    assert_eq!(rep.only_in_b.len(), PHYSICS.len());
    assert!(rep.only_in_a.is_empty());
    let ratio = rep.size_ratio.expect("ratio");
    assert!(ratio < 0.95 && ratio > 0.8, "{ratio}");
    let shoulders = rep
        .widths
        .iter()
        .find(|w| w.left == "NPC L UpperArm [LUar]")
        .expect("shoulder width");
    assert!((shoulders.width_a - 2.0 * 9.5 * 0.91).abs() < 1e-9);
    assert!((shoulders.width_b - 26.0).abs() < 1e-9);
    assert!(rep.bones.windows(2).all(|w| w[0].distance >= w[1].distance));
    let head = rep
        .bones
        .iter()
        .find(|b| b.name == "NPC Head [Head]")
        .expect("head");
    assert!(head.distance > 5.0);
}

#[test]
fn mirror_names() {
    assert_eq!(
        mirror_name("NPC L UpperArm [LUar]").as_deref(),
        Some("NPC R UpperArm [RUar]")
    );
    assert_eq!(mirror_name("L Breast01").as_deref(), Some("R Breast01"));
    assert_eq!(mirror_name("NPC LB Anus2").as_deref(), Some("NPC RB Anus2"));
    assert_eq!(mirror_name("hand.L").as_deref(), Some("hand.R"));
    assert_eq!(mirror_name("NPC Spine [Spn0]"), None);
}
