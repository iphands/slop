# Algorithms & Techniques

## Ray Tracing

### Basic Ray-Sphere Intersection
```rust
// Ray: origin + t * direction
// Sphere: |point - center|² = radius²
// Solve: |origin + t*dir - center|² = r²

fn ray_sphere_intersect(
    ray_origin: Vec3,
    ray_dir: Vec3,
    sphere_center: Vec3,
    radius: f32
) -> Option<f32> {
    let oc = ray_origin - sphere_center;
    let a = ray_dir.dot(ray_dir);
    let b = 2.0 * oc.dot(ray_dir);
    let c = oc.dot(oc) - radius * radius;
    let discriminant = b * b - 4.0 * a * c;

    if discriminant < 0.0 {
        None
    } else {
        Some((-b - discriminant.sqrt()) / (2.0 * a))
    }
}
```

### Ray-Triangle Intersection (Möller-Trumbore)
Fast algorithm using barycentric coordinates:
```rust
fn ray_triangle_intersect(
    ray_origin: Vec3,
    ray_dir: Vec3,
    v0: Vec3, v1: Vec3, v2: Vec3
) -> Option<f32> {
    let edge1 = v1 - v0;
    let edge2 = v2 - v0;
    let h = ray_dir.cross(edge2);
    let a = edge1.dot(h);

    if a.abs() < EPSILON { return None; } // Ray parallel to triangle

    let f = 1.0 / a;
    let s = ray_origin - v0;
    let u = f * s.dot(h);

    if u < 0.0 || u > 1.0 { return None; }

    let q = s.cross(edge1);
    let v = f * ray_dir.dot(q);

    if v < 0.0 || u + v > 1.0 { return None; }

    let t = f * edge2.dot(q);
    if t > EPSILON { Some(t) } else { None }
}
```

### Acceleration Structures

**BVH (Bounding Volume Hierarchy)**
- Tree of axis-aligned bounding boxes (AABBs)
- Build: Top-down (split at median) or bottom-up
- Traverse: Test ray-AABB, recurse into children if hit
- Good for static scenes, O(log n) traversal

**Vulkan Ray Tracing**
- BLAS (Bottom-Level Acceleration Structure): Geometry (triangles, AABBs)
- TLAS (Top-Level Acceleration Structure): Instance transforms
- GPU builds and traverses acceleration structures
- Use `VK_KHR_acceleration_structure` + `VK_KHR_ray_tracing_pipeline`

### Lighting Models

**Lambertian (Diffuse)**
```rust
let light_dir = (light_pos - hit_point).normalize();
let intensity = normal.dot(light_dir).max(0.0);
let color = albedo * light_color * intensity;
```

**Phong Specular**
```rust
let reflect_dir = reflect(-light_dir, normal);
let view_dir = (camera_pos - hit_point).normalize();
let spec = reflect_dir.dot(view_dir).max(0.0).powf(shininess);
let specular = light_color * spec;
```

**Physically-Based (Cook-Torrance)**
- Fresnel term: Schlick approximation
- Normal distribution: GGX/Trowbridge-Reitz
- Geometry term: Smith's method
- Energy conservation: diffuse + specular ≤ 1

### Recursive Ray Tracing
```rust
fn trace_ray(ray: Ray, depth: u32, max_depth: u32) -> Color {
    if depth >= max_depth { return Color::BLACK; }

    if let Some(hit) = scene.intersect(ray) {
        let reflected_ray = Ray {
            origin: hit.point,
            direction: reflect(ray.direction, hit.normal),
        };
        let reflected_color = trace_ray(reflected_ray, depth + 1, max_depth);

        // Combine local shading + reflections
        hit.material.color * 0.8 + reflected_color * 0.2
    } else {
        skybox_color(ray.direction)
    }
}
```

## Optimization Techniques

### SIMD Vectorization
- Process 4+ rays simultaneously (SSE/AVX)
- Use SIMD-friendly math libraries (glam)
- Align data to 16/32 bytes
- AoS (Array of Structs) → SoA (Struct of Arrays) for better SIMD

### Spatial Partitioning
- **Grid**: Uniform subdivision, O(1) lookup, memory intensive
- **Octree**: Adaptive subdivision, better for clustered geometry
- **KD-Tree**: Binary space partitioning, good for ray tracing
- **BVH**: Best all-around for ray tracing (used in production)

### Early Ray Termination
- Track accumulated opacity/alpha
- Stop when opacity ≥ 1.0 (fully opaque)
- Reduces unnecessary bounces/intersections

### Coherent Rays
- Group rays with similar directions
- Better cache locality in acceleration structures
- Tile-based rendering (process tiles of pixels together)

## Fast Inverse Square Root
Classic optimization for `1/sqrt(x)` (less relevant with hardware sqrt):
```rust
fn fast_inv_sqrt(x: f32) -> f32 {
    let i = x.to_bits();
    let i = 0x5f3759df - (i >> 1);
    let y = f32::from_bits(i);
    y * (1.5 - 0.5 * x * y * y) // Newton iteration
}
```
Modern hardware: Use `x.sqrt().recip()` or `1.0 / x.sqrt()` (compiler optimizes)

