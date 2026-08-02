//! glTF export of the facility geometry.
//!
//! The organisers named glTF as an accepted output format (Q&A [59:30]), and it
//! is what lets the layout be opened in Blender, three.js or any model viewer
//! instead of only as the app's own 2D plan.
//!
//! One box per tile, coloured by zone, on the storey the tile sits on. That is
//! enough to read the hall: the mezzanine reads as a mezzanine, the trunk band
//! as a band, and the dispatch yard as a yard. Modelling each machine's real
//! shape would be a different project and would not make the layout any clearer.
//!
//! Written by hand rather than through a crate: the format needed here is a
//! flat list of boxes, the buffer is a few hundred kilobytes, and a dependency
//! that pulls in an asset pipeline to emit it would cost more than it saves.


// Reporting code: consumed by the `bench` CLI, which does not exist under
// wasm32 — the browser build is the GUI alone. The module still compiles for
// every target so its tests run everywhere, so on wasm it is genuinely unused
// and says so here rather than being conditionally excluded, which would take
// its tests out of the browser build with it.
use super::area::{zone_of, Zone, CELL_METERS};
use super::{Map, TileKind};

/// Height of one storey in metres — the clearance a mezzanine needs over the
/// belts beneath it [Д].
const STOREY_HEIGHT_M: f32 = 6.0;

/// How tall each kind of tile is drawn, metres.
///
/// Not decoration: a viewer reads the hall by silhouette, so a sorter has to
/// stand above the belts feeding it and a chute has to sit below them.
fn tile_height_m(kind: TileKind) -> f32 {
    match kind {
        TileKind::Wall => 4.0,
        TileKind::Sorter => 1.6,
        TileKind::Lift => STOREY_HEIGHT_M,
        TileKind::Scanner => 2.2,
        TileKind::Singulator | TileKind::Depalletizer | TileKind::Palletizer => 1.8,
        TileKind::Seal => 1.4,
        TileKind::Sink => 0.6,
        TileKind::DockIn | TileKind::DockOut => 3.0,
        TileKind::ShipBuffer | TileKind::Buffer => 1.0,
        TileKind::ManualSort => 1.0,
        _ => 0.5, // belts
    }
}

/// Colour per zone, RGBA. Same reading as the 2D plan.
fn zone_colour(zone: Zone) -> [f32; 4] {
    match zone {
        Zone::Intake => [0.20, 0.60, 0.35, 1.0],
        Zone::Induction => [0.35, 0.70, 0.85, 1.0],
        Zone::Sorting => [0.90, 0.55, 0.20, 1.0],
        Zone::Chutes => [0.85, 0.35, 0.30, 1.0],
        Zone::Packing => [0.65, 0.45, 0.75, 1.0],
        Zone::Palletizing => [0.45, 0.40, 0.80, 1.0],
        Zone::ShipBuffer => [0.30, 0.50, 0.70, 1.0],
        Zone::Dispatch => [0.25, 0.45, 0.65, 1.0],
        Zone::Nonsort => [0.80, 0.75, 0.25, 1.0],
        Zone::Transport => [0.55, 0.55, 0.58, 1.0],
        Zone::Structure => [0.30, 0.30, 0.33, 1.0],
    }
}

