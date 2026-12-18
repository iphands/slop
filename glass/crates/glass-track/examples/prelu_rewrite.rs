//! Rewrite every `PRelu(x, s)` in an ONNX model into ops ORT may run faster (Plan 05 T8(b): PRelu
//! is ~64 % of the landmark model on ORT's CPU EP, T5). Reads and writes the ONNX protobuf through
//! `tract_onnx::pb` (feature `tract`), so no Python is needed.
//!
//!   cargo run --release -p glass-track --features tract --example prelu_rewrite -- \
//!     models/face_landmarks_detector.onnx /tmp/variant/face_landmarks_detector.onnx --form max
//!
//! Forms (all bit-exact: each output element is exactly `x` or `s·x`):
//! - `max`:  `Max(x, Mul(x, s))` — 2 ops; valid only when every slope is ≤ 1 (checked).
//! - `relu`: `Add(Relu(x), Mul(Min(x, 0), s))` — 4 ops; valid for any slope.
//! - `auto`: per node, `Max(x, s·x)` when all its slopes are ≤ 1, `Min(x, s·x)` when all are ≥ 1
//!   (for x < 0, s ≥ 1 gives s·x ≤ x), else the `relu` form.

use std::path::PathBuf;

use anyhow::{Context, Result, bail, ensure};
use clap::Parser;
use prost::Message;
use tract_onnx::pb::{ModelProto, NodeProto, TensorProto, tensor_proto::DataType};

#[derive(Debug, Parser)]
struct Args {
    input: PathBuf,
    output: PathBuf,
    /// `max` or `relu` (see the module docs).
    #[arg(long, default_value = "max")]
    form: String,
}

/// A float initializer's values (`float_data` or little-endian `raw_data`).
fn floats(t: &TensorProto) -> Result<Vec<f32>> {
    ensure!(
        t.data_type == DataType::Float as i32,
        "{}: not float",
        t.name
    );
    if !t.float_data.is_empty() {
        return Ok(t.float_data.clone());
    }
    let (chunks, rest) = t.raw_data.as_chunks::<4>();
    ensure!(rest.is_empty(), "{}: raw_data not f32", t.name);
    Ok(chunks.iter().map(|b| f32::from_le_bytes(*b)).collect())
}

fn node(op: &str, name: String, input: &[&str], output: &str) -> NodeProto {
    NodeProto {
        op_type: op.to_string(),
        name,
        input: input.iter().map(|s| s.to_string()).collect(),
        output: vec![output.to_string()],
        ..Default::default()
    }
}

fn main() -> Result<()> {
    let a = Args::parse();
    let bytes = std::fs::read(&a.input).with_context(|| format!("read {}", a.input.display()))?;
    let mut model = ModelProto::decode(&bytes[..]).context("not an ONNX ModelProto")?;
    let graph = model.graph.as_mut().context("model has no graph")?;

    let (mut lo, mut hi, mut n) = (f32::INFINITY, f32::NEG_INFINITY, 0);
    let mut picked = std::collections::BTreeMap::<&str, usize>::new();
    let mut out = Vec::with_capacity(graph.node.len() * 2);
    let zero = "glass_prelu_zero".to_string();
    for nd in std::mem::take(&mut graph.node) {
        if nd.op_type != "PRelu" {
            out.push(nd);
            continue;
        }
        ensure!(
            nd.input.len() == 2 && nd.output.len() == 1,
            "{}: odd PRelu",
            nd.name
        );
        let (x, s, y) = (
            nd.input[0].as_str(),
            nd.input[1].as_str(),
            nd.output[0].as_str(),
        );
        let slope = graph
            .initializer
            .iter()
            .find(|t| t.name == s)
            .with_context(|| format!("{}: slope {s} is not an initializer", nd.name))?;
        let sv = floats(slope)?;
        let (nlo, nhi) = sv
            .iter()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(l, h), &v| {
                (l.min(v), h.max(v))
            });
        lo = lo.min(nlo);
        hi = hi.max(nhi);
        let p = &nd.name;
        let form = match a.form.as_str() {
            "auto" if nhi <= 1.0 => "max",
            "auto" if nlo >= 1.0 => "min",
            "auto" => "relu",
            f => f,
        };
        *picked.entry(form).or_default() += 1;
        match form {
            "max" | "min" => {
                let t = format!("{y}__xs");
                let op = if form == "max" { "Max" } else { "Min" };
                out.push(node("Mul", format!("{p}__mul"), &[x, s], &t));
                out.push(node(op, format!("{p}__{form}"), &[x, &t], y));
            }
            "relu" => {
                let (r, m, ms) = (
                    format!("{y}__relu"),
                    format!("{y}__min"),
                    format!("{y}__mins"),
                );
                out.push(node("Relu", format!("{p}__relu"), &[x], &r));
                out.push(node("Min", format!("{p}__min"), &[x, &zero], &m));
                out.push(node("Mul", format!("{p}__mul"), &[&m, s], &ms));
                out.push(node("Add", format!("{p}__add"), &[&r, &ms], y));
            }
            f => bail!("--form {f}: expected max | relu | auto"),
        }
        n += 1;
    }
    graph.node = out;
    println!(
        "rewrote {n} PRelu nodes ({}); slopes in [{lo}, {hi}]",
        picked
            .iter()
            .map(|(f, c)| format!("{c} as {f}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    if a.form == "max" {
        ensure!(
            hi <= 1.0,
            "`max` form needs every slope ≤ 1; use --form auto or relu"
        );
    }
    if picked.contains_key("relu") {
        graph.initializer.push(TensorProto {
            name: zero,
            data_type: DataType::Float as i32,
            float_data: vec![0.0],
            ..Default::default()
        });
    }
    if let Some(dir) = a.output.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&a.output, model.encode_to_vec())
        .with_context(|| format!("write {}", a.output.display()))?;
    println!("wrote {}", a.output.display());
    Ok(())
}
