//! Self-contained HTML viewer: one file, no network access, opens in any browser.
//! Shows meshes, the skeleton (click a bone for its position and a weight heatmap), and an
//! optional second skeleton overlaid for comparison.

use crate::gltf::Rig;
use crate::skeleton::Skeleton;
use crate::RigError;
use serde_json::{json, Value};
use std::collections::BTreeMap;

const TEMPLATE: &str = include_str!("viewer.html");

#[derive(Debug, Clone, Default)]
pub struct ViewerOptions {
    pub title: String,
    /// `true` when the model is Z-up (Skyrim / NIF), `false` for Y-up (glTF).
    pub z_up: bool,
    /// Label of the main skeleton in the legend.
    pub label: String,
    /// Optional skeleton drawn on top for comparison, with its label.
    pub compare: Option<(Skeleton, String)>,
    /// Bone name → humanoid name tags shown in the bone list.
    pub humanoid: BTreeMap<String, String>,
    pub note: String,
    /// Set by `sculta-rig serve`: the page polls `/version` and reloads when it changes.
    pub live_version: Option<String>,
}

fn round(v: f64) -> Value {
    json!((v * 10_000.0).round() / 10_000.0)
}

fn skeleton_json(s: &Skeleton, label: &str) -> Result<Value, RigError> {
    let world = s.world_positions()?;
    Ok(json!({
        "label": label,
        "names": s.bones.iter().map(|b| b.name.clone()).collect::<Vec<_>>(),
        "parents": s.bones.iter().map(|b| b.parent.map_or(-1, |p| i64::try_from(p).unwrap_or(-1))).collect::<Vec<_>>(),
        "world": world.iter().map(|p| p.iter().map(|&c| round(c)).collect::<Vec<_>>()).collect::<Vec<_>>(),
    }))
}

/// Builds the viewer HTML for `rig`.
pub fn viewer_html(rig: &Rig, opts: &ViewerOptions) -> Result<String, RigError> {
    let mut meshes = Vec::with_capacity(rig.meshes.len());
    for m in &rig.meshes {
        let mut offsets = Vec::with_capacity(m.weights.len() + 1);
        let mut infl = Vec::new();
        offsets.push(0usize);
        for list in &m.weights {
            for i in list {
                infl.push(i64::from(i.bone));
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "weights are rounded to 1/1000"
                )]
                infl.push((f64::from(i.weight) * 1000.0).round() as i64);
            }
            offsets.push(infl.len() / 2);
        }
        meshes.push(json!({
            "name": m.name,
            "positions": m.positions.iter().flatten().map(|&c| round(c)).collect::<Vec<_>>(),
            "indices": m.triangles.iter().flatten().copied().collect::<Vec<_>>(),
            "bones": m.bones,
            "offsets": offsets,
            "infl": infl,
        }));
    }
    let data = json!({
        "title": opts.title,
        "up": if opts.z_up { "z" } else { "y" },
        "label": opts.label,
        "note": opts.note,
        "live": opts.live_version,
        "skeleton": skeleton_json(&rig.skeleton, &opts.label)?,
        "compare": match &opts.compare { Some((s, l)) => skeleton_json(s, l)?, None => Value::Null },
        "humanoid": opts.humanoid,
        "meshes": meshes,
    });
    // `</` must not appear inside the <script> element.
    let data = serde_json::to_string(&data)
        .map_err(|e| RigError::Invalid(e.to_string()))?
        .replace("</", "<\\/");
    let title = opts
        .title
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    Ok(TEMPLATE
        .replacen("__TITLE__", &title, 1)
        .replacen("__DATA__", &data, 1))
}
