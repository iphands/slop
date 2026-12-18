//! Load-time ONNX rewrite (Plan 05 T8/T9): every `PRelu(x, s)` in the main graph becomes plain
//! element-wise ops, which ORT 1.31's CPU EP runs about twice as fast on the landmark model. The
//! result is exact: each output element is still `x` or `s·x`.
//!
//! Works on the protobuf wire format directly. Every field it does not rewrite is copied byte for
//! byte, so nothing the model carries is lost and no protobuf crate is needed. Field numbers are
//! from `onnx.proto`: ModelProto.graph = 7; GraphProto.node = 1, .initializer = 5;
//! NodeProto.input = 1, .output = 2, .name = 3, .op_type = 4, .domain = 7; TensorProto.data_type
//! = 2, .float_data = 4, .name = 8, .raw_data = 9, .data_location = 14.
//!
//! Subgraphs (`If`/`Loop` bodies) are not visited.

use std::collections::HashMap;

use anyhow::{Context, Result, bail, ensure};

/// Which replacement to emit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreluForm {
    /// Per node: `Max(x, s·x)` when every slope is ≤ 1, `Min(x, s·x)` when every slope is ≥ 1
    /// (for x < 0, s ≥ 1 gives s·x ≤ x), otherwise the [`PreluForm::Relu`] form. Slopes that are
    /// not a float initializer get the `Relu` form.
    Auto,
    /// `Add(Relu(x), Mul(Min(x, 0), s))` for every node: valid for any slope.
    Relu,
}

/// How many PRelu nodes became each form.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Rewritten {
    pub max: usize,
    pub min: usize,
    pub relu: usize,
}

impl Rewritten {
    pub fn total(&self) -> usize {
        self.max + self.min + self.relu
    }
}

const VARINT: u8 = 0;
const I64: u8 = 1;
const LEN: u8 = 2;
const I32: u8 = 5;
const FLOAT: u64 = 1; // TensorProto.DataType.FLOAT
const EXTERNAL: u64 = 1; // TensorProto.DataLocation.EXTERNAL
const ZERO: &[u8] = b"glass_prelu_zero";

struct Field<'a> {
    num: u64,
    wt: u8,
    /// The whole field, tag included.
    raw: &'a [u8],
    /// LEN: the payload. Otherwise the value's bytes (a varint's encoding, or 4/8 fixed bytes).
    body: &'a [u8],
}

fn varint(b: &[u8], i: &mut usize) -> Result<u64> {
    let mut v = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *b.get(*i).context("truncated varint")?;
        *i += 1;
        v |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(v);
        }
    }
    bail!("varint longer than 10 bytes")
}

fn fields(b: &[u8]) -> Result<Vec<Field<'_>>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let start = i;
        let tag = varint(b, &mut i)?;
        let (num, wt) = (tag >> 3, (tag & 7) as u8);
        let body = match wt {
            VARINT => {
                let s = i;
                varint(b, &mut i)?;
                s
            }
            I64 => {
                i += 8;
                i - 8
            }
            I32 => {
                i += 4;
                i - 4
            }
            LEN => {
                let n = usize::try_from(varint(b, &mut i)?)?;
                i = i.checked_add(n).context("field length overflows")?;
                i - n
            }
            w => bail!("unsupported protobuf wire type {w} (field {num})"),
        };
        ensure!(i <= b.len(), "truncated protobuf field {num}");
        out.push(Field {
            num,
            wt,
            raw: &b[start..i],
            body: &b[body..i],
        });
    }
    Ok(out)
}

fn field_varint(f: &Field) -> Result<u64> {
    varint(f.body, &mut 0)
}

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn put_len(out: &mut Vec<u8>, num: u64, body: &[u8]) {
    put_varint(out, num << 3 | u64::from(LEN));
    put_varint(out, body.len() as u64);
    out.extend_from_slice(body);
}

/// An encoded NodeProto.
fn node(op: &str, inputs: &[&[u8]], output: &[u8]) -> Vec<u8> {
    let mut n = Vec::new();
    for i in inputs {
        put_len(&mut n, 1, i);
    }
    put_len(&mut n, 2, output);
    put_len(&mut n, 3, &[output, b"/glass_", op.as_bytes()].concat());
    put_len(&mut n, 4, op.as_bytes());
    n
}

