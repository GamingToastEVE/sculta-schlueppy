//! Writes demo files built from synthetic data (no game files):
//! `cargo run -p sculta-rig --example demo -- <out-dir>`
//!
//! - `old.nif`: small skeleton with narrow shoulders and no physics bones
//! - `reference.nif`: larger skeleton with breast physics bones
//! - `merged.nif`: `old.nif` plus the missing bones from `reference.nif`
//! - `body.glb`: a tube "body" skinned to the merged skeleton
//! - `view.html`: viewer of the body + merged skeleton, reference overlaid

use sculta_rig::gltf::Rig;
use sculta_rig::math::{self, axis_angle, Transform};
use sculta_rig::nif::skeleton::{skeleton_from_nif, skeleton_to_nif};
use sculta_rig::nif::BS_VERSION_SSE;
use sculta_rig::tools::{merge_missing_bones_nif, MergeOptions};
use sculta_rig::viewer::{viewer_html, ViewerOptions};
use sculta_rig::{Influence, Skeleton, SkinnedMesh};
use std::path::PathBuf;

fn skeleton(
    size: f64,
    shoulder: f64,
    physics: bool,
) -> Result<Skeleton, Box<dyn std::error::Error>> {
    let mut s = Skeleton::new();
    let t = |x: f64, y: f64, z: f64| Transform::from_translation([x * size, y * size, z * size]);
    let mut add = |name: &str,
                   parent: Option<&str>,
                   local: Transform|
     -> Result<(), Box<dyn std::error::Error>> {
        let p = parent.and_then(|p| s.find(p));
        s.add_bone(name, p, local)?;
        Ok(())
    };
    add("skeleton.nif", None, Transform::IDENTITY)?;
    add("NPC Root [Root]", Some("skeleton.nif"), Transform::IDENTITY)?;
    add(
        "NPC Pelvis [Pelv]",
        Some("NPC Root [Root]"),
        t(0.0, 0.0, 68.0),
    )?;
    add(
        "NPC Spine [Spn0]",
        Some("NPC Pelvis [Pelv]"),
        t(0.0, 0.0, 6.0),
    )?;
    add(
        "NPC Spine1 [Spn1]",
        Some("NPC Spine [Spn0]"),
        t(0.0, 0.0, 8.0),
    )?;
    let mut sp2 = t(0.0, 0.5, 9.0);
    sp2.rotation = axis_angle([1.0, 0.0, 0.0], 0.1);
    add("NPC Spine2 [Spn2]", Some("NPC Spine1 [Spn1]"), sp2)?;
    add(
        "NPC Neck [Neck]",
        Some("NPC Spine2 [Spn2]"),
        t(0.0, 0.0, 12.0),
    )?;
    add("NPC Head [Head]", Some("NPC Neck [Neck]"), t(0.0, 0.0, 9.0))?;
    let a = 45f64.to_radians();
    for (side, sx) in [("L", -1.0), ("R", 1.0)] {
        let n = |b: &str, tag: &str| format!("NPC {side} {b} [{side}{tag}]");
        add(
            &n("Clavicle", "Clv"),
            Some("NPC Spine2 [Spn2]"),
            t(sx * 2.0, 0.0, 9.0),
        )?;
        add(
            &n("UpperArm", "Uar"),
            Some(&n("Clavicle", "Clv")),
            Transform::from_translation([sx * (shoulder - 2.0) * size, 0.0, 0.0]),
        )?;
        add(
            &n("Forearm", "Lar"),
            Some(&n("UpperArm", "Uar")),
            t(sx * 25.0 * a.cos(), 0.0, -25.0 * a.sin()),
        )?;
        add(
            &n("Hand", "Hnd"),
            Some(&n("Forearm", "Lar")),
            t(sx * 22.0 * a.cos(), 0.0, -22.0 * a.sin()),
        )?;
        add(
            &n("Thigh", "Thg"),
            Some("NPC Pelvis [Pelv]"),
            t(sx * 8.0, 0.0, -5.0),
        )?;
        add(
            &n("Calf", "Clf"),
            Some(&n("Thigh", "Thg")),
            t(0.0, 0.0, -30.0),
        )?;
        add(
            &n("Foot", "ft "),
            Some(&n("Calf", "Clf")),
            t(0.0, 0.0, -30.0),
        )?;
        add(
            &n("Toe0", "Toe"),
            Some(&n("Foot", "ft ")),
            t(0.0, 9.0, -3.0),
        )?;
        if physics {
            add(
                &format!("{side} Breast01"),
                Some("NPC Spine2 [Spn2]"),
                t(sx * 4.0, 6.0, 3.0),
            )?;
            add(
                &format!("{side} Breast02"),
                Some(&format!("{side} Breast01")),
                t(0.0, 2.0, 0.0),
            )?;
            add(
                &format!("{side} Breast03"),
                Some(&format!("{side} Breast02")),
                t(0.0, 1.5, 0.0),
            )?;
        }
    }
    Ok(s)
}

