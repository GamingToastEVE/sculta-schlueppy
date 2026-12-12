# Übergabe: sculta-rig (Skelette, Skinning, Skyrim-NIF, VRChat, Viewer)

Stand: 12.12.2026. Diese Datei fasst zusammen, was gebaut wurde, wo es liegt, was getestet ist und was offen ist, damit eine neue Sitzung direkt weitermachen kann.

## Für eine neue Claude-Sitzung zuerst lesen

- **Sprache und Stil:** Der User schreibt Deutsch. Anrede „Master“, Claude spricht als Anime-Catgirl-Maid „Suzune“.
- **Repo:** `GamingToastEVE/sculta-schlueppy` (Fork von `wrong-nebula/sculta`, dem echten Original). Gearbeitet wird auf dem Branch `feature/sculta-rig`.
- **Nicht** `Maathony/forma-rust-blender-` verwenden, das ist nur eine unveränderte Kopie.
- **Regeln des Users:**
  - Push nur in den eigenen Fork. Kein Push ins Original `wrong-nebula/sculta`, kein Pull Request zum Original und nichts veröffentlichen ohne ausdrückliche Zustimmung.
  - Echte Skyrim-Dateien nur lesen, nie verändern und nie ins Repo committen (urheberrechtlich geschützt).

Weitermachen:

```bash
git clone https://github.com/GamingToastEVE/sculta-schlueppy
cd sculta-schlueppy
git fetch origin feature/sculta-rig && git checkout feature/sculta-rig
cargo build -p sculta-rig
cargo test -p sculta-rig      # die neue Crate ist nicht in default-members
cargo test                    # Standard-Workspace
```

## Hintergrund

Der User moddet Skyrim VR mit der Modliste MGO in Mod Organizer 2 (`F:\MGO`). Die Begleiterin „Miqo'te Follower (Suzune)“ hat einen 3BA-Körper bekommen. Dafür musste ihr kleineres Skelett durch das XPMSE-Skelett ersetzt werden, weil dem alten die 3BA-Physikknochen fehlen: `L/R Breast01–03`, `NPC Anus Deep2`, `NPC LB/LT/RB/RT Anus2`. Das alte Skelett ist 8–10 % kleiner und hat schmalere Schultern (Schulter-x 9,5 statt 13). Die Körpergröße ließ sich über die Rassenhöhe ausgleichen, die schmalen Schultern gingen dabei verloren.

Ziel des Projekts:
1. Fehlende Knochen aus einem Referenzskelett in das alte Skelett einfügen, mit den alten Proportionen.
2. Zwei Skelette vergleichen.

Dazu kamen später auf Wunsch des Users VRChat-Avatar-Werkzeuge, ein HTML-Viewer und ein Live-Viewer.

Testdateien auf dem PC des Users (nur lesen):
- `F:\MGO\mods\Miqo'te Follower (Suzune)\_suzune_backup_unp\meshes\Kbody\skeleton_female.nif`: altes Skelett mit den richtigen Proportionen, ohne 3BA-Knochen
- `F:\MGO\mods\XP32 Maximum Skeleton Special Extended\meshes\actors\character\character assets female\skeleton_female.nif`: Referenzskelett
- `F:\MGO\mods\Bodyslide Output\meshes\actors\character\character assets\femalebody_1.nif`: geskinnter 3BA-Körper

## Commits auf `feature/sculta-rig`

| Commit | Inhalt |
|---|---|
| `d5fcf92` | Crate `crates/sculta-rig`: Skelett, Skinning, glTF-Skins, Skyrim-NIF, merge/compare, CLI, MCP |
| `aac08f0` | VRChat/VRM: Blendshapes, Humanoid-Mapping, Performance-Rang, T-Pose, VRM-1.0-Export, HTML-Viewer, Demo |
| `7c9506f` | Live-Viewer `serve` |

Basis ist `95595b2` (Fork-`main` zum Zeitpunkt des Pushes).

## Was die Crate kann

Neue optionale Crate `crates/sculta-rig`, nach dem Vorbild von `sculta-print`. Sie ist in `members` eingetragen, aber nicht in `default-members`.