/// A PRelu node's (x, s, y), or None for any other node.
fn prelu(body: &[u8]) -> Result<Option<[&[u8]; 3]>> {
    let (mut ins, mut outs, mut op, mut domain) = (Vec::new(), Vec::new(), &[][..], &[][..]);
    for f in fields(body)? {
        match (f.num, f.wt) {
            (1, LEN) => ins.push(f.body),
            (2, LEN) => outs.push(f.body),
            (4, LEN) => op = f.body,
            (7, LEN) => domain = f.body,
            _ => {}
        }
    }
    if op != b"PRelu" || !(domain.is_empty() || domain == b"ai.onnx") {
        return Ok(None);
    }
    ensure!(
        ins.len() == 2 && outs.len() == 1,
        "PRelu with {} inputs, {} outputs",
        ins.len(),
        outs.len()
    );
    Ok(Some([ins[0], ins[1], outs[0]]))
}

/// A float initializer's (name, min, max); None for other types. Errors on external data, which
/// an in-memory load could not resolve.
fn slope_range(body: &[u8]) -> Result<Option<(&[u8], f32, f32)>> {
    let (mut name, mut dtype, mut vals) = (&[][..], 0, Vec::new());
    for f in fields(body)? {
        match (f.num, f.wt) {
            (2, VARINT) => dtype = field_varint(&f)?,
            (8, LEN) => name = f.body,
            (4, LEN) | (9, LEN) => vals.extend(
                f.body
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|b| f32::from_le_bytes(*b)),
            ),
            (4, I32) => vals.push(f32::from_le_bytes(f.body.try_into()?)),
            (14, VARINT) if field_varint(&f)? == EXTERNAL => {
                bail!(
                    "initializer {} uses external data",
                    String::from_utf8_lossy(name)
                )
            }
            _ => {}
        }
    }
    if dtype != FLOAT || vals.is_empty() {
        return Ok(None);
    }
    let (lo, hi) = vals
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(l, h), &v| {
            (l.min(v), h.max(v))
        });
    Ok(Some((name, lo, hi)))
}