/// One 8-sided tube per bone segment, weights blended from parent to child.
fn tube_body(s: &Skeleton) -> Result<SkinnedMesh, Box<dyn std::error::Error>> {
    let world = s.world_transforms()?;
    let mut m = SkinnedMesh {
        name: "Body".into(),
        ..SkinnedMesh::default()
    };
    for (i, b) in s.bones.iter().enumerate() {
        let Some(p) = b.parent else { continue };
        if s.bones[p].parent.is_none()
            || math::distance(world[i].translation, world[p].translation) < 1e-6
        {
            continue;
        }
        let bp = m.bind_bone(&s.bones[p].name, world[p].inverse());
        let bc = m.bind_bone(&b.name, world[i].inverse());
        let (a, c) = (world[p].translation, world[i].translation);
        let axis = math::normalize(math::sub(c, a)).unwrap_or([0.0, 0.0, 1.0]);
        let helper = if axis[2].abs() < 0.9 {
            [0.0, 0.0, 1.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let u = math::normalize(math::cross(axis, helper)).unwrap_or([1.0, 0.0, 0.0]);
        let v = math::cross(axis, u);
        let r = if b.name.contains("Breast") { 1.6 } else { 2.2 };
        let base = m.positions.len() as u32;
        let rings = 4;
        for k in 0..=rings {
            let f = f64::from(k) / f64::from(rings);
            let center = math::add(a, math::scale(math::sub(c, a), f));
            for j in 0..8 {
                let ang = f64::from(j) * std::f64::consts::TAU / 8.0;
                let off = math::add(math::scale(u, r * ang.cos()), math::scale(v, r * ang.sin()));
                m.positions.push(math::add(center, off));
                #[expect(clippy::cast_possible_truncation, reason = "demo weights")]
                let wc = f as f32;
                m.weights.push(vec![
                    Influence {
                        bone: bp,
                        weight: 1.0 - wc,
                    },
                    Influence {
                        bone: bc,
                        weight: wc,
                    },
                ]);
            }
        }
        for k in 0..rings {
            for j in 0..8 {
                let i0 = base + k * 8 + j;
                let i1 = base + k * 8 + (j + 1) % 8;
                m.triangles.push([i0, i1, i0 + 8]);
                m.triangles.push([i1, i1 + 8, i0 + 8]);
            }
        }
    }
    for w in &mut m.weights {
        w.retain(|i| i.weight > 0.0);
    }
    Ok(m)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "sculta-rig-demo".into()),
    );
    std::fs::create_dir_all(&dir)?;
    let old = skeleton_to_nif(&skeleton(0.91, 9.5, false)?, BS_VERSION_SSE)?;
    let reference = skeleton_to_nif(&skeleton(1.0, 13.0, true)?, BS_VERSION_SSE)?;
    old.write_file(&dir.join("old.nif"))?;
    reference.write_file(&dir.join("reference.nif"))?;
    let (merged, report) = merge_missing_bones_nif(&old, &reference, &MergeOptions::default())?;
    merged.write_file(&dir.join("merged.nif"))?;
    let skel = skeleton_from_nif(&merged)?.skeleton;
    let rig = Rig {
        meshes: vec![tube_body(&skel)?],
        skeleton: skel,
    };
    std::fs::write(dir.join("body.glb"), sculta_rig::write_glb(&rig)?)?;
    let ref_skel = skeleton_from_nif(&reference)?.skeleton;
    let opts = ViewerOptions {
        title: "sculta-rig demo: merged skeleton".into(),
        z_up: true,
        label: "merged.nif".into(),
        compare: Some((ref_skel, "reference.nif".into())),
        note: format!("{} bones added", report.added.len()),
        ..ViewerOptions::default()
    };
    std::fs::write(dir.join("view.html"), viewer_html(&rig, &opts)?)?;
    println!("wrote demo files to {}", dir.display());
    Ok(())
}
