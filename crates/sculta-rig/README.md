# sculta-rig

Opt-in rigging addon for Sculta (excluded from `default-members`, like `sculta-print`):

- **Skeleton**: bone hierarchy (name, parent, local translation / rotation / uniform scale) with world-space evaluation.
- **Skinning**: `SkinnedMesh` with per-vertex bone weights, inverse bind transforms, normalize / limit influences, conversion to and from `PolyMesh`.
- **glTF**: `.glb` import and export of joints, skins, `inverseBindMatrices`, `JOINTS_n` / `WEIGHTS_n` (optional Z-up → Y-up).
- **Skyrim NIF** (Gamebryo 20.2.0.7): read and write skeleton NIFs for Skyrim SE (BS version 100) and LE (BS version 83); read skinned `BSTriShape` / `BSDynamicTriShape` / `NiTriShape` with `NiSkinInstance` / `BSDismemberSkinInstance`, `NiSkinData` and `NiSkinPartition` (bone names, weights, vertices, triangles). Blocks that are not nodes are kept as raw bytes, so read → write reproduces the file.
- **Tools**: insert bones that a skeleton lacks from a reference skeleton (reference parent and bind transform, existing bones untouched, offsets scaled by `global`, `parent` or `none`), and compare two skeletons (size ratio, missing bones, parent changes, left/right widths such as shoulders, per-bone distances).

```bash
cargo build --release -p sculta-rig

sculta-rig info skeleton_female.nif --bones
sculta-rig compare old/skeleton_female.nif xpmse/skeleton_female.nif
sculta-rig merge old/skeleton_female.nif xpmse/skeleton_female.nif --out merged/skeleton_female.nif
sculta-rig merge old.nif xpmse.nif --dry-run --only "L Breast01" --only "R Breast01"
sculta-rig convert femalebody_1.nif --out body.glb --y-up
sculta-rig --mcp --root /path/to/mods   # tools: rig_inspect, rig_compare, rig_merge_bones, rig_convert
```

`merge` and `convert` never overwrite an input file, and refuse to replace an existing output unless `--force` is given.
