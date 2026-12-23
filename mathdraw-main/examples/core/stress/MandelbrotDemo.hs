module MandelbrotDemo where

import qualified Data.ByteString as BS
import Data.Word (Word8)
import MathDraw.Core
import MathDraw.Core.Tuning

-- =========================================================================
-- Mandelbrot Set 2D Extreme Stress Test (Asymptote 159650 reproduction)
-- Pure MathDraw.Core v3 API:
--   Mode "overlay": 1:1 Asymptote equivalent via `renderOverlay` (N*N Path2DItem boxes)
--   Mode "raster":  RGB8 pixel buffer via `assetPixels` + `renderOverlay`
--   Mode "gouraud": Flat 2D vertex-colored `meshParamSurface` + `Gouraud` + ortho camera
-- Timing includes evaluation and encoding. No list-spine timing.
-- =========================================================================

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

white :: Color
white = Color 1.0 1.0 1.0 1.0

identityMat4 :: Mat4
identityMat4 =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , 0.0, 0.0, 0.0, 1.0
  ]

baseTuning :: TuningSpec
baseTuning = TuningSpec
  { tunHlrRayBias         = 0.0025
  , tunHlrRayBiasMin      = 0.012
  , tunHlrPierceEps       = 1.0e-4
  , tunSilOpenRayBias     = 0.004
  , tunSilSmoothNormBias  = 0.0015
  , tunSilSmoothViewBias  = 0.0004
  , tunSilCornerSplitDeg  = 41.4
  , tunSilSimplifyPt      = 0.35
  , tunRasterMaxPx        = 420
  , tunAntiSeamBevelPt    = 0.18
  , tunPanelBorderWidthPt = 0.5
  }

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
           cmds = [MoveTo (x0, y0), LineTo (x1, y0), LineTo (x1, y1), LineTo (x0, y1), ClosePath]
       in Path2DItem cmds (Just col) FillNonZero Nothing
     | iy <- [0 .. gridN - 1]
     , ix <- [0 .. gridN - 1]
     ]

toByte :: Double -> Word8
toByte v = round (max 0.0 (min 1.0 v) * 255.0)

buildRasterBytes :: Int -> Int -> BS.ByteString
buildRasterBytes n limit =
  let invN = 1.0 / fromIntegral n
      sample ix iy =
        let x = (fromIntegral ix + 0.5) * invN
            y = (fromIntegral iy + 0.5) * invN
            Color r g b _ = mandelColor limit (3.0 * x - 2.0) (3.0 * y - 1.5)
        in [toByte r, toByte g, toByte b]
  in BS.pack (concat [sample ix iy | iy <- [n - 1, n - 2 .. 0], ix <- [0 .. n - 1]])

buildScene :: String -> Int -> Int -> Draw Box2D
buildScene "overlay" gridN maxIter =
  renderOverlay (Viewport 300.0 300.0) (Overlay2DLayer Nothing FillNonZero 1.0 (map OverlayPath (buildOverlayItems gridN maxIter 300.0)))
buildScene "raster" n limit = do
  img <- assetPixels (PixelSpec n n RGB8 False) (buildRasterBytes n limit)
  renderOverlay (Viewport 300.0 300.0) (Overlay2DLayer Nothing FillNonZero 1.0 [OverlayStamp (StampedAsset2D 0.0 0.0 300.0 300.0 img Nothing)])
buildScene _ gridN maxIter = do
  let invN = 3.0 / fromIntegral gridN
      uVals = [fromIntegral ix * invN - 2.0 | ix <- [0 .. gridN]]
      vVals = [fromIntegral iy * invN - 1.5 | iy <- [0 .. gridN]]
      -- v-outer, u-inner vertex ordering matching ParamGridSpec
      pts  = [(u, v, 0.0) | v <- vVals, u <- uVals]
      nrms = replicate ((gridN + 1) * (gridN + 1)) (0.0, 0.0, 1.0)
      cols =
        [ let Color r g b _ = mandelColor maxIter u v in (r, g, b)
        | v <- vVals
        , u <- uVals
        ]
      grid = ParamGridSpec
        { paramUCount    = gridN + 1
        , paramVCount    = gridN + 1
        , paramURange    = (-2.0, 1.0)
        , paramVRange    = (-1.5, 1.5)
        , paramPoints    = pts
        , paramNormals   = nrms
        , paramUPeriodic = False
        , paramVPeriodic = False
        }
  rawPlane <- meshParamSurface grid
  colored  <- meshSetVertexColors cols rawPlane
  let mat = MaterialSpec
        { matBaseColor      = white
        , matBackColor      = Nothing
        , matSpecular       = 0.0
        , matShininess      = 32.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerFacet
        , matShading        = Gouraud
        }
      cam = CameraSpec
        { camEye             = (-0.5, 0.0, 10.0)
        , camTarget          = (-0.5, 0.0, 0.0)
        , camFovDeg          = 45.0
        , camOrthoHalfHeight = Just 1.5
        , camNear            = Nothing
        , camFar             = Nothing
        }
      scene = mempty { sceneMeshes = [MeshNode colored identityMat4 mat (SilhouetteSpec Nothing Nothing)] }
      view = ViewSpec
        { viewCamera   = cam
        , viewLighting = LightingSpec (0.0, 0.0, 1.0) 1.0 0.0
        , viewRender   = RenderSpec HiddenLine OpaqueOnly Nothing Nothing
        , viewTuning   = Just (baseTuning { tunPanelBorderWidthPt = 0.0 })
        }
  renderScene view (Viewport 300.0 300.0) scene