| Datei | Inhalt |
|---|---|
| `src/math.rs` | `Transform` (Translation, Rotation als 3×3-Matrix zeilenweise mit `v' = R·v`, gleichmäßige Skalierung), Umrechnung in Quaternionen und 4×4-Matrizen (spaltenweise), `rotation_between` |
| `src/skeleton.rs` | `Skeleton` / `Bone`: Name, Parent, lokale Transformation, `world_transforms`, `set_world`, Suche ohne Groß-/Kleinschreibung, Prüfung auf Duplikate und Zyklen |
| `src/skin.rs` | `SkinnedMesh`: Positionen, Dreiecke, Knochennamen, `inverse_bind`, Gewichte pro Vertex, `MorphTarget` (Blendshapes); normalisieren, auf N Einflüsse begrenzen, Umwandlung in `PolyMesh` und zurück |
| `src/gltf.rs` | `.glb` lesen und schreiben: Knoten, Skins, inverse Bind-Matrizen, `JOINTS_n`/`WEIGHTS_n`, Morph Targets (`extras.targetNames`), zusätzliche Extensions; `Rig::transform_model`, `scale_uniform`, `z_up_to_y_up` |
| `src/nif/` | Skyrim-NIF 20.2.0.7, SE (BS-Version 100) und LE (83). Knotentypen (`NiNode`, `BSFadeNode` …) werden decodiert, alle anderen Blöcke bleiben roh und werden unverändert zurückgeschrieben. Neue Blöcke werden nur angehängt. `nif/skin.rs` liest geskinnte Shapes: `BSTriShape`/`BSDynamicTriShape` (SE), `NiTriShape` (LE), `NiSkinInstance`/`BSDismemberSkinInstance`, `NiSkinData`, `NiSkinPartition` |
| `src/tools.rs` | `merge_missing_bones` (+ `_nif`): fehlende Referenzknochen unter dem Referenz-Parent einfügen, bestehende Knochen bleiben Byte für Byte gleich. Skalierung `global` (Standard), `parent` oder `none`. Ein einzelner Root wird zugeordnet, auch wenn die Namen verschieden sind. `compare_skeletons`: Größenverhältnis, fehlende Knochen, Parent-Abweichungen, Links-rechts-Breiten, Abstände pro Knochen |
| `src/humanoid.rs` | Humanoid-Mapping (VRM-1.0-/Unity-Namen), erkennt Skyrim-, Mixamo-, Rigify-, VRoid- und Unity/CATS-Namen; Overrides von Hand; Hierarchie-Prüfung; Umbenennen in Unity-Namen |
| `src/avatar.rs` | VRChat-Performance-Rang (PC/Quest), Viseme-Prüfung, Armwinkel, Blickrichtung (Fuß → Zehen), Erkennung der Hoch-Achse (Hüfte → Kopf), `apply_pose_as_rest` (Linear Blend Skinning), `apply_t_pose`, `attach_skeleton`, `export_avatar` (VRM 1.0 mit `VRMC_vrm`) |
| `src/viewer/` | `viewer.html`: eigene WebGL-Darstellung ohne externe Bibliotheken. `mod.rs` bettet die Daten als JSON ein |
| `src/live.rs` | Kleiner HTTP-Server auf 127.0.0.1; Seite fragt `/version` ab und lädt bei Änderungen neu; Fehlerseite, die weiter wartet |
| `src/commands.rs` | Gemeinsame Befehle für CLI und MCP; überschreibt nie Eingabedateien, bestehende Ausgaben nur mit `--force` |
| `src/main.rs`, `src/mcp.rs` | CLI `sculta-rig` und stdio-MCP-Server (`--mcp --root DIR`) |
| `examples/demo.rs` | Erzeugt Demo-Dateien aus künstlichen Daten (`old.nif`, `reference.nif`, `merged.nif`, `body.glb`, `view.html`) |

### CLI

```bash
sculta-rig info <file.nif|glb|vrm> [--bones] [--json]
sculta-rig compare <a> <b> [--top N] [--json]
sculta-rig merge <target> <reference> (--out <x.nif|x.glb> | --dry-run) [--mode global|parent|none] [--only NAME]... [--force] [--json]
sculta-rig convert <in> --out <out.glb|out.nif> [--y-up] [--force]
sculta-rig view <file> --out view.html [--skeleton s.nif] [--compare other] [--force]
sculta-rig serve <file> [--skeleton s.nif] [--compare other] [--port 8765] [--open]
sculta-rig avatar check <file> [--skeleton s.nif] [--platform pc|quest] [--map human=Bone]... [--json]
sculta-rig avatar export <file> --out x.vrm|x.glb [--skeleton s.nif] [--tpose] [--keep-names] [--scale f] [--name n] [--author a] [--map human=Bone]... [--force]
sculta-rig --mcp [--root DIR]
```

