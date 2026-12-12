//! Shared fixtures: synthetic Skyrim-like skeletons and skinned NIF blocks.
//! No game files are used; everything is generated here.
#![allow(dead_code, reason = "each test binary uses a different subset")]

use sculta_rig::math::{axis_angle, Transform};
use sculta_rig::nif::io::Writer;
use sculta_rig::Skeleton;
use std::path::PathBuf;

pub const SHOULDER_REF: f64 = 13.0;

/// Female-skeleton-like hierarchy. `size` scales all offsets, `shoulder_x` sets the clavicle
/// offset, `with_physics` adds the 3BA-style breast bones.
pub fn skyrim_skeleton(size: f64, shoulder_x: f64, with_physics: bool) -> Skeleton {
    let mut s = Skeleton::new();
    let t = |x: f64, y: f64, z: f64| Transform::from_translation([x * size, y * size, z * size]);
    let add = |s: &mut Skeleton, name: &str, parent: Option<&str>, local: Transform| {
        let p = parent.map(|p| s.find(p).expect("parent exists"));
        s.add_bone(name, p, local).expect("bone added");
    };
    add(&mut s, "skeleton.nif", None, Transform::IDENTITY);
    add(
        &mut s,
        "NPC Root [Root]",
        Some("skeleton.nif"),
        Transform::IDENTITY,
    );
    add(
        &mut s,
        "NPC COM [COM ]",
        Some("NPC Root [Root]"),
        t(0.0, 0.0, 68.0),
    );
    add(
        &mut s,
        "NPC Pelvis [Pelv]",
        Some("NPC COM [COM ]"),
        Transform::IDENTITY,
    );
    add(
        &mut s,
        "NPC L Thigh [LThg]",
        Some("NPC Pelvis [Pelv]"),
        t(8.0, 0.0, -5.0),
    );
    add(
        &mut s,
        "NPC R Thigh [RThg]",
        Some("NPC Pelvis [Pelv]"),
        t(-8.0, 0.0, -5.0),
    );
    add(
        &mut s,
        "NPC Spine [Spn0]",
        Some("NPC Pelvis [Pelv]"),
        t(0.0, 0.0, 6.0),
    );
    add(
        &mut s,
        "NPC Spine1 [Spn1]",
        Some("NPC Spine [Spn0]"),
        t(0.0, 0.0, 8.0),
    );
    let mut spine2 = t(0.0, 0.5, 9.0);
    spine2.rotation = axis_angle([1.0, 0.0, 0.0], 10f64.to_radians());
    add(
        &mut s,
        "NPC Spine2 [Spn2]",
        Some("NPC Spine1 [Spn1]"),
        spine2,
    );
    add(
        &mut s,
        "NPC Neck [Neck]",
        Some("NPC Spine2 [Spn2]"),
        t(0.0, 0.0, 12.0),
    );
    add(
        &mut s,
        "NPC Head [Head]",
        Some("NPC Neck [Neck]"),
        t(0.0, 0.0, 7.0),
    );
    for (side, sign) in [("L", -1.0), ("R", 1.0)] {
        let clv = format!("NPC {side} Clavicle [{side}Clv]");
        add(
            &mut s,
            &clv,
            Some("NPC Spine2 [Spn2]"),
            Transform::from_translation([sign * 2.0 * size, 0.0, 9.0 * size]),
        );
        add(
            &mut s,
            &format!("NPC {side} UpperArm [{side}Uar]"),
            Some(&clv),
            Transform::from_translation([sign * (shoulder_x - 2.0) * size, 0.0, 0.0]),
        );
        if with_physics {
            let b1 = format!("{side} Breast01");
            add(
                &mut s,
                &b1,
                Some("NPC Spine2 [Spn2]"),
                t(sign * 4.0, 6.0, 3.0),
            );
            add(
                &mut s,
                &format!("{side} Breast02"),
                Some(&b1),
                t(0.0, 2.0, 0.0),
            );
            add(
                &mut s,
                &format!("{side} Breast03"),
                Some(&format!("{side} Breast02")),
                t(0.0, 1.5, 0.0),
            );
        }
    }
    if with_physics {
        add(
            &mut s,
            "NPC Anus Deep2",
            Some("NPC Pelvis [Pelv]"),
            t(0.0, -2.0, -6.0),
        );
    }
    s
}