## Cornell Box Setup
Classic test scene for global illumination:
- 5 walls: floor, ceiling, left (red), right (green), back (white)
- Light source: Area light on ceiling
- Objects: 1-2 boxes or spheres
- Camera: Looking into box from front opening
- Tests: Color bleeding, soft shadows, ambient occlusion

## Head-Coupled Perspective (glass)

### Kooima Off-Axis Projection
Screen = fixed rectangle, eye moves → asymmetric frustum through the screen corners.
Screen frame: origin screen centre, +Z toward viewer, half-size (w/2,h/2), eye e=(ex,ey,ez), ez>0:
`l=(-w/2-ex)n/ez  r=(w/2-ex)n/ez  b=(-h/2-ey)n/ez  t=(h/2-ey)n/ez`, `P=frustum(l,r,b,t,n,f)`,
`V=translate(-e)`. General (tilted screen) form: build basis vr,vu,vn from corners pa,pb,pc,
project corner vectors onto it, then `P * M^T * T(-e)`. Wrong physical screen size → scene "swims".
Ref: Kooima 2008, *Generalized Perspective Projection*.
- **Leaning in shrinks the background on the panel** (correct, not a bug): a point at depth D behind
  the screen projects with on-screen scale `ez/(ez+D)`, so far scenery shrinks about ∝ ez (60→40 cm
  gives ×0.72 at D=2 m). Its angle at the eye stays constant, as with a real window, but a
  mono flat screen (stereo + focus say "picture at 50 cm") reads it as the image zooming out.
  Soften with z damping `ez' = z_ref + g·(ez − z_ref)`, g≈0.3–0.5 (glass-window `--z-gain`). Cost:
  the screen plane is no longer exactly pinned. A fixed-FOV dolly is wrong the other way (bg grows).

### One Euro Filter
Adaptive low-pass for noisy interactive input; low jitter at rest, low lag when moving.
`alpha(fc) = 1 / (1 + tau/dt)`, `tau = 1/(2*pi*fc)`.
Per sample: `dx = lowpass(x - x_prev)/dt` with fixed `d_cutoff` (≈1 Hz);
`fc = min_cutoff + beta*|dx_hat|`; `x_hat = lowpass_alpha(fc)(x)`.
Tune: set beta=0, lower min_cutoff until still-jitter OK; then raise beta until fast motion lag OK.
Filter each axis independently; for quaternions filter then renormalise (or filter in log space).
Ref: Casiez, Roussel, Vogel, CHI 2012.
- **Derivative source matters** (glass, 2026-12-17): the reference code differentiates against the
  *filtered* previous value, which biases the speed by lag·rate on a ramp. Use the *raw* previous
  sample: the filtered derivative is then an unbiased velocity (ramp within 2 %), good enough to
  publish for client-side prediction.
- **beta has units** (1/speed): tuned in pixels it does nothing in metres. For head position in m at
  60 Hz, glass uses `min_cutoff 0.5 Hz, beta 50 /(m/s), d_cutoff 1 Hz` (5 cm step half-way in 1
  frame; 2 mm white jitter → 0.6 mm). MediaPipe's face-landmark smoother uses 0.05 / 80 / 1.0 on its
  own landmark units.
- Vector form: low-pass each axis but drive the cutoff from the speed *norm* → one alpha for all axes,
  which a quaternion slerp (short arc) can share. Sources: glass `crates/glass-track/src/filter.rs`.

### EPnP (+ LM refine)
Pose from n≥4 3D↔2D correspondences in O(n). Express each 3D point as a weighted sum of 4 control
points (centroid + 3 PCA axes) → barycentric alphas. Build 2n×12 matrix M from the projections;
the control points in camera frame lie in the null space of MᵀM (12×12, take 1–4 smallest
eigenvectors, solve betas from distance constraints). Recover R,t by Procrustes (SVD) between world
and camera control points. Refine with Gauss-Newton/Levenberg–Marquardt on reprojection error
(6 params: axis-angle + t), 3–5 iterations, warm-started from last frame's pose when tracking.
Use only rigid landmarks (no jaw/lips) for face pose.
Ref: Lepetit, Moreno-Noguer, Fua, IJCV 2009.

### PRelu rewrite (exact, for runtimes with a slow PRelu kernel)
`PRelu(x, s) = x if x ≥ 0 else s·x`, slope `s` per channel. Three exact rewrites (each output
element is still exactly `x` or `s·x`, so no rounding change):
- every slope ≤ 1: `Max(x, s·x)` — for x ≥ 0, s·x ≤ x; for x < 0, s·x ≥ x. 2 ops.
- every slope ≥ 1: `Min(x, s·x)` — the mirror case. 2 ops.
- any slope: `Relu(x) + s·Min(x, 0)`. 4 ops.
Pick per node from the slope initializer's min/max (only slopes on both sides of 1 need the
4-op form; negative slopes are fine for `Max`). On ORT
1.31's CPU EP (M2), 69 PRelu nodes were ~64 % of FaceMeshV2's time; rewritten (26 × 2-op,
43 × 4-op) the model ran 5.7 → 2.8 ms. Profile per op first: a "cheap" element-wise op can
dominate. Done on the ONNX protobuf bytes at load (copy untouched fields verbatim).
Sources: glass `crates/glass-track/src/onnx_rewrite.rs`, Plan 05 T5/T8.
