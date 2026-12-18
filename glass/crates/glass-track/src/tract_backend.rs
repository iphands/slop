//! [`Backend`] over `tract-onnx` (pure Rust), behind the `tract` feature (Plan 05 T7). The model's
//! declared input shape is fixed at load, then tract optimises the graph once. With `threads > 1`
//! the matrix multiplies (convolutions) run on a private rayon pool (`tract-linalg`'s
//! `multithread-mm`); everything else stays on the calling thread.
//!
//! One execution state is kept across runs. Per run it copies the input buffer into an owned
//! tensor (tract's `run` takes its inputs by value) and the outputs back into owned buffers, so it
//! allocates every run; fine for a spike.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use tract_onnx::prelude::*;
use tract_onnx::tract_core::internal::DimLike;
use tract_onnx::tract_hir::infer::Factoid;

use crate::backend::{Backend, TensorInfo};

/// A model loaded and optimised by tract.
pub struct TractBackend {
    state: TypedSimpleState,
    input: TensorInfo,
    outputs: Vec<TensorInfo>,
    input_buf: Vec<f32>,
    output_bufs: Vec<Vec<f32>>,
}

impl std::fmt::Debug for TractBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TractBackend")
            .field("input", &self.input)
            .field("outputs", &self.outputs)
            .finish_non_exhaustive()
    }
}

fn concrete(name: &str, fact: &TypedFact) -> Result<TensorInfo> {
    let shape = fact
        .shape
        .as_concrete()
        .with_context(|| format!("{name}: dynamic shape {:?}", fact.shape))?
        .to_vec();
    Ok(TensorInfo {
        name: name.to_string(),
        len: shape.iter().product(),
        shape,
    })
}

impl TractBackend {
    /// Load `path`, fix its input to the declared shape (batch 1), optimise. `threads > 1` sets
    /// tract's process-wide default executor to a `threads`-thread pool.
    pub fn load(path: &Path, threads: usize) -> Result<Self> {
        if threads > 1 {
            tract_linalg::multithread::set_default_executor(
                tract_linalg::multithread::Executor::multithread(threads),
            );
        }
        let model = tract_onnx::onnx()
            .model_for_path(path)
            .with_context(|| format!("tract: loading {}", path.display()))?;
        ensure!(
            model.inputs.len() == 1,
            "{}: expected 1 input",
            path.display()
        );
        let in_fact = model.input_fact(0)?.clone();
        let dims: Vec<usize> = in_fact
            .shape
            .dims()
            .map(|d| d.concretize().and_then(|d| d.to_usize().ok()).unwrap_or(1))
            .collect();
        let model = model
            .with_input_fact(0, f32::fact(&dims).into())?
            .into_optimized()?;
        let input = concrete(&model.node(model.inputs[0].node).name, model.input_fact(0)?)?;
        let outputs = (0..model.outputs.len())
            .map(|i| {
                let o = model.outputs[i];
                concrete(&model.node(o.node).name, model.output_fact(i)?)
            })
            .collect::<Result<Vec<_>>>()?;
        let state = model.into_runnable()?.spawn()?;
        Ok(Self {
            state,
            input_buf: vec![0.0; input.len],
            output_bufs: outputs.iter().map(|o| vec![0.0; o.len]).collect(),
            input,
            outputs,
        })
    }
}

impl Backend for TractBackend {
    fn input_info(&self) -> &TensorInfo {
        &self.input
    }

    fn output_info(&self) -> &[TensorInfo] {
        &self.outputs
    }

    fn input_mut(&mut self) -> &mut [f32] {
        &mut self.input_buf
    }

    fn run(&mut self) -> Result<()> {
        let t = Tensor::from_shape(&self.input.shape, &self.input_buf)?;
        let out = self.state.run(tvec!(t.into()))?;
        for ((info, buf), v) in self
            .outputs
            .iter()
            .zip(&mut self.output_bufs)
            .zip(out.iter())
        {
            let view = v.try_as_plain_ram()?;
            let data = view.as_slice::<f32>()?;
            ensure!(
                data.len() == buf.len(),
                "{}: {} values, expected {}",
                info.name,
                data.len(),
                buf.len()
            );
            buf.copy_from_slice(data);
        }
        Ok(())
    }

    fn output(&self, i: usize) -> &[f32] {
        &self.output_bufs[i]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{OrtBackend, OrtOptions};
    use crate::landmarks::{LandmarkModel, Landmarks};
    use crate::pipeline::LANDMARKS_FILE;
    use crate::warp::{Nv12, Roi};

    /// tract vs ORT on the same real crop (Plan 05 T7): landmarks within 0.5 px in frame pixels.
    /// Skips when the gitignored model or recorded frame is missing.
    #[test]
    fn tract_matches_ort_on_a_real_crop() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let model = root.join("models").join(LANDMARKS_FILE);
        let frame = root.join("captures/frame_2026-12-17_centre_640x480.nv12");
        if !model.is_file() || !frame.is_file() {
            eprintln!("skipped: needs {} and {}", model.display(), frame.display());
            return;
        }
        let data = std::fs::read(&frame).unwrap();
        let f = Nv12::packed(&data, 640, 480).unwrap();
        let roi = Roi {
            cx: 325.3,
            cy: 268.8,
            size: 223.3,
            angle: -0.043,
        };
        let opts = OrtOptions {
            intra_threads: 4,
            ..OrtOptions::default()
        };
        let mut ort = LandmarkModel::new(OrtBackend::load(&model, opts).unwrap()).unwrap();
        let mut tr = LandmarkModel::new(TractBackend::load(&model, 1).unwrap()).unwrap();
        let (mut a, mut b) = (Landmarks::new(), Landmarks::new());
        ort.prepare(&f, &roi);
        ort.infer(&roi, &mut a).unwrap();
        tr.prepare(&f, &roi);
        tr.infer(&roi, &mut b).unwrap();
        let max_px = a
            .pts
            .iter()
            .zip(&b.pts)
            .map(|(p, q)| (p[0] - q[0]).abs().max((p[1] - q[1]).abs()))
            .fold(0.0f32, f32::max);
        eprintln!(
            "tract vs ort: max landmark diff {max_px:.4} px, presence {:.4} vs {:.4}",
            a.presence, b.presence
        );
        assert!(a.presence > 0.5, "ORT found no face in the crop");
        assert!(max_px <= 0.5, "max diff {max_px} px");
        assert!((a.presence - b.presence).abs() < 0.01);
    }
}