/// Unique scratch folder for one test.
pub fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sculta-rig-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir
}

pub fn half(v: f32) -> u16 {
    // Exact for the simple weights used in tests (0, 0.25, 0.5, 0.75, 1).
    if v == 0.0 {
        return 0;
    }
    let bits = v.to_bits();
    let exp = ((bits >> 23) & 0xFF) as i32 - 127 + 15;
    let mant = (bits >> 13) & 0x3FF;
    ((exp as u16) << 10) | mant as u16
}

const VA_VERTEX: u64 = 0x001;
const VA_SKINNED: u64 = 0x040;
const VA_FULLPREC: u64 = 0x400;

/// SSE vertex descriptor: position (12) + unused W (4) + skin data (8 + 4) = 28 bytes.
pub fn skinned_desc() -> u64 {
    7 | (4 << 28) | ((VA_VERTEX | VA_SKINNED | VA_FULLPREC) << 44)
}

/// Packed SSE vertex data with skin weights/indices.
pub fn vertex_data(positions: &[[f32; 3]], skin: &[[(u8, f32); 4]]) -> Vec<u8> {
    let mut w = Writer::new();
    for (p, s) in positions.iter().zip(skin) {
        w.vec3(*p);
        w.i32(0);
        for (_, wt) in s {
            w.u16(half(*wt));
        }
        for (b, _) in s {
            w.u8(*b);
        }
    }
    w.buf
}

