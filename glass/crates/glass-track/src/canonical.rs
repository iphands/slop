//! MediaPipe's canonical face model (`canonical_face_model.obj`, 468 vertices, centimetres) and
//! the weighted stable-landmark subset the pose solver fits.
//!
//! Canonical axes (checked 2026-12-17 on the fetched file): +x = the person's **left** (outer eye
//! corner 33, the person's right eye, is at x −4.45), +y up (chin 152 at y −9.4), +z out of the
//! face (nose tip 1 at z 7.48). Vertex i corresponds to face-mesh landmark i.

use std::path::Path;

use anyhow::{Context, Result, ensure};

/// Vertices in the canonical model.
pub const NUM_VERTICES: usize = 468;

/// MediaPipe's `procrustes_landmark_basis` — (landmark id, weight) — from
/// `mediapipe/modules/face_geometry/data/geometry_pipeline_metadata_landmarks.pbtxt` (fetched
/// 2026-12-17, sha256 55ca7c4c…866e359d). 33 stable points (eyes, nose, cheekbones, forehead; no
/// lips, no jaw), symmetric pairs with equal weights. Used as least-squares weights.
pub const STABLE: [(usize, f64); 33] = [
    (4, 0.070909939706326),
    (6, 0.032100144773722),
    (10, 0.008446550928056),
    (33, 0.058724168688059),
    (54, 0.007667080033571),
    (67, 0.009078059345484),
    (117, 0.009791937656701),
    (119, 0.014565368182957),
    (121, 0.018591361120343),
    (127, 0.005197994410992),
    (129, 0.120625205338001),
    (132, 0.005560018587857),
    (133, 0.05328618362546),
    (136, 0.066890455782413),
    (143, 0.014816547743976),
    (147, 0.014262833632529),
    (198, 0.025462191551924),
    (205, 0.047252278774977),
    (263, 0.058724168688059),
    (284, 0.007667080033571),
    (297, 0.009078059345484),
    (346, 0.009791937656701),
    (348, 0.014565368182957),
    (350, 0.018591361120343),
    (356, 0.005197994410992),
    (358, 0.120625205338001),
    (361, 0.005560018587857),
    (362, 0.05328618362546),
    (365, 0.066890455782413),
    (372, 0.014816547743976),
    (376, 0.014262833632529),
    (420, 0.025462191551924),
    (425, 0.047252278774977),
];

/// The canonical face, in metres.
#[derive(Debug, Clone)]
pub struct Canonical {
    pub vertices: Vec<[f64; 3]>,
}

impl Canonical {
    /// Parse the `v x y z` lines of an OBJ file (centimetres → metres).
    pub fn parse(obj: &str) -> Result<Self> {
        let mut vertices = Vec::with_capacity(NUM_VERTICES);
        for (n, line) in obj.lines().enumerate() {
            let Some(rest) = line.strip_prefix("v ") else {
                continue;
            };
            let mut it = rest.split_whitespace().map(str::parse::<f64>);
            let mut c = [0.0; 3];
            for v in &mut c {
                *v = it
                    .next()
                    .with_context(|| format!("line {}: too few coordinates", n + 1))?
                    .with_context(|| format!("line {}: bad number", n + 1))?
                    / 100.0;
            }
            vertices.push(c);
        }
        ensure!(
            vertices.len() == NUM_VERTICES,
            "{} vertices, expected {NUM_VERTICES}",
            vertices.len()
        );
        Ok(Self { vertices })
    }

    pub fn load(path: &Path) -> Result<Self> {
        let s =
            std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
        Self::parse(&s).with_context(|| format!("parse {}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_obj_vertices_in_metres() {
        let mut obj = String::from("# comment\nvt 0.5 0.5\n");
        for i in 0..NUM_VERTICES {
            obj += &format!("v {i}.0 -2.5 100\n");
        }
        obj += "f 1/1 2/2 3/3\n";
        let c = Canonical::parse(&obj).unwrap();
        assert_eq!(c.vertices.len(), NUM_VERTICES);
        assert_eq!(c.vertices[3], [0.03, -0.025, 1.0]);
        assert!(Canonical::parse("v 1 2 3\n").is_err());
        assert!(Canonical::parse(&obj.replace("v 7.0 -2.5 100", "v 7.0 x 100")).is_err());
    }

    #[test]
    fn stable_basis_is_symmetric_and_in_range() {
        assert!(STABLE.iter().all(|&(i, w)| i < NUM_VERTICES && w > 0.0));
        assert!(STABLE.windows(2).all(|p| p[0].0 < p[1].0));
        // Weights come in equal left/right pairs (MediaPipe's symmetric basis), plus 3 midline points.
        let mut ws: Vec<u64> = STABLE.iter().map(|s| s.1.to_bits()).collect();
        ws.sort();
        ws.dedup();
        assert_eq!(ws.len(), 3 + 15);
    }
}
