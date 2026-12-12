mod common;

use sculta_rig::avatar::{self, AvatarExportOptions, Platform, Rank};
use sculta_rig::gltf::{read_glb, Rig};
use sculta_rig::humanoid::{normalize_name, HumanoidMap};
use sculta_rig::math::{distance, Transform};
use sculta_rig::{Influence, MorphTarget, Skeleton, SkinnedMesh};
use serde_json::Value;

const Z_UP: [f64; 3] = [0.0, 0.0, 1.0];

/// Arm strip: vertices along the left arm, weighted to upper arm / forearm / hand.
fn arm_rig() -> Rig {
    let skeleton = common::skyrim_humanoid();
    let w = skeleton.world_positions().expect("w");
    let ua = skeleton.find("NPC L UpperArm [LUar]").expect("ua");
    let fa = skeleton.find("NPC L Forearm [LLar]").expect("fa");
    let hand = skeleton.find("NPC L Hand [LHnd]").expect("hand");
    let mut m = SkinnedMesh {
        name: "Body".into(),
        ..SkinnedMesh::default()
    };
    let b_ua = m.bind_bone("NPC L UpperArm [LUar]", w_inv(&skeleton, ua));
    let b_fa = m.bind_bone("NPC L Forearm [LLar]", w_inv(&skeleton, fa));
    let b_h = m.bind_bone("NPC L Hand [LHnd]", w_inv(&skeleton, hand));
    for (p, b) in [(w[ua], b_ua), (w[fa], b_fa), (w[hand], b_h)] {
        m.positions.push(p);
        m.weights.push(vec![Influence {
            bone: b,
            weight: 1.0,
        }]);
    }
    m.triangles.push([0, 1, 2]);
    m.morphs.push(MorphTarget {
        name: "vrc.v_aa".into(),
        deltas: vec![[0.0, 0.0, 1.0]; 3],
    });
    m.morphs.push(MorphTarget {
        name: "Blink".into(),
        deltas: vec![[0.0; 3]; 3],
    });
    Rig {
        skeleton,
        meshes: vec![m],
    }
}

fn w_inv(s: &Skeleton, i: usize) -> Transform {
    s.world_transforms().expect("w")[i].inverse()
}

#[test]
fn detects_skyrim_humanoid() {
    let s = common::skyrim_humanoid();
    let map = HumanoidMap::detect(&s, &[]).expect("map");
    let rep = map.report(&s);
    assert!(
        rep.missing_required.is_empty(),
        "{:?}",
        rep.missing_required
    );
    assert!(
        rep.hierarchy_issues.is_empty(),
        "{:?}",
        rep.hierarchy_issues
    );
    assert_eq!(rep.mapped["hips"], "NPC Pelvis [Pelv]");
    assert_eq!(rep.mapped["upperChest"], "NPC Spine2 [Spn2]");
    assert_eq!(rep.mapped["leftUpperArm"], "NPC L UpperArm [LUar]");
    assert_eq!(rep.mapped["rightLowerLeg"], "NPC R Calf [RClf]");
    assert_eq!(rep.mapped["leftToes"], "NPC L Toe0 [LToe]");
    assert_eq!(rep.mapped["leftMiddleProximal"], "NPC L Finger20 [LF20]");
    assert!(!rep.mapped.contains_key("leftEye"));
}

fn named_chain(names: &[&str]) -> Skeleton {
    let mut s = Skeleton::new();
    let mut prev = None;
    for (i, n) in names.iter().enumerate() {
        prev = Some(
            s.add_bone(*n, prev, Transform::from_translation([0.0, i as f64, 0.0]))
                .expect("bone"),
        );
    }
    s
}

