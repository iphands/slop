# High-Level — why these dependencies, and what we rejected

Short rationale for dependency and architecture choices. Keep entries brief: deep technical
detail belongs in `distilled.md`, failure modes in `pitfalls.md`.

<!-- Entry shape:

## <Area — e.g. HTTP framework>

The deciding constraint, in one or two sentences.

| Option | Pros | Cons | Verdict |
|---|---|---|---|
| **chosen-lib** | … | … | **Chosen** (used in: <component>) |
| alternative | … | … | Rejected — <one-line reason> |

**Revisit if:** <the condition under which this choice should be re-opened>.
-->

## plane-demo character asset format — custom binary over glTF/OBJ

The codebase has zero third-party libraries; a Blender->Vulkan character
needed a format a ~50-line `bpy` script can write and a CPU-only loader can
parse without a JSON or PNG parser.

| Option | Pros | Cons | Verdict |
|---|---|---|---|
| **Custom binary (PDM1)** | No deps, header+verts+indices+RGBA atlas in one file, exact `WorldVertex` fit | Invented format; Blender-only producer | **Chosen** (used in: `games/plane-demo/assets/`, Plan 01) |
| glTF/GLB | Industry standard, Blender-native export | JSON parser + PNG decoder to vendor | Deferred — revisit when a second consumer appears |
| OBJ+PNG | Simple text geometry | MTL mini-parser, PNG decoder, no embedded textures | Rejected |

**Revisit if:** a second asset consumer (drones, environment) makes glTF
tooling worth vendoring, or the format needs animation/skinning.

---
