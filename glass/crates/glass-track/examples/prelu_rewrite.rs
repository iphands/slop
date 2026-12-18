//! Write an ONNX model with every PRelu rewritten (Plan 05 T8; [`glass_track::onnx_rewrite`]).
//! `OrtBackend` does the same rewrite at load by default, so this is for inspecting the result
//! (e.g. in Netron) or timing a form: `lm_timing --models <dir> --no-prelu-rewrite`.
//!
//!   cargo run --release -p glass-track --example prelu_rewrite -- \
//!     models/face_landmarks_detector.onnx /tmp/variant/face_landmarks_detector.onnx --form auto

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::Parser;
use glass_track::onnx_rewrite::{PreluForm, rewrite_prelu};

#[derive(Debug, Parser)]
struct Args {
    input: PathBuf,
    output: PathBuf,
    /// `auto` (per node: `Max(x, s·x)` / `Min(x, s·x)` where the slopes allow, else the 4-op
    /// form) or `relu` (`Add(Relu(x), Mul(Min(x, 0), s))` everywhere).
    #[arg(long, default_value = "auto")]
    form: String,
}

fn main() -> Result<()> {
    let a = Args::parse();
    let form = match a.form.as_str() {
        "auto" => PreluForm::Auto,
        "relu" => PreluForm::Relu,
        f => bail!("--form {f}: expected auto | relu"),
    };
    let bytes = std::fs::read(&a.input).with_context(|| format!("read {}", a.input.display()))?;
    let Some((out, n)) = rewrite_prelu(&bytes, form)? else {
        bail!("{}: no PRelu nodes", a.input.display());
    };
    println!(
        "rewrote {} PRelu nodes: {} Max, {} Min, {} Relu form",
        n.total(),
        n.max,
        n.min,
        n.relu
    );
    if let Some(dir) = a.output.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&a.output, out).with_context(|| format!("write {}", a.output.display()))?;
    println!("wrote {}", a.output.display());
    Ok(())
}
