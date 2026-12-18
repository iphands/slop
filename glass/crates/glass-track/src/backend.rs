//! Inference backends. The tracker talks to a [`Backend`]; [`OrtBackend`] runs a model with
//! ONNX Runtime's CPU execution provider (`ort`'s prebuilt binaries: MLAS, NEON on arm64 — there
//! is no prebuilt XNNPACK build for Linux, see `context/ort.md`).
//!
//! A backend owns one f32 input buffer and one f32 buffer per output, all sized at load time from
//! the model's declared shapes, so the caller writes the input in place and reads outputs by index.

use crate::onnx_rewrite::PreluForm;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use anyhow::{Context, Result, bail, ensure};
use ort::environment::Environment;
use ort::session::{Session, builder::GraphOptimizationLevel};
use ort::value::{Shape, TensorRef, ValueType};

/// One model input or output: name, shape (batch included) and element count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TensorInfo {
    pub name: String,
    pub shape: Vec<usize>,
    pub len: usize,
}

/// A loaded model with a single f32 input and one or more f32 outputs.
pub trait Backend {
    fn input_info(&self) -> &TensorInfo;
    fn output_info(&self) -> &[TensorInfo];
    /// The input buffer, written in place before [`Backend::run`].
    fn input_mut(&mut self) -> &mut [f32];
    /// Run the model on the current input; outputs are then readable with [`Backend::output`].
    fn run(&mut self) -> Result<()>;
    fn output(&self, i: usize) -> &[f32];
}

/// Session settings that matter for latency.
#[derive(Debug, Clone, Copy)]
pub struct OrtOptions {
    /// Intra-op threads (the parallelism inside one operator). Explicit, never "all cores".
    pub intra_threads: usize,
    /// Busy-wait intra-op workers between ops (lower latency, burns CPU). ORT's default is on.
    pub spinning: bool,
    /// Pin the `intra_threads − 1` pool workers, one CPU each in ascending order: bit `i` = CPU
    /// `i`. 0 = leave placement to the kernel. Build it with [`crate::sched::pin_plan`].
    pub worker_cpus: u64,
    /// Rewrite each PRelu into plain element-wise ops at load ([`crate::onnx_rewrite`], exact;
    /// Plan 05 T8: the landmark model runs in about half the time). Models without PRelu load
    /// from the file untouched.
    pub rewrite_prelu: bool,
}

/// ORT counts logical processors in `session.intra_op_thread_affinities` from this number
/// (checked on Linux in Plan 05 T12 against each worker's `Cpus_allowed_list`).
pub const ORT_CPU_BASE: usize = 1;

impl Default for OrtOptions {
    fn default() -> Self {
        Self {
            intra_threads: 1,
            spinning: true,
            worker_cpus: 0,
            rewrite_prelu: true,
        }
    }
}

/// [`Backend`] over an `ort` session (CPU EP).
#[derive(Debug)]
pub struct OrtBackend {
    session: Session,
    input: TensorInfo,
    /// The input shape in ort's form: a `SmallVec<[i64; 4]>`, so cloning it per run does not
    /// allocate for rank ≤ 4.
    shape: Shape,
    outputs: Vec<TensorInfo>,
    input_buf: Vec<f32>,
    output_bufs: Vec<Vec<f32>>,
}

/// The process-wide ONNX Runtime environment. ORT allows exactly one per process ("only one
/// environment is allowed per process"), so every backend shares it; it lives until exit.
fn environment() -> Result<Environment> {
    static ENV: OnceLock<Environment> = OnceLock::new();
    static INIT: Mutex<()> = Mutex::new(());
    if let Some(env) = ENV.get() {
        return Ok(env.clone());
    }
    let _guard = INIT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(env) = ENV.get() {
        return Ok(env.clone());
    }
    let env = ort::init()
        .with_name("glass")
        .build()
        .context("creating the ONNX Runtime environment")?;
    Ok(ENV.get_or_init(|| env).clone())
}

fn static_shape(name: &str, t: &ValueType) -> Result<Vec<usize>> {
    let ValueType::Tensor { ty, shape, .. } = t else {
        bail!("{name}: not a tensor ({t:?})");
    };
    ensure!(
        *ty == ort::value::TensorElementType::Float32,
        "{name}: element type {ty:?}, only f32 is supported"
    );
    shape
        .iter()
        .map(|&d| {
            usize::try_from(d)
                .ok()
                .filter(|&d| d > 0)
                .with_context(|| format!("{name}: dynamic dimension in {shape:?}"))
        })
        .collect()
}

