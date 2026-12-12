# sculta-rig

Opt-in rigging addon for Sculta (excluded from `default-members`, like `sculta-print`):

- **Skeleton**: bone hierarchy (name, parent, local translation / rotation / uniform scale) with world-space evaluation.
- **Skinning**: `SkinnedMesh` with per-vertex bone weights, inverse bind transforms, normalize / limit influences, conversion to and from `PolyMesh`.
- **glTF**: `.glb` import and export of joints, skins, `inverseBindMatrices`, `JOINTS_n` / `WEIGHTS_n` (optional Z-up → Y-up).
- **Skyrim NIF** (Gamebryo 20.2.0.7): read and write skeleton NIFs for Skyrim SE (BS version 100) and LE (BS version 83); read skinned `BSTriShape` / `BSDynamicTriShape` / `NiTriShape` with `NiSkinInstance` / `BSDismemberSkinInstance`, `NiSkinData` and `NiSkinPartition` (bone names, weights, vertices, triangles). Blocks that are not nodes are kept as raw bytes, so read → write reproduces the file.
- **VRChat / VRM avatars**: humanoid bone detection (Skyrim, Mixamo, Blender/Rigify, VRoid, Unity/CATS names, plus manual `--map`), VRChat performance rank (PC / Quest), viseme and blend-shape check, T-pose (arms straightened, skinned vertices and blend shapes follow), VRM 1.0 export (`.vrm`: Y-up, metres, facing +Z, Unity bone names, viseme expressions) for Unity with UniVRM. VRChat-only parts (PhysBones, expression menus, upload) are done in Unity with the VRChat SDK.
- **Viewer**: `view` writes one self-contained HTML file (no internet needed): mesh, bones, click a bone for its position and a weight heatmap, optional second skeleton overlaid.
- **Live viewer**: `serve` starts a viewer on `http://127.0.0.1:8765` (this computer only) that reloads by itself when the watched files change, keeping camera, selected bone and toggles.
- **Tools**: insert bones that a skeleton lacks from a reference skeleton (reference parent and bind transform, existing bones untouched, offsets scaled by `global`, `parent` or `none`), and compare two skeletons (size ratio, missing bones, parent changes, left/right widths such as shoulders, per-bone distances).

```bash
cargo build --release -p sculta-rig

sculta-rig info skeleton_female.nif --bones
sculta-rig compare old/skeleton_female.nif xpmse/skeleton_female.nif
sculta-rig merge old/skeleton_female.nif xpmse/skeleton_female.nif --out merged/skeleton_female.nif
sculta-rig merge old.nif xpmse.nif --dry-run --only "L Breast01" --only "R Breast01"
sculta-rig convert femalebody_1.nif --out body.glb --y-up
sculta-rig view femalebody_1.nif --skeleton skeleton_female.nif --compare xpmse/skeleton_female.nif --out view.html
sculta-rig serve skeleton_female.nif --compare xpmse/skeleton_female.nif --open   # live, Ctrl+C to stop
sculta-rig avatar check model.glb --platform quest
sculta-rig avatar export model.glb --out avatar.vrm --tpose --name "My Avatar" --author me
sculta-rig --mcp --root /path/to/mods   # rig_inspect, rig_compare, rig_merge_bones, rig_avatar_check, rig_avatar_export, rig_view, rig_convert

cargo run -p sculta-rig --example demo -- demo-out   # synthetic demo files incl. view.html
```

`merge` and `convert` never overwrite an input file, and refuse to replace an existing output unless `--force` is given.

Game assets (for example Skyrim meshes) stay under their owners' licenses; converting them does not make them yours to upload to VRChat.
