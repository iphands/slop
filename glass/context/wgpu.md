# wgpu 31 / winit 0.30 / glam 0.34 notes (glass-window)

Dense API facts found while building `examples/window` (Plan 03). Versions: wgpu 31.0.1,
winit 0.30.13, glam 0.34.3. Tags per `CLAUDE.md` here.

## wgpu 31 API drift (vs. examples written for ≤ 0.2x) [SOURCE]

- Present: **`queue.present(surface_texture)`** — `SurfaceTexture::present()` is gone
  (`wgpu-31.0.1/src/api/queue.rs:383`).
- `surface.get_current_texture()` returns **`CurrentSurfaceTexture`**, an enum:
  `Success(t) | Suboptimal(t) | Timeout | Occluded | Outdated | Lost | Validation`
  (`src/api/surface_texture.rs:48`). Reconfigure on `Outdated`/`Lost`; present-then-reconfigure on
  `Suboptimal`.
- `InstanceDescriptor` has a `display: Option<Box<dyn WgpuHasDisplayHandle>>`; build it with
  `InstanceDescriptor::new_with_display_handle_from_env(Box::new(arc_window))`
  (`wgpu-types-31.0.1/src/instance.rs:29-110`); `Instance::new(desc)` takes it by value.
- `RequestAdapterOptions` gained **`apply_limit_buckets: bool`** (`wgpu-types/src/adapter.rs:58`):
  `false` = the adapter's real limits (native, trusted code).
- `request_adapter` / `request_device(&desc)` return `Result`s (futures; `pollster::block_on`).
- `TextureDescriptor` gained **`texture_binding_view_dimension: Option<_>`** (None = infer).
- `PipelineLayoutDescriptor { bind_group_layouts: &[Option<&BindGroupLayout>], immediate_size }`
  (push constants are now "immediates").
- Pipelines and render passes take **`multiview_mask: Option<NonZeroU32>`**; pipelines `cache: None`.
- `DepthStencilState.depth_write_enabled` / `depth_compare` are `Option`s.
- `VertexState.buffers` is **`&[Option<VertexBufferLayout>]`**: wrap each layout in `Some(..)`
  (compile error E0308 otherwise; hit in Plan 10 `overlay.rs`, 2026-12-17). [REPO]
- `Buffer::get_mapped_range(..)` returns **`Result<BufferView, _>`**; `device.poll(PollType::wait_indefinitely())`.
- No `TextureFormat::is_srgb()`: test `f.remove_srgb_suffix() != f`.
- `RenderPassColorAttachment` needs `depth_slice: None` for 2D targets.
- Unchanged and still true: `Mailbox`/`Immediate` **panic at configure if unsupported**
  (`wgpu-types/src/surface.rs:832`) → choose from `get_capabilities().present_modes`;
  `desired_maximum_frame_latency` N → N+1 swapchain images (`surface.rs:856`).
- `instance_index` in WGSL includes `first_instance` of `draw_indexed(.., i..i+1)` — one storage
  buffer of per-instance data indexed by it works without an instance vertex buffer. [REPO]
- Texture→buffer copies need `bytes_per_row` padded to `COPY_BYTES_PER_ROW_ALIGNMENT` (256);
  the surface texture is copyable only if `caps.usages` contains `COPY_SRC` (it does on
  Honeykrisp/Wayland — `--capture` relies on it). [LIVE 2026-12-17]

## winit 0.30 on Wayland [LIVE 2026-12-17]

- App API = `ApplicationHandler` (`resumed` creates the window; `about_to_wait` →
  `request_redraw()` with `ControlFlow::Poll` for continuous rendering).
- `window.outer_position()` → `NotSupportedError` on Wayland (labwc): a window cannot know where
  it is on the panel → windowed mode assumes it is centred; fullscreen is the accurate mode.
- **`RedrawRequested` is paced by compositor frame callbacks.** A surface the compositor does not
  show (e.g. under swaylock) gets none → exactly **one** frame renders, `acquire` never fails.
  Anything that must run while hidden (capture, bench) cannot rely on redraws.
- `current_monitor().size()` and the fullscreen surface are **2559x1599** on labwc for a
  2560x1600 eDP mode (DRM `modes` file) — 1 px short per axis; mm mapping uses winit's size.

## glam 0.34 camera functions moved [SOURCE]

- `Mat4::{perspective_*, orthographic_*, frustum_*, look_at_*}` were **removed** in 0.34
  (CHANGELOG: deprecated since 0.31). Use `glam::camera::rh::view::look_at_mat4(eye, center, up)`
  and `glam::camera::rh::proj::{opengl, vulkan, directx}::{perspective, orthographic, frustum}`.
- wgpu clip space (z ∈ [0,1], NDC Y up) = the **`directx`** module. `vulkan` = Y down.
- `examples/window/src/offaxis.rs` keeps a hand-written off-axis matrix; the test
  `frustum_matches_glam_directx` proves it equals `directx::frustum`.

## Surface `Suboptimal`: present first, reconfigure after [SOURCE][LIVE 2026-12-17]

- `Surface::configure` destroys a currently acquired surface texture
  (`wgpu-core-31.0.1/src/instance.rs:880`, `take_presentation` → `texture.destroy()`). Reconfiguring
  inside the `CurrentSurfaceTexture::Suboptimal(t)` arm and then using `t` → fatal
  `Texture::create_view failed: Texture with '<Surface Texture>' label has been destroyed`.
- Pattern: keep `t`, set a flag, render + present it, then `configure` (`Gpu::after_present`,
  `examples/window/src/gpu.rs`). Outdated/Lost return no texture, so reconfiguring there is safe.
- When it happens: M2/Honeykrisp under **X11 (XWayland)** on every fullscreen toggle's resize;
  native Wayland returned no Suboptimal in ~1000 toggles. winit picks X11 when `WAYLAND_DISPLAY` is
  unset (`winit-0.30.13/src/platform_impl/linux/mod.rs:734`), and wayland-client cannot connect
  without it (`wayland-client-0.31.15/src/conn.rs:69`). Since 2026-12-17 glass-window now prefers Wayland
  itself (`examples/window/src/platform.rs`: probe `$XDG_RUNTIME_DIR/wayland-*`, set the variable,
  `EventLoop::builder().with_wayland()`); reproduce the X11 path with `--x11`. X11 here also offers `[Immediate, Mailbox, Fifo,
  FifoRelaxed]` and a guessed scale factor 1.583 (monitor 1706x1066 logical).