#[test]
fn detects_mixamo_and_cats_legs() {
    let mixamo = named_chain(&[
        "mixamorig:Hips",
        "mixamorig:LeftUpLeg",
        "mixamorig:LeftLeg",
        "mixamorig:LeftFoot",
        "mixamorig:LeftToeBase",
    ]);
    let m = HumanoidMap::detect(&mixamo, &[])
        .expect("map")
        .report(&mixamo)
        .mapped;
    assert_eq!(m["leftUpperLeg"], "mixamorig:LeftUpLeg");
    assert_eq!(m["leftLowerLeg"], "mixamorig:LeftLeg");
    assert_eq!(m["leftToes"], "mixamorig:LeftToeBase");
    let cats = named_chain(&["Hips", "Left leg", "Left knee", "Left ankle"]);
    let c = HumanoidMap::detect(&cats, &[])
        .expect("map")
        .report(&cats)
        .mapped;
    assert_eq!(c["leftUpperLeg"], "Left leg");
    assert_eq!(c["leftLowerLeg"], "Left knee");
    assert_eq!(c["leftFoot"], "Left ankle");
    let vroid = named_chain(&["J_Bip_C_Hips", "J_Bip_L_UpperLeg"]);
    let v = HumanoidMap::detect(&vroid, &[])
        .expect("map")
        .report(&vroid)
        .mapped;
    assert_eq!(v["hips"], "J_Bip_C_Hips");
    assert_eq!(v["leftUpperLeg"], "J_Bip_L_UpperLeg");
    assert_eq!(normalize_name("DEF-upper_arm.L"), "upperarml");
}

#[test]
fn manual_overrides_win_and_are_validated() {
    let s = named_chain(&["Root", "Body", "Kopf"]);
    let map = HumanoidMap::detect(
        &s,
        &[
            ("head".into(), "Kopf".into()),
            ("Hips".into(), "Body".into()),
        ],
    )
    .expect("map");
    assert_eq!(map.get("head"), s.find("Kopf"));
    assert_eq!(map.get("hips"), s.find("Body"));
    assert!(HumanoidMap::detect(&s, &[("nose".into(), "Kopf".into())]).is_err());
    assert!(HumanoidMap::detect(&s, &[("head".into(), "Missing".into())]).is_err());
}

#[test]
fn performance_ranks() {
    let mut rig = arm_rig();
    let tri = rig.meshes[0].triangles[0];
    rig.meshes[0].triangles = vec![tri; 50_000];
    let pc = avatar::performance(&rig, Platform::Pc);
    assert_eq!(
        pc.stats
            .iter()
            .find(|s| s.stat == "triangles")
            .expect("t")
            .rank,
        Rank::Good
    );
    let quest = avatar::performance(&rig, Platform::Quest);
    assert_eq!(quest.overall, Rank::VeryPoor);
}

#[test]
fn visemes_and_check_warnings() {
    let rig = arm_rig();
    let v = avatar::visemes(&rig);
    assert_eq!(v.visemes_found, vec!["vrc.v_aa".to_string()]);
    assert_eq!(v.visemes_missing.len(), 14);
    let map = HumanoidMap::detect(&rig.skeleton, &[]).expect("map");
    let c = avatar::check(&rig, &map, Platform::Pc, Z_UP).expect("check");
    let left = c.arms.iter().find(|a| a.side == "left").expect("left");
    assert!(
        (left.drop_deg - 45.0).abs() < 2.0,
        "spine2 is tilted 10°: {}",
        left.drop_deg
    );
    assert!(c.warnings.iter().any(|w| w.contains("T-pose")));
    let f = c.facing.expect("facing");
    assert!(f[1] > 0.95, "Skyrim faces +Y: {f:?}");
}

#[test]
fn t_pose_moves_arms_and_skinned_vertices() {
    let mut rig = arm_rig();
    let map = HumanoidMap::detect(&rig.skeleton, &[]).expect("map");
    avatar::apply_t_pose(&mut rig, &map, Z_UP).expect("tpose");
    let arms = avatar::arm_pose(&rig.skeleton, &map, Z_UP).expect("arms");
    for a in &arms {
        assert!(a.drop_deg.abs() < 1e-6, "{a:?}");
        assert!(a.elbow_deg.expect("elbow") < 1e-6);
    }
    let w = rig.skeleton.world_positions().expect("w");
    let ua = rig.skeleton.find("NPC L UpperArm [LUar]").expect("ua");
    let hand = rig.skeleton.find("NPC L Hand [LHnd]").expect("hand");
    assert!(
        (w[hand][2] - w[ua][2]).abs() < 1e-6,
        "hand at shoulder height"
    );
    // Skinned vertices follow their bones; the new rest pose is consistent.
    let m = &rig.meshes[0];
    assert!(distance(m.positions[2], w[hand]) < 1e-6);
    for (k, name) in m.bones.iter().enumerate() {
        let bi = rig.skeleton.find(name).expect("bone");
        let world = rig.skeleton.world_transforms().expect("w")[bi];
        assert!(
            world
                .compose(&m.inverse_bind[k])
                .max_abs_diff(&Transform::IDENTITY)
                < 1e-9
        );
    }
    // Blend shape offsets are rotated with the arm, length kept.
    let d = m.morphs[0].deltas[2];
    assert!((sculta_rig::math::length(d) - 1.0).abs() < 1e-9);
}