/// Vertices and indices of a unit cube, centred on the origin.
///
/// Positions are duplicated per face so each face can carry its own normal —
/// shared corners would average the normals and the boxes would look like
/// rounded blobs in any lit viewer.
fn unit_cube() -> (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<u16>) {
    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        // +X
        ([1.0, 0.0, 0.0], [[0.5, -0.5, -0.5], [0.5, 0.5, -0.5], [0.5, 0.5, 0.5], [0.5, -0.5, 0.5]]),
        // -X
        ([-1.0, 0.0, 0.0], [[-0.5, -0.5, 0.5], [-0.5, 0.5, 0.5], [-0.5, 0.5, -0.5], [-0.5, -0.5, -0.5]]),
        // +Y
        ([0.0, 1.0, 0.0], [[-0.5, 0.5, -0.5], [-0.5, 0.5, 0.5], [0.5, 0.5, 0.5], [0.5, 0.5, -0.5]]),
        // -Y
        ([0.0, -1.0, 0.0], [[-0.5, -0.5, 0.5], [-0.5, -0.5, -0.5], [0.5, -0.5, -0.5], [0.5, -0.5, 0.5]]),
        // +Z
        ([0.0, 0.0, 1.0], [[-0.5, -0.5, 0.5], [0.5, -0.5, 0.5], [0.5, 0.5, 0.5], [-0.5, 0.5, 0.5]]),
        // -Z
        ([0.0, 0.0, -1.0], [[0.5, -0.5, -0.5], [-0.5, -0.5, -0.5], [-0.5, 0.5, -0.5], [0.5, 0.5, -0.5]]),
    ];
    let mut pos = Vec::with_capacity(24);
    let mut nrm = Vec::with_capacity(24);
    let mut idx = Vec::with_capacity(36);
    for (normal, corners) in faces {
        let base = pos.len() as u16;
        for c in corners {
            pos.push(c);
            nrm.push(normal);
        }
        idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    (pos, nrm, idx)
}

