# Wolfram → GL2PS: standalone 3D vector PDF demo

This proof of concept deliberately does **not** use TikZ, PGF, a TeX engine, or an OpenGL context.

```text
export.wls (Wolfram symbolic/numerical geometry)
    -> scene.txt (world-space triangles and segments)
    -> render.cpp (orthographic camera and window-depth projection)
    -> GL2PS_BSP_SORT (occlusion and PDF/SVG vector output)
    -> output.pdf
```

## Dependencies

- Wolfram Engine / Mathematica's `wolframscript` executable
- C++17 compiler, GL2PS >= 1.4.0, OpenGL development *headers* (not a running GL context)
- `make`

On Arch Linux, for example, install GL2PS and OpenGL development libraries (`gl2ps`, `libglvnd`, and compiler toolchain as needed). The repository provides **only** the demo code, not a copy of GL2PS.

## Run

From this directory:

```bash
make render
wolframscript -file export.wls scene.txt
./render scene.txt output.pdf
./render scene.txt rotated.pdf 120 32
./render scene.txt output.svg
```

Or run `make pdf` to execute all three steps. `make scene` only needs Wolfram; `make render` only needs C++/GL2PS.

To test the **C++/GL2PS path without Wolfram**, use the included `example_scene.txt`:

```bash
make render
./render example_scene.txt output.pdf
```

This sample is pre-generated from equivalent geometry formulas; it is **not** claimed to be the output of executing the Wolfram script. Once Wolfram is installed, generate a new `scene.txt` and compare the rendering.

The optional camera angles are **azimuth and elevation in degrees**. The default is `-55 28`. The projection is orthographic with a fixed viewport/scale, not an auto-fit camera.

## Scene file format

Plain ASCII and easily inspected:

```text
WGL2PS 1
tri x1 y1 z1 x2 y2 z2 x3 y3 z3 r g b
line x1 y1 z1 x2 y2 z2 r g b width
```

Colors are RGB in `[0,1]`; units are arbitrary 3D world-space coordinates. `render.cpp` converts world positions to window-space `x,y,z` for GL2PS; `z` must be in `[0,1]`, with **smaller z closer to the camera**.

The sphere is explicitly triangulated in Wolfram and given per-face Lambert colors; the cube has 12 triangles; the curve consists of colored line segments. Geometry is real 3D, not a precomputed axonometric 2D illustration.

## Important limitations

- The output remains vector-based (polygons and line segments) but approximates smooth surfaces by finite triangles.
- No alpha blending: GL2PS requires `GL2PS_NO_BLENDING` in this context-free mode.
- No clipping of primitives against view frustum; the demo chooses coordinates entirely in view.
- No adaptive tessellation, perspective projection, antialiasing beyond PDF/SVG viewer's behavior, object-aware labels, or LaTeX overlay yet.
- Occlusion is **delegated to GL2PS BSP sorting**. Exact results on intersecting segments/mesh faces should be checked in the built PDF.
- Colors are per triangle (flat Lambert); normals/light are computed on the Wolfram side.
- For production use, replace the line-oriented ASCII with a versioned binary or structured scene format.

## Verify vector PDF

```bash
pdfinfo output.pdf
pdfimages -list output.pdf
```

If `pdfimages -list` shows no images, that is a useful first check, but not a complete guarantee. For a stronger check, decompress PDF content streams and inspect for path operators (`m`, `l`, `f`, etc.), or open the PDF in Inkscape and inspect the paths. Rendering on screen is always pixel-based; this does not make the stored content a bitmap.

## Sources

- GL2PS docs: https://www.geuz.org/gl2ps/
- GL2PS source: https://github.com/Open-Cascade-SAS/gl2ps
- Wolfram `GraphicsComplex` and mesh APIs: https://reference.wolfram.com/language/ref/GraphicsComplex.html

## Reproducibility note

The demo's C++ source can be compiled and run where GL2PS development dependencies are installed, and Wolfram export requires a Wolfram Engine. The code was authored without those executables in the authoring environment, so the **full Wolfram + GL2PS pipeline has not been executed here**. Please verify output and compare camera angles locally.