/// Rewrite every PRelu in `model` (ONNX ModelProto bytes). `Ok(None)` when there is none, so the
/// caller can load the file as it is.
pub fn rewrite_prelu(model: &[u8], form: PreluForm) -> Result<Option<(Vec<u8>, Rewritten)>> {
    let top = fields(model).context("not an ONNX model")?;
    let graphs: Vec<&Field> = top.iter().filter(|f| f.num == 7).collect();
    ensure!(
        graphs.len() == 1 && graphs[0].wt == LEN,
        "expected exactly one graph"
    );
    let graph = fields(graphs[0].body)?;

    // PRelu first: a model without one is left alone, whatever its initializers hold (the
    // detector keeps its weights in an external-data file).
    let mut any = false;
    for f in graph.iter().filter(|f| (f.num, f.wt) == (1, LEN)) {
        any |= prelu(f.body)?.is_some();
    }
    if !any {
        return Ok(None);
    }
    let mut ranges = HashMap::new();
    for f in graph.iter().filter(|f| (f.num, f.wt) == (5, LEN)) {
        if let Some((name, lo, hi)) = slope_range(f.body)? {
            ranges.insert(name, (lo, hi));
        }
    }

    let mut done = Rewritten::default();
    let mut g = Vec::with_capacity(graphs[0].body.len() + 4096);
    for f in &graph {
        let Some([x, s, y]) = (if (f.num, f.wt) == (1, LEN) {
            prelu(f.body)?
        } else {
            None
        }) else {
            g.extend_from_slice(f.raw);
            continue;
        };
        let pick = match (form, ranges.get(s)) {
            (PreluForm::Auto, Some(&(_, hi))) if hi <= 1.0 => "Max",
            (PreluForm::Auto, Some(&(lo, _))) if lo >= 1.0 => "Min",
            _ => "Relu",
        };
        let t = |suffix: &str| [y, b"/glass_", suffix.as_bytes()].concat();
        if pick == "Relu" {
            let (r, m, ms) = (t("relu"), t("min"), t("mins"));
            put_len(&mut g, 1, &node("Relu", &[x], &r));
            put_len(&mut g, 1, &node("Min", &[x, ZERO], &m));
            put_len(&mut g, 1, &node("Mul", &[&m, s], &ms));
            put_len(&mut g, 1, &node("Add", &[&r, &ms], y));
            done.relu += 1;
        } else {
            let xs = t("xs");
            put_len(&mut g, 1, &node("Mul", &[x, s], &xs));
            put_len(&mut g, 1, &node(pick, &[x, &xs], y));
            if pick == "Max" {
                done.max += 1;
            } else {
                done.min += 1;
            }
        }
    }
    if done.relu > 0 {
        let mut zero = Vec::new();
        put_varint(&mut zero, 2 << 3 | u64::from(VARINT));
        put_varint(&mut zero, FLOAT);
        put_len(&mut zero, 8, ZERO);
        put_len(&mut zero, 9, &0f32.to_le_bytes());
        put_len(&mut g, 5, &zero);
    }

    let mut out = Vec::with_capacity(model.len() + 4096);
    for f in &top {
        if f.num == 7 {
            put_len(&mut out, 7, &g);
        } else {
            out.extend_from_slice(f.raw);
        }
    }
    Ok(Some((out, done)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tensor(name: &[u8], vals: &[f32]) -> Vec<u8> {
        let mut t = Vec::new();
        put_varint(&mut t, 2 << 3);
        put_varint(&mut t, FLOAT);
        put_len(&mut t, 8, name);
        put_len(
            &mut t,
            9,
            &vals
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect::<Vec<_>>(),
        );
        t
    }

    fn prelu_node(x: &[u8], s: &[u8], y: &[u8]) -> Vec<u8> {
        let mut n = Vec::new();
        put_len(&mut n, 1, x);
        put_len(&mut n, 1, s);
        put_len(&mut n, 2, y);
        put_len(&mut n, 3, b"p");
        put_len(&mut n, 4, b"PRelu");
        n
    }

    /// ir_version + graph(nodes, initializers) + an opset_import blob after it.
    fn model(nodes: &[Vec<u8>], inits: &[Vec<u8>]) -> Vec<u8> {
        let mut g = Vec::new();
        for n in nodes {
            put_len(&mut g, 1, n);
        }
        put_len(&mut g, 2, b"graph-name");
        for t in inits {
            put_len(&mut g, 5, t);
        }
        let mut m = Vec::new();
        put_varint(&mut m, 1 << 3);
        put_varint(&mut m, 8);
        put_len(&mut m, 7, &g);
        put_len(&mut m, 8, b"\x0a\x00\x10\x11");
        m
    }

    fn ops(m: &[u8]) -> Vec<String> {
        let top = fields(m).unwrap();
        let g = top.iter().find(|f| f.num == 7).unwrap();
        fields(g.body)
            .unwrap()
            .iter()
            .filter(|f| f.num == 1)
            .map(|n| {
                let op = fields(n.body)
                    .unwrap()
                    .into_iter()
                    .find(|f| f.num == 4)
                    .unwrap();
                String::from_utf8(op.body.to_vec()).unwrap()
            })
            .collect()
    }

    /// The real landmark model (skips when the gitignored file is missing): the node counts T8
    /// measured, and ORT's landmarks on a real crop equal to within 1e-4 px with and without it.
    #[test]
    fn onnx_rewrite_real_landmark_model_is_exact() {
        use crate::backend::{OrtBackend, OrtOptions};
        use crate::landmarks::{LandmarkModel, Landmarks};
        use crate::pipeline::LANDMARKS_FILE;
        use crate::warp::{Nv12, Roi};
        use std::path::Path;

        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let model = root.join("models").join(LANDMARKS_FILE);
        let frame = root.join("captures/frame_2026-12-17_centre_640x480.nv12");
        if !model.is_file() || !frame.is_file() {
            eprintln!("skipped: needs {} and {}", model.display(), frame.display());
            return;
        }
        let bytes = std::fs::read(&model).unwrap();
        let (_, n) = rewrite_prelu(&bytes, PreluForm::Auto).unwrap().unwrap();
        assert_eq!(
            n,
            Rewritten {
                max: 26,
                min: 0,
                relu: 43
            }
        );

        let data = std::fs::read(&frame).unwrap();
        let f = Nv12::packed(&data, 640, 480).unwrap();
        let roi = Roi {
            cx: 325.3,
            cy: 268.8,
            size: 223.3,
            angle: -0.043,
        };
        let run = |rewrite_prelu| {
            let opts = OrtOptions {
                intra_threads: 4,
                rewrite_prelu,
                ..OrtOptions::default()
            };
            let mut m = LandmarkModel::new(OrtBackend::load(&model, opts).unwrap()).unwrap();
            let mut l = Landmarks::new();
            m.prepare(&f, &roi);
            m.infer(&roi, &mut l).unwrap();
            l
        };
        let (a, b) = (run(false), run(true));
        let max_px = a
            .pts
            .iter()
            .zip(&b.pts)
            .map(|(p, q)| (p[0] - q[0]).abs().max((p[1] - q[1]).abs()))
            .fold(0.0f32, f32::max);
        eprintln!("rewrite vs file: max landmark diff {max_px:.6} px");
        assert!(a.presence > 0.5, "no face in the crop");
        assert!(max_px < 1e-4, "max diff {max_px} px");
        assert!((a.presence - b.presence).abs() < 1e-5);
    }

    #[test]
    fn onnx_rewrite_varint_round_trip() {
        for v in [0, 1, 127, 128, 300, 1 << 35, u64::MAX] {
            let mut b = Vec::new();
            put_varint(&mut b, v);
            assert_eq!(varint(&b, &mut 0).unwrap(), v);
        }
        assert!(varint(&[0x80], &mut 0).is_err());
    }

    #[test]
    fn onnx_rewrite_picks_the_form_per_node() {
        let m = model(
            &[
                prelu_node(b"x", b"lo", b"a"),
                prelu_node(b"a", b"hi", b"b"),
                prelu_node(b"b", b"mixed", b"c"),
                prelu_node(b"c", b"dynamic", b"d"),
            ],
            &[
                tensor(b"lo", &[0.25, 1.0]),
                tensor(b"hi", &[1.0, 3.0]),
                tensor(b"mixed", &[-2.0, 5.0]),
            ],
        );
        let (out, n) = rewrite_prelu(&m, PreluForm::Auto).unwrap().unwrap();
        assert_eq!(
            n,
            Rewritten {
                max: 1,
                min: 1,
                relu: 2
            }
        );
        assert_eq!(
            ops(&out),
            [
                "Mul", "Max", "Mul", "Min", "Relu", "Min", "Mul", "Add", "Relu", "Min", "Mul",
                "Add"
            ]
        );
        // Untouched fields survive byte for byte: ir_version first, opset_import last.
        let (a, b) = (fields(&m).unwrap(), fields(&out).unwrap());
        assert_eq!(a[0].raw, b[0].raw);
        assert_eq!(a[2].raw, b[2].raw);
        // The graph keeps its name and initializers, plus the shared zero.
        let g = fields(b[1].body).unwrap();
        assert!(g.iter().any(|f| f.num == 2 && f.body == b"graph-name"));
        assert_eq!(g.iter().filter(|f| f.num == 5).count(), 4);

        let (_, n) = rewrite_prelu(&m, PreluForm::Relu).unwrap().unwrap();
        assert_eq!(
            n,
            Rewritten {
                max: 0,
                min: 0,
                relu: 4
            }
        );
    }

    #[test]
    fn onnx_rewrite_leaves_models_without_prelu_alone() {
        let mut relu = Vec::new();
        put_len(&mut relu, 1, b"x");
        put_len(&mut relu, 2, b"y");
        put_len(&mut relu, 4, b"Relu");
        assert!(
            rewrite_prelu(&model(&[relu], &[]), PreluForm::Auto)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn onnx_rewrite_refuses_external_data_and_garbage() {
        let mut t = tensor(b"s", &[0.5]);
        put_varint(&mut t, 14 << 3);
        put_varint(&mut t, EXTERNAL);
        let m = model(&[prelu_node(b"x", b"s", b"y")], &[t.clone()]);
        assert!(rewrite_prelu(&m, PreluForm::Auto).is_err());
        // Without a PRelu, external data is no reason to complain (the detector, T9).
        let mut relu = Vec::new();
        put_len(&mut relu, 4, b"Relu");
        assert!(
            rewrite_prelu(&model(&[relu], &[t]), PreluForm::Auto)
                .unwrap()
                .is_none()
        );
        assert!(rewrite_prelu(b"\x3a\x09abc", PreluForm::Auto).is_err()); // truncated graph
        assert!(rewrite_prelu(&[0x0b], PreluForm::Auto).is_err()); // wire type 3 (group)
    }
}