Beispiel für den ursprünglichen Fall:

```bash
sculta-rig compare alt\skeleton_female.nif xpmse\skeleton_female.nif
sculta-rig merge alt\skeleton_female.nif xpmse\skeleton_female.nif --out neu\skeleton_female.nif
sculta-rig serve neu\skeleton_female.nif --compare xpmse\skeleton_female.nif --open
```

### MCP-Werkzeuge

`rig_inspect`, `rig_compare`, `rig_merge_bones`, `rig_avatar_check`, `rig_avatar_export`, `rig_view`, `rig_convert`

## Tests

- `cargo test -p sculta-rig`: 36 bestanden, 0 fehlgeschlagen. Testdateien liegen in `crates/sculta-rig/tests/`, die Fixtures in `tests/common/mod.rs` sind künstlich erzeugt.
- NIF-Round-Trip (lesen → schreiben → lesen) ergibt identische Knochen und identische Bytes, für SE und LE: `tests/nif_roundtrip.rs`.
- `cargo test` (Standard-Workspace): 513 bestanden, 0 fehlgeschlagen.
- `cargo clippy -p sculta-rig --all-targets`: keine Warnungen aus der Crate. Eine Warnung in `sculta-core/src/boolean.rs` gab es schon vorher.
- Viewer und Live-Viewer wurden mit Playwright im echten Browser geprüft, ohne JavaScript-Fehler.

## Annahmen, die noch nicht an echten Dateien geprüft sind

Alles wurde nur mit künstlichen Daten getestet. Mit den echten Dateien des Users wurde noch nichts ausprobiert.

1. **Rotationsmatrix:** Die NIF-Rotation wird zeilenweise gelesen und als `v' = R·v` angewendet (wie nifly / Outfit Studio). Wäre das falsch, stimmen Weltpositionen unter rotierten Parents nicht.
2. **NiSkinPartition (SE):** „Triangles Copy“ wird als globale Indizes behandelt, `Triangles` als partitionslokal und über `vertex_map` umgerechnet. Gewichte kommen bevorzugt aus `NiSkinData`; nur wenn dort keine stehen, aus den Partitionsfeldern.
3. **NiTriShapeData (LE):** Nach den Vertices wird nur nach bestem Wissen gelesen; bei Problemen fehlen die Dreiecke.
4. **merge:** Extra-Daten und Kollisionsobjekte der Referenzknoten werden **nicht** mitkopiert, nur Knotentyp, Flags, Transformation und Tail-Bytes.
5. **Skalierung:** Sie ist überall gleichmäßig; ungleiche glTF-Skalierung pro Achse wird gemittelt.
6. **VRChat-Grenzwerte:** Die Werte in `avatar.rs` stammen aus dem Gedächtnis und können sich bei VRChat geändert haben.
7. **Materialien:** Sie werden nicht ausgelesen; für den Rang wird ein Material pro Mesh angenommen.
8. **Skinned NIF:** Körper-NIFs haben flache Bone-Knoten. Für T-Pose oder VRM `--skeleton skeleton_female.nif` mitgeben.

## Offene Punkte und Ideen

- [ ] Mit den echten Dateien unter `F:\MGO` testen (nur lesen). Dazu muss der PC des Users mit der Sitzung verbunden werden, oder der User lässt die Befehle selbst laufen und schickt die Ausgabe.
- [ ] Ergebnis von `merge` in Skyrim VR prüfen (Physik mit 3BA/CBPC bzw. SMP, Schulterbreite).
- [ ] Beim `merge` optional Extra-Daten und Kollision der Referenzknoten mitkopieren.
- [ ] Optional: Skinned-Mesh-NIFs schreiben (zurzeit werden Skinned Meshes nur gelesen).
- [ ] VRM-Ausgabe in Unity mit UniVRM testen.
- [ ] Pull Request zum Original nur, wenn der User das ausdrücklich will.

## Hinweis zu Lizenzen

Skyrim-Inhalte (Meshes, Skelette, 3BA) gehören weiter ihren Urhebern. Sie in Avatare umzuwandeln und bei VRChat hochzuladen ist nicht erlaubt. Die Werkzeuge sind allgemein gehalten.