fn glb_json(bytes: &[u8]) -> Value {
    let len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    serde_json::from_slice(&bytes[20..20 + len]).expect("json chunk")
}

#[test]
fn exports_vrm_1_0() {
    let rig = arm_rig();
    let opts = AvatarExportOptions {
        z_up: true,
        scale: avatar::SKYRIM_UNIT_M,
        t_pose: true,
        ..Default::default()
    };
    let (bytes, rep) = avatar::export_avatar(&rig, &[], &opts).expect("export");
    assert!(rep.rotated_to_face_z);
    assert!(rep.height_m > 1.0 && rep.height_m < 2.0, "{}", rep.height_m);
    assert_eq!(rep.expressions, vec!["aa".to_string(), "blink".to_string()]);
    let doc = glb_json(&bytes);
    assert_eq!(doc["extensionsUsed"][0], "VRMC_vrm");
    let vrm = &doc["extensions"]["VRMC_vrm"];
    assert_eq!(vrm["specVersion"], "1.0");
    let hips = vrm["humanoid"]["humanBones"]["hips"]["node"]
        .as_u64()
        .expect("hips") as usize;
    assert_eq!(doc["nodes"][hips]["name"], "Hips");
    let lua = vrm["humanoid"]["humanBones"]["leftUpperArm"]["node"]
        .as_u64()
        .expect("lua") as usize;
    assert_eq!(doc["nodes"][lua]["name"], "LeftUpperArm");
    assert_eq!(
        vrm["expressions"]["preset"]["aa"]["morphTargetBinds"][0]["index"],
        0
    );

    // Y-up, metres, facing +Z, still a readable skinned glTF.
    let back = read_glb(&bytes).expect("read");
    let s = &back.skeleton;
    let w = s.world_positions().expect("w");
    let foot = w[s.find("LeftFoot").expect("foot")];
    let toes = w[s.find("LeftToes").expect("toes")];
    assert!(toes[2] > foot[2], "faces +Z");
    let head = w[s.find("Head").expect("head")];
    assert!(head[1] > 1.0, "head is ~1.5 m up: {head:?}");
    let lh = w[s.find("LeftHand").expect("hand")];
    let la = w[s.find("LeftUpperArm").expect("arm")];
    assert!(
        lh[0] > la[0] && (lh[1] - la[1]).abs() < 1e-4,
        "left arm points to +X in T-pose"
    );
    assert_eq!(back.meshes[0].bones[0], "LeftUpperArm");
    assert_eq!(back.meshes[0].morphs[0].name, "vrc.v_aa");
}

#[test]
fn vrm_export_needs_required_bones() {
    let s = named_chain(&["Root", "Body"]);
    let rig = Rig {
        skeleton: s,
        meshes: Vec::new(),
    };
    assert!(avatar::export_avatar(&rig, &[], &AvatarExportOptions::default()).is_err());
    let glb_only = AvatarExportOptions {
        vrm: false,
        ..Default::default()
    };
    assert!(avatar::export_avatar(&rig, &[], &glb_only).is_ok());
}

#[test]
fn viewer_embeds_data() {
    let rig = arm_rig();
    let opts = sculta_rig::viewer::ViewerOptions {
        title: "test </script> & co".into(),
        z_up: true,
        label: "arm".into(),
        compare: Some((common::skyrim_skeleton(1.0, 13.0, true), "ref".into())),
        ..Default::default()
    };
    let html = sculta_rig::viewer::viewer_html(&rig, &opts).expect("html");
    assert!(!html.contains("__DATA__") && !html.contains("__TITLE__"));
    let start =
        html.find("type=\"application/json\">").expect("data") + "type=\"application/json\">".len();
    let end = start + html[start..].find("</script>").expect("end");
    let data: Value = serde_json::from_str(&html[start..end]).expect("embedded json");
    assert_eq!(data["up"], "z");
    assert_eq!(
        data["skeleton"]["names"].as_array().expect("names").len(),
        rig.skeleton.len()
    );
    assert_eq!(data["meshes"][0]["offsets"].as_array().expect("o").len(), 4);
    assert_eq!(data["title"], "test </script> & co");
}
