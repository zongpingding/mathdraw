module MandelbrotDemo where

import MathDraw.Core
import MathDraw.Std.Fields

-- =========================================================================
-- Mandelbrot Set 2D Extreme Stress Test (Asymptote 159650 reproduction)
-- Pure MathDraw.Core API:
--   Mode "overlay": 1:1 Asymptote equivalent via `render2dOverlay` (N*N Path2DItem boxes)
--   Mode "gouraud": Flat 2D vertex-colored `paramSurfaceNum` + `Gouraud` + `orthoCamera`
-- Timing includes evaluation and encoding. No list-spine timing.
-- =========================================================================

-- Smooth escape-time iteration matching Asymptote source (with NaN-safe interior handling)
mandelColor :: Int -> Double -> Double -> Color
mandelColor maxIter cx cy = go cx cy 0
  where
    logN = log 128.0 -- Keep exact Asymptote color scale even when maxIter = 512 / 1024!
    log2 = log 2.0
    go zx zy n =
      let zx2 = zx * zx
          zy2 = zy * zy
          r2  = zx2 + zy2
      in if r2 >= 4.0 || n >= maxIter
           then
             if n >= maxIter
               then rgb 0.0 0.0 0.0
               else
                 let zx'  = zx2 - zy2 + cx
                     zy'  = 2.0 * zx * zy + cy
                     r2'  = zx' * zx' + zy' * zy'
                     nu   = if r2' > 1.0
                               then let inner = 0.5 * log r2' / logN
                                    in if inner > 1.0e-12
                                         then fromIntegral (n + 1) - log inner / log2
                                         else fromIntegral (n + 1)
                               else fromIntegral (n + 1)
                     res  = nu / 128.0
                     clamp01 v = max 0.0 (min 1.0 v)
                 in rgb (clamp01 (sin (res * 4.0)))
                        (clamp01 (sin (res * 5.0)))
                        (clamp01 (sin (res * 6.0)))
           else
             let zx' = zx2 - zy2 + cx
                 zy' = 2.0 * zx * zy + cy
             in zx' `seq` zy' `seq` go zx' zy' (n + 1)

-- Build N*N filled 2D rectangles (exact Asymptote fill(box((x,y),(x+2,y+2)), ...))
buildOverlayItems :: Int -> Int -> Double -> [Path2DItem]
buildOverlayItems gridN maxIter sizePt =
  let cell = sizePt / fromIntegral gridN
      -- Paint under the adjacent cell before it is drawn. Even at fractional
      -- zoom, edge coverage then blends neighboring samples, not white paper.
      farEdge i = fromIntegral (min gridN (i + 2)) * cell
      invN = 3.0 / fromIntegral gridN
  in [ let cx  = (fromIntegral ix + 0.5) * invN - 2.0
           cy  = (fromIntegral iy + 0.5) * invN - 1.5
           col = mandelColor maxIter cx cy
           x0  = fromIntegral ix * cell
           y0  = fromIntegral iy * cell
           x1  = farEdge ix
           y1  = farEdge iy
           cmds = [moveTo (x0, y0), lineTo (x1, y0), lineTo (x1, y1), lineTo (x0, y1), closePath]
       in path2dItem cmds (Just col) Nothing
     | iy <- [0 .. gridN - 1]
     , ix <- [0 .. gridN - 1]
     ]

buildScene :: String -> Int -> Int -> Draw Diagram2D
buildScene "overlay" gridN maxIter =
  render2dOverlay (Viewport 300 300) (Overlay2DLayer Nothing (buildOverlayItems gridN maxIter 300) [])
buildScene "raster" n limit =
  heatmap2d (RasterSpec n n RGB8 (Viewport 300 300) False)
            (\(x,y) -> mandelColor limit (3*x - 2) (3*y - 1.5))
buildScene _ gridN maxIter = do
  let invN = 3.0 / fromIntegral gridN
      -- paramSurfaceNum with (gridN, gridN) produces (gridN+1)*(gridN+1) vertices in v-outer, u-inner order
      cols =
        [ let Color r g b _ = mandelColor maxIter (fromIntegral ix * invN - 2.0) (fromIntegral iy * invN - 1.5) in (r, g, b)
        | iy <- [0 .. gridN]
        , ix <- [0 .. gridN]
        ]
  rawPlane <- paramSurfaceNum (\u v -> (u, v, 0.0)) (-2.0, 1.0) (-1.5, 1.5) (gridN, gridN) (False, False)
  colored  <- setVertexColors rawPlane cols
  let mat = defaultMaterial
        { matBaseColor = white
        , matSpecular  = 0.0
        , matShading   = Gouraud
        }
      cam = orthoCamera (-0.5, 0.0, 10.0) (-0.5, 0.0, 0.0) 1.5
      scene =
        (meshNode colored |> material mat)
        |> camera cam
        |> lighting (LightingSpec (0.0, 0.0, 1.0) 1.0 0.0)
        |> tuning (defaultTuning { tunPanelBorderWidthPt = 0.0 })
  renderWith defaultRender (Viewport 300.0 300.0) scene