fn info(name: &str, t: &ValueType) -> Result<TensorInfo> {
    let shape = static_shape(name, t)?;
    Ok(TensorInfo {
        name: name.to_owned(),
        len: shape.iter().product(),
        shape,
    })
}

impl OrtBackend {
    /// Load `path` (an external-data file such as `x.data` must sit next to it).
    pub fn load(path: &Path, opts: OrtOptions) -> Result<Self> {
        Self::load_profiled(path, opts, None)
    }

    /// [`Self::load`] with ORT's per-node profiler on when `profile` is set: a file-name prefix
    /// (ORT appends a timestamp and `.json`). The file is written by [`Self::end_profiling`].
    pub fn load_profiled(path: &Path, opts: OrtOptions, profile: Option<&Path>) -> Result<Self> {
        ensure!(opts.intra_threads >= 1, "intra_threads must be at least 1");
        let env = environment()?;
        let base = Session::builder(&env)?
            .with_optimization_level(GraphOptimizationLevel::All)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .with_intra_threads(opts.intra_threads)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .with_inter_threads(1)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .with_intra_op_spinning(opts.spinning)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let mut builder = if opts.worker_cpus == 0 {
            base
        } else {
            ensure!(
                opts.worker_cpus.count_ones() as usize == opts.intra_threads - 1,
                "worker_cpus needs one CPU per pool worker ({} threads → {} workers)",
                opts.intra_threads,
                opts.intra_threads - 1
            );
            base.with_config_entry(
                "session.intra_op_thread_affinities",
                crate::sched::ort_affinity(opts.worker_cpus, ORT_CPU_BASE),
            )
            .map_err(|e| anyhow::anyhow!("{e}"))?
        };
        if let Some(prefix) = profile {
            builder = builder
                .with_profiling(prefix)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
        }
        let rewritten = if opts.rewrite_prelu {
            let bytes =
                std::fs::read(path).with_context(|| format!("reading model {}", path.display()))?;
            match crate::onnx_rewrite::rewrite_prelu(&bytes, PreluForm::Auto) {
                Ok(r) => r,
                Err(e) => {
                    tracing::warn!(model = %path.display(), "PRelu rewrite skipped: {e:#}");
                    None
                }
            }
        } else {
            None
        };
        let session = match &rewritten {
            Some((bytes, n)) => {
                tracing::info!(
                    model = %path.display(),
                    "PRelu rewritten at load: {} nodes ({} Max, {} Min, {} Relu form)",
                    n.total(),
                    n.max,
                    n.min,
                    n.relu
                );
                builder.commit_from_memory(bytes)
            }
            None => builder.commit_from_file(path),
        }
        .with_context(|| format!("loading model {}", path.display()))?;

        ensure!(
            session.inputs().len() == 1,
            "{}: expected 1 input, found {}",
            path.display(),
            session.inputs().len()
        );
        let i = &session.inputs()[0];
        let input = info(i.name(), i.dtype())?;
        let outputs = session
            .outputs()
            .iter()
            .map(|o| info(o.name(), o.dtype()))
            .collect::<Result<Vec<_>>>()?;
        tracing::debug!(model = %path.display(), ?input, ?outputs, "model loaded");
        Ok(Self {
            shape: Shape::new(input.shape.iter().map(|&d| d as i64)),
            input_buf: vec![0.0; input.len],
            output_bufs: outputs.iter().map(|o| vec![0.0; o.len]).collect(),
            session,
            input,
            outputs,
        })
    }
}

impl OrtBackend {
    /// Stop the profiler started by [`Self::load_profiled`] and write its JSON; returns the
    /// file's path.
    pub fn end_profiling(&mut self) -> Result<String> {
        self.session
            .end_profiling()
            .map_err(|e| anyhow::anyhow!("{e}"))
    }
}

impl Backend for OrtBackend {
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
        let view = TensorRef::from_array_view((self.shape.clone(), &self.input_buf[..]))?;
        let out = self
            .session
            .run(ort::inputs![self.input.name.as_str() => view])?;
        for (info, buf) in self.outputs.iter().zip(self.output_bufs.iter_mut()) {
            let (_, data) = out[info.name.as_str()].try_extract_tensor::<f32>()?;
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