pub fn av_object(w: &mut Writer, name: i32) {
    w.i32(name);
    w.u32(0); // extra data
    w.i32(-1); // controller
    w.u32(14); // flags
    w.vec3([0.0; 3]);
    w.mat3([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
    w.f32(1.0);
    w.i32(-1); // collision
}

/// `BSTriShape` (SSE). With `inline_data` the vertices live in the shape, otherwise in the
/// skin partition (`data size` 0, as Skyrim SE stores skinned bodies).
pub fn bs_tri_shape(
    name: i32,
    skin: i32,
    positions: &[[f32; 3]],
    tris: &[[u16; 3]],
    skin_data: &[[(u8, f32); 4]],
    inline_data: bool,
) -> Vec<u8> {
    let mut w = Writer::new();
    av_object(&mut w, name);
    w.vec3([0.0; 3]);
    w.f32(10.0);
    w.i32(skin);
    w.i32(-1);
    w.i32(-1);
    w.u64(skinned_desc());
    w.u16(tris.len() as u16);
    w.u16(positions.len() as u16);
    if inline_data {
        let vd = vertex_data(positions, skin_data);
        w.u32(vd.len() as u32);
        w.bytes(&vd);
        for t in tris {
            for i in t {
                w.u16(*i);
            }
        }
    } else {
        w.u32(0);
    }
    w.u32(0); // particle data size
    w.buf
}

pub fn dismember_skin_instance(data: i32, partition: i32, root: i32, bones: &[i32]) -> Vec<u8> {
    let mut w = Writer::new();
    w.i32(data);
    w.i32(partition);
    w.i32(root);
    w.u32(bones.len() as u32);
    for b in bones {
        w.i32(*b);
    }
    w.u32(1);
    w.u16(1);
    w.u16(32); // SBP_32_BODY
    w.buf
}

/// `NiSkinData`; `weights[bone]` lists (vertex, weight). `with_weights = false` omits them.
pub fn skin_data(
    bone_world: &[Transform],
    weights: &[Vec<(u16, f32)>],
    with_weights: bool,
) -> Vec<u8> {
    let mut w = Writer::new();
    let ident = |w: &mut Writer, t: &Transform| {
        let r = t.rotation;
        w.mat3([
            [r[0][0] as f32, r[0][1] as f32, r[0][2] as f32],
            [r[1][0] as f32, r[1][1] as f32, r[1][2] as f32],
            [r[2][0] as f32, r[2][1] as f32, r[2][2] as f32],
        ]);
        w.vec3(t.translation.map(|v| v as f32));
        w.f32(t.scale as f32);
    };
    ident(&mut w, &Transform::IDENTITY);
    w.u32(bone_world.len() as u32);
    w.u8(u8::from(with_weights));
    for (bw, list) in bone_world.iter().zip(weights) {
        ident(&mut w, &bw.inverse());
        w.vec3([0.0; 3]);
        w.f32(5.0);
        w.u16(list.len() as u16);
        if with_weights {
            for (v, wt) in list {
                w.u16(*v);
                w.f32(*wt);
            }
        }
    }
    w.buf
}

/// SSE `NiSkinPartition` with one partition covering all vertices.
pub fn skin_partition(
    positions: &[[f32; 3]],
    tris: &[[u16; 3]],
    skin: &[[(u8, f32); 4]],
    bones: &[u16],
) -> Vec<u8> {
    let mut w = Writer::new();
    w.u32(1);
    let vd = vertex_data(positions, skin);
    w.u32(vd.len() as u32);
    w.u32(28);
    w.u64(skinned_desc());
    w.bytes(&vd);
    let nv = positions.len() as u16;
    w.u16(nv);
    w.u16(tris.len() as u16);
    w.u16(bones.len() as u16);
    w.u16(0); // strips
    w.u16(4); // weights per vertex
    for b in bones {
        w.u16(*b);
    }
    w.u8(1);
    for i in 0..nv {
        w.u16(i);
    }
    w.u8(1);
    for s in skin {
        for (_, wt) in s {
            w.f32(*wt);
        }
    }
    w.u8(1); // has faces
    for t in tris {
        for i in t {
            w.u16(*i);
        }
    }
    w.u8(1);
    for s in skin {
        for (b, _) in s {
            w.u8(*b);
        }
    }
    w.u8(0); // LOD level
    w.u8(1); // global VB
    w.u64(skinned_desc());
    for t in tris {
        for i in t {
            w.u16(*i);
        }
    }
    w.buf
}

/// Full humanoid Skyrim-style skeleton (Z-up, facing +Y) with A-pose arms (45° down),
/// legs, feet and toes.
pub fn skyrim_humanoid() -> Skeleton {
    let mut s = skyrim_skeleton(1.0, SHOULDER_REF, true);
    let a = 45f64.to_radians();
    for (side, sign) in [("L", -1.0), ("R", 1.0)] {
        let p = |s: &Skeleton, n: &str| s.find(n).expect("parent");
        let ua = p(&s, &format!("NPC {side} UpperArm [{side}Uar]"));
        let fa = s
            .add_bone(
                format!("NPC {side} Forearm [{side}Lar]"),
                Some(ua),
                Transform::from_translation([sign * 25.0 * a.cos(), 0.0, -25.0 * a.sin()]),
            )
            .expect("fa");
        let h = s
            .add_bone(
                format!("NPC {side} Hand [{side}Hnd]"),
                Some(fa),
                Transform::from_translation([sign * 22.0 * a.cos(), 0.0, -22.0 * a.sin()]),
            )
            .expect("hand");
        s.add_bone(
            format!("NPC {side} Finger20 [{side}F20]"),
            Some(h),
            Transform::from_translation([sign * 7.0 * a.cos(), 0.0, -7.0 * a.sin()]),
        )
        .expect("finger");
        let th = p(&s, &format!("NPC {side} Thigh [{side}Thg]"));
        let calf = s
            .add_bone(
                format!("NPC {side} Calf [{side}Clf]"),
                Some(th),
                Transform::from_translation([0.0, 0.0, -30.0]),
            )
            .expect("calf");
        let foot = s
            .add_bone(
                format!("NPC {side} Foot [{side}ft ]"),
                Some(calf),
                Transform::from_translation([0.0, 0.0, -30.0]),
            )
            .expect("foot");
        s.add_bone(
            format!("NPC {side} Toe0 [{side}Toe]"),
            Some(foot),
            Transform::from_translation([0.0, 10.0, -3.0]),
        )
        .expect("toe");
    }
    s
}