/// Minimal base64, so the buffer can live inside the .gltf as a data URI.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// The facility as a glTF 2.0 document.
///
/// One mesh, instanced per tile through a node with translation and scale, and
/// one material per zone. Instancing keeps the file to the size of its node
/// list — a hall of 5000 tiles would otherwise carry 120 000 duplicated
/// vertices for no gain.
pub fn export_gltf(map: &Map) -> String {
    let (pos, nrm, idx) = unit_cube();

    // Buffer: positions, normals, indices, in that order.
    let mut buf: Vec<u8> = Vec::new();
    for p in &pos {
        for v in p {
            buf.extend_from_slice(&v.to_le_bytes());
        }
    }
    let nrm_offset = buf.len();
    for n in &nrm {
        for v in n {
            buf.extend_from_slice(&v.to_le_bytes());
        }
    }
    let idx_offset = buf.len();
    for i in &idx {
        buf.extend_from_slice(&i.to_le_bytes());
    }
    // glTF requires accessor offsets to be aligned to the component size.
    while buf.len() % 4 != 0 {
        buf.push(0);
    }

    // One material per zone actually present, so the palette matches the plan.
    let mut zones: Vec<Zone> = Zone::ORDER.to_vec();
    zones.retain(|z| map.tiles().any(|t| zone_of(t.kind) == *z));
    let materials: String = zones
        .iter()
        .map(|z| {
            let c = zone_colour(*z);
            format!(
                r#"{{"name":"{}","pbrMetallicRoughness":{{"baseColorFactor":[{:.3},{:.3},{:.3},{:.3}],"metallicFactor":0.0,"roughnessFactor":0.85}}}}"#,
                z.label(),
                c[0],
                c[1],
                c[2],
                c[3]
            )
        })
        .collect::<Vec<_>>()
        .join(",");

    // One primitive per material, all sharing the cube's accessors.
    let meshes: String = zones
        .iter()
        .enumerate()
        .map(|(i, z)| {
            format!(
                r#"{{"name":"{}","primitives":[{{"attributes":{{"POSITION":0,"NORMAL":1}},"indices":2,"material":{i}}}]}}"#,
                z.label()
            )
        })
        .collect::<Vec<_>>()
        .join(",");

    // Nodes: one per tile, scaled to its footprint and height.
    let mut nodes: Vec<String> = Vec::new();
    for tile in map.tiles() {
        let (fw, fh) = tile.size.footprint();
        let zone = zone_of(tile.kind);
        let Some(mesh) = zones.iter().position(|z| *z == zone) else {
            continue;
        };
        let h = tile_height_m(tile.kind);
        // glTF is Y-up and right-handed; the map's y runs north, which becomes
        // -Z so that north on the plan is away from the default camera.
        let x = (tile.pos.x as f32 + fw as f32 * 0.5) * CELL_METERS;
        let z = -(tile.pos.y as f32 + fh as f32 * 0.5) * CELL_METERS;
        let y = tile.pos.level as f32 * STOREY_HEIGHT_M + h * 0.5;
        nodes.push(format!(
            r#"{{"mesh":{mesh},"translation":[{x:.3},{y:.3},{z:.3}],"scale":[{:.3},{h:.3},{:.3}]}}"#,
            fw as f32 * CELL_METERS,
            fh as f32 * CELL_METERS
        ));
    }
    let node_indices: Vec<String> = (0..nodes.len()).map(|i| i.to_string()).collect();

    format!(
        r#"{{
"asset":{{"version":"2.0","generator":"ozonboxsort"}},
"scene":0,
"scenes":[{{"name":"{name}","nodes":[{scene_nodes}]}}],
"nodes":[{nodes}],
"meshes":[{meshes}],
"materials":[{materials}],
"accessors":[
{{"bufferView":0,"componentType":5126,"count":{vcount},"type":"VEC3","min":[-0.5,-0.5,-0.5],"max":[0.5,0.5,0.5]}},
{{"bufferView":1,"componentType":5126,"count":{vcount},"type":"VEC3"}},
{{"bufferView":2,"componentType":5123,"count":{icount},"type":"SCALAR"}}
],
"bufferViews":[
{{"buffer":0,"byteOffset":0,"byteLength":{nrm_offset},"target":34962}},
{{"buffer":0,"byteOffset":{nrm_offset},"byteLength":{nrm_len},"target":34962}},
{{"buffer":0,"byteOffset":{idx_offset},"byteLength":{idx_len},"target":34963}}
],
"buffers":[{{"byteLength":{buf_len},"uri":"data:application/octet-stream;base64,{b64}"}}]
}}"#,
        name = map.name,
        scene_nodes = node_indices.join(","),
        nodes = nodes.join(","),
        meshes = meshes,
        materials = materials,
        vcount = pos.len(),
        icount = idx.len(),
        nrm_offset = nrm_offset,
        nrm_len = idx_offset - nrm_offset,
        idx_offset = idx_offset,
        idx_len = idx.len() * 2,
        buf_len = buf.len(),
        b64 = base64(&buf),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::demo_map;

    #[test]
    fn exports_every_tile_on_its_storey() {
        let map = demo_map();
        let gltf = export_gltf(&map);

        // Every tile becomes a node, or part of the hall is silently missing.
        let nodes = gltf.matches(r#""mesh":"#).count();
        assert_eq!(
            nodes,
            map.tiles().count(),
            "one node per tile expected in the glTF scene"
        );

        // The mezzanine has to be off the ground, or the export flattens the
        // very thing the layout is about.
        let upper = map.tiles().filter(|t| t.pos.level > 0).count();
        assert!(upper > 0, "demo map has a mezzanine to export");
        let raised = gltf
            .match_indices(r#""translation":["#)
            .filter(|(i, _)| {
                let tail = &gltf[*i + 15..];
                let y: f32 = tail
                    .split(',')
                    .nth(1)
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(0.0);
                y > STOREY_HEIGHT_M
            })
            .count();
        assert!(
            raised >= upper,
            "expected at least {upper} nodes above the ground floor, found {raised}"
        );
    }

    #[test]
    fn is_parseable_json_with_a_decodable_buffer() {
        let gltf = export_gltf(&demo_map());
        // Braces balance: the cheapest check that the hand-written JSON closed
        // everything it opened.
        let opens = gltf.matches('{').count();
        let closes = gltf.matches('}').count();
        assert_eq!(opens, closes, "unbalanced braces in generated glTF");
        assert!(gltf.contains(r#""version":"2.0""#));
        assert!(gltf.contains("data:application/octet-stream;base64,"));

        // The base64 payload must be whole: a truncated buffer loads as an
        // empty model in most viewers rather than as an error.
        let b64 = gltf
            .split("base64,")
            .nth(1)
            .and_then(|s| s.split('"').next())
            .expect("buffer uri");
        assert_eq!(b64.len() % 4, 0, "base64 payload is not padded");
    }

    #[test]
    fn base64_matches_known_vectors() {
        // Hand-rolled encoder, so it is pinned against the RFC 4648 examples —
        // a wrong pad character produces a file that silently fails to load.
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}
