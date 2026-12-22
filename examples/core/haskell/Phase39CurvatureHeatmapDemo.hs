module Main (main, renderPreview) where

import Control.Monad (void)
import Data.Maybe (fromMaybe)
import MathDraw.Core
import MathDraw.Core.Dual (Dual, constD, evalSurfaceWithNormal)
import System.Directory (createDirectoryIfMissing)
import System.Environment (lookupEnv)
import System.Exit (exitFailure)

data Colormap = Viridis | Plasma | CoolWarm | Turbo deriving (Show, Eq)

idMat4 :: Mat4
idMat4 =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , 0.0, 0.0, 0.0, 1.0
  ]

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

withAlpha :: Double -> Color -> Color
withAlpha a (Color r g b _) = Color r g b a

strokeSolid :: Color -> Double -> StrokeStyle
strokeSolid col w = StrokeStyle col w [] JoinRound CapRound 4

defaultTextSpec :: TextSpec
defaultTextSpec = TextSpec (FontSpec BundledFont 0 []) (ShapingSpec [] Nothing Nothing Nothing) 10

defaultRender :: RenderSpec
defaultRender = RenderSpec HiddenLine OpaqueOnly Nothing Nothing

-- 1. Torus surface and exact analytical Gaussian curvature K(v) = cos v / (r * (R + r * cos v))
torusSurf :: Double -> Double -> Dual -> Dual -> (Dual, Dual, Dual)
torusSurf bigR smallR u v =
  let rTerm = constD bigR + constD smallR * cos v
  in (rTerm * cos u, rTerm * sin u, constD smallR * sin v)

torusGaussK :: Double -> Double -> Double -> Double -> Double
torusGaussK bigR smallR _u v =
  cos v / (smallR * (bigR + smallR * cos v))

-- 2. Wavy saddle surface z = 0.28*(x^2 - y^2) + 0.16*sin(2*x)*cos(2*y) and analytical Mean curvature H
wavySaddleSurf :: Dual -> Dual -> (Dual, Dual, Dual)
wavySaddleSurf x y =
  ( x
  , y
  , constD 0.28 * (x * x - y * y) + constD 0.16 * sin (constD 2.0 * x) * cos (constD 2.0 * y)
  )

wavySaddleMeanH :: Double -> Double -> Double
wavySaddleMeanH x y =
  let zx  = 0.56 * x + 0.32 * cos (2.0 * x) * cos (2.0 * y)
      zy  = -0.56 * y - 0.32 * sin (2.0 * x) * sin (2.0 * y)
      zxx = 0.56 - 0.64 * sin (2.0 * x) * cos (2.0 * y)
      zyy = -0.56 - 0.64 * sin (2.0 * x) * cos (2.0 * y)
      zxy = -0.64 * cos (2.0 * x) * sin (2.0 * y)
      num = (1.0 + zy * zy) * zxx - 2.0 * zx * zy * zxy + (1.0 + zx * zx) * zyy
      den = 2.0 * ((1.0 + zx * zx + zy * zy) ** 1.5)
  in num / den

-- 3. Radial damped ripple surface z(x, y) = 0.92 * sin(2.6*r) / (2.6*r)
rippleZ :: Double -> Double -> Double
rippleZ x y =
  let r = sqrt (x * x + y * y)
      w = 2.6 * r
  in if w < 1.0e-6 then 0.92 else 0.92 * sin w / w

rippleSurf :: Dual -> Dual -> (Dual, Dual, Dual)
rippleSurf x y =
  let r2 = x * x + y * y
      r  = sqrt (r2 + constD 1.0e-5)
      w  = constD 2.6 * r
  in (x, y, constD 0.92 * sin w / w)

-- 4. Circular-domain Mexican-hat / tilted potential energy surface V(r, theta)
-- Parameterized in polar coordinates (r, theta) so the outer rim stays uniform and unclipped.
potentialVal :: Double -> Double -> Double
potentialVal x y =
  let r2 = x * x + y * y
      d  = r2 - 1.25
  in 0.38 * d * d + 0.10 * x - 0.30

potentialPolarSurf :: Dual -> Dual -> (Dual, Dual, Dual)
potentialPolarSurf r th =
  let x  = r * cos th
      y  = r * sin th
      d  = r * r - constD 1.25
      vz = constD 0.38 * d * d + constD 0.10 * x - constD 0.30
  in (x, y, vz)

potentialPolarScalar :: Double -> Double -> Double
potentialPolarScalar r th = potentialVal (r * cos th) (r * sin th)

-- Evaluate matching palette RGB in Haskell for drawing a crisp 2D PDF colorbar overlay and vertex colors.
paletteRgb :: Colormap -> Double -> (Double, Double, Double)
paletteRgb pal tIn =
  let t = max 0.0 (min 1.0 tIn)
      stops = case pal of
        Viridis ->
          [ (0.267, 0.005, 0.329), (0.230, 0.322, 0.546), (0.128, 0.567, 0.551)
          , (0.369, 0.789, 0.383), (0.993, 0.906, 0.144) ]
        Plasma ->
          [ (0.050, 0.030, 0.528), (0.494, 0.012, 0.658), (0.798, 0.280, 0.470)
          , (0.973, 0.586, 0.254), (0.940, 0.975, 0.131) ]
        CoolWarm ->
          [ (0.230, 0.299, 0.754), (0.553, 0.690, 0.996), (0.865, 0.865, 0.865)
          , (0.958, 0.605, 0.482), (0.706, 0.016, 0.150) ]
        Turbo ->
          [ (0.190, 0.072, 0.232), (0.160, 0.733, 0.925), (0.482, 0.955, 0.355)
          , (0.985, 0.720, 0.130), (0.480, 0.016, 0.012) ]
      scaled = t * 4.0
      i0 = min 3 (floor scaled :: Int)
      f  = scaled - fromIntegral i0
      (r0, g0, b0) = stops !! i0
      (r1, g1, b1) = stops !! (i0 + 1)
  in (r0 + (r1 - r0) * f, g0 + (g1 - g0) * f, b0 + (b1 - b0) * f)

paletteStop :: Colormap -> Double -> Color
paletteStop pal tIn =
  let (r, g, b) = paletteRgb pal tIn
  in rgb r g b

paramSurfaceWithScalar
  :: Colormap
  -> (Dual -> Dual -> (Dual, Dual, Dual))
  -> (Double -> Double -> Double)
  -> (Double, Double)
  -> (Double, Double)
  -> (Int, Int)
  -> (Bool, Bool)
  -> Draw Mesh3D
paramSurfaceWithScalar pal f scalarFn (u0, u1) (v0, v1) (nu, nv) (up, vp) = do
  let uCount = nu + 1
      vCount = nv + 1
      uvs =
        [ (u, v)
        | iv <- [0 .. vCount - 1]
        , let v = v0 + (v1 - v0) * fromIntegral iv / fromIntegral nv
        , iu <- [0 .. uCount - 1]
        , let u = u0 + (u1 - u0) * fromIntegral iu / fromIntegral nu
        ]
      samples = [evalSurfaceWithNormal f u v | (u, v) <- uvs]
      vals = [scalarFn u v | (u, v) <- uvs]
      lo = minimum vals
      hi = maximum vals
      spanVal = if hi - lo < 1.0e-12 then 1.0 else hi - lo
      vColors = [paletteRgb pal ((val - lo) / spanVal) | val <- vals]
  mesh <- meshParamSurface ParamGridSpec
    { paramUCount    = uCount
    , paramVCount    = vCount
    , paramURange    = (u0, u1)
    , paramVRange    = (v0, v1)
    , paramPoints    = map fst samples
    , paramNormals   = map snd samples
    , paramUPeriodic = up
    , paramVPeriodic = vp
    }
  meshSetVertexColors vColors mesh

-- Scale Asset2D width proportionally from target height to preserve exact typography aspect ratio.
scaledWidth :: Double -> Asset2D -> Double
scaledWidth targetH a =
  let (aw, ah) = assetSizePt a
      h = max 1.0e-3 ah
  in targetH * (aw / h)

-- Builds a crisp vertical 2D colorbar overlay + top-left TeX title overlay.
panelOverlay :: Colormap -> String -> String -> String -> Double -> Draw Overlay2DLayer
panelOverlay pal loTxt hiTxt texTitle texH = do
  let inkTick = rgb 0.18 0.22 0.28
      inkTex  = rgb 0.10 0.16 0.24
  aLo  <- shapeText (defaultTextSpec { textSizePt = 6.8 }) loTxt >>= assetGlyphRun inkTick
  aHi  <- shapeText (defaultTextSpec { textSizePt = 6.8 }) hiTxt >>= assetGlyphRun inkTick
  aTex <- assetFormula FormulaLaTeX texTitle
  let x0 = 188.0
      y0 = 26.0
      bw = 7.5
      bh = 104.0
      nSegs = 28 :: Int
      dy = bh / fromIntegral nSegs
      rects =
        [ Path2DItem
            [ MoveTo (x0, y0 + dy * fromIntegral i)
            , LineTo (x0 + bw, y0 + dy * fromIntegral i)
            , LineTo (x0 + bw, y0 + dy * fromIntegral (i + 1) + 0.35)
            , LineTo (x0, y0 + dy * fromIntegral (i + 1) + 0.35)
            , ClosePath
            ]
            (Just (paletteStop pal ((fromIntegral i + 0.5) / fromIntegral nSegs)))
            FillNonZero
            Nothing
        | i <- [0 .. nSegs - 1]
        ]
      frame = Path2DItem
        [ MoveTo (x0, y0), LineTo (x0 + bw, y0)
        , LineTo (x0 + bw, y0 + bh), LineTo (x0, y0 + bh), ClosePath
        ]
        Nothing
        FillNonZero
        (Just (strokeSolid (rgb 0.24 0.28 0.34) 0.55))
      tickH = 7.0
      loW = scaledWidth tickH aLo
      hiW = scaledWidth tickH aHi
      texW = min 162.0 (scaledWidth texH aTex)
      loX = min (211.0 - loW) (x0 + bw * 0.5 - loW * 0.5)
      hiX = min (211.0 - hiW) (x0 + bw * 0.5 - hiW * 0.5)
  pure $ Overlay2DLayer
    Nothing
    FillNonZero
    1.0
    (map OverlayPath (rects ++ [frame]) ++ map OverlayStamp
    [ StampedAsset2D 12.0 (176.0 - texH) texW texH aTex (Just inkTex)
    , StampedAsset2D loX (y0 - 11.0) loW tickH aLo (Just inkTick)
    , StampedAsset2D hiX (y0 + bh + 4.0) hiW tickH aHi (Just inkTick)
    ])

buildDemo :: Draw ()
buildDemo = do
  let vp = Viewport 215.0 185.0
      visSil = SilhouetteSpec (Just (strokeSolid (withAlpha 0.85 (rgb 0.16 0.20 0.26)) 0.70)) Nothing
      scalarMat = MaterialSpec
        { matBaseColor      = withAlpha 0.96 (rgb 1.0 1.0 1.0)
        , matBackColor      = Nothing
        , matSpecular       = 0.20
        , matShininess      = 24.0
        , matCreaseAngleDeg = 30.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerFacet
        , matShading        = Gouraud
        }

  -- Panel 1: Gaussian Curvature K on Torus (CoolWarm)
  torusK <- paramSurfaceWithScalar CoolWarm
    (torusSurf 1.48 0.56)
    (torusGaussK 1.48 0.56)
    (-pi, pi) (-pi, pi) (64, 40) (True, True)
  ov1 <- panelOverlay CoolWarm "-K" "+K" "$K = \\frac{\\cos v}{r(R + r\\cos v)}$" 19.0
  let sc1 = mempty
        { sceneMeshes     = [MeshNode torusK idMat4 scalarMat visSil]
        , sceneOverlays2d = [ov1]
        }
      view1 = ViewSpec
        (CameraSpec (4.9, 4.0, 3.2) (0.28, 0.0, 0.15) 34.0 Nothing Nothing Nothing)
        (LightingSpec (1.3, 1.4, 2.3) 0.44 0.56)
        defaultRender
        Nothing
  p1 <- renderScene view1 vp sc1

  -- Panel 2: Mean Curvature H on Wavy Saddle (Plasma)
  saddleH <- paramSurfaceWithScalar Plasma
    wavySaddleSurf
    wavySaddleMeanH
    (-1.45, 1.45) (-1.45, 1.45) (48, 48) (False, False)
  ov2 <- panelOverlay Plasma "-H" "+H" "$H = \\frac{1}{2}(\\kappa_1 + \\kappa_2)$" 17.0
  let sc2 = mempty
        { sceneMeshes     = [MeshNode saddleH idMat4 scalarMat visSil]
        , sceneOverlays2d = [ov2]
        }
      view2 = ViewSpec
        (CameraSpec (4.6, 4.1, 3.0) (0.25, 0.0, 0.18) 34.0 Nothing Nothing Nothing)
        (LightingSpec (1.2, 1.3, 2.4) 0.46 0.54)
        defaultRender
        Nothing
  p2 <- renderScene view2 vp sc2

  -- Panel 3: Elevation Heatmap z(x, y) on Radial Ripple (Viridis)
  rippleM <- paramSurfaceWithScalar Viridis
    rippleSurf
    rippleZ
    (-2.0, 2.0) (-2.0, 2.0) (56, 56) (False, False)
  ov3 <- panelOverlay Viridis "min z" "max z" "$z(r) = \\mathrm{sinc}(2.6\\,r)$" 11.5
  let sc3 = mempty
        { sceneMeshes     = [MeshNode rippleM idMat4 scalarMat visSil]
        , sceneOverlays2d = [ov3]
        }
      view3 = ViewSpec
        (CameraSpec (5.6, 4.9, 3.5) (0.28, 0.0, 0.22) 34.0 Nothing Nothing Nothing)
        (LightingSpec (1.2, 1.3, 2.5) 0.46 0.54)
        defaultRender
        Nothing
  p3 <- renderScene view3 vp sc3

  -- Panel 4: Circular-domain Mexican-hat Potential Energy Surface V(x, y) (Turbo)
  potM <- paramSurfaceWithScalar Turbo
    potentialPolarSurf
    potentialPolarScalar
    (0.0, 1.62) (-pi, pi) (36, 64) (False, True)
  ov4 <- panelOverlay Turbo "min V" "max V" "$V(x,y) = 0.38(r^2-1.25)^2 + 0.1x$" 11.5
  eqDot <- assetSvgPath
    (AssetFlattenSpec 10)
    "M8 1 A7 7 0 1 0 8 15 A7 7 0 1 0 8 1 Z"
    (Just (rgb 0.98 0.98 1.0))
    (Just (strokeSolid (rgb 0.08 0.12 0.20) 2.2))
  let minRing = Curve3D
        [ let a = 2.0 * pi * fromIntegral i / 80.0
              r = sqrt 1.25
              x = r * cos a
              y = r * sin a
          in (x, y, potentialVal x y + 0.025)
        | i <- [0 .. 80 :: Int]
        ]
        []
      minPt = (-sqrt 1.25, 0.0, potentialVal (-sqrt 1.25) 0.0 + 0.04)
      sc4 = mempty
        { sceneMeshes     = [MeshNode potM idMat4 scalarMat visSil]
        , sceneCurves     = [CurveNode minRing (strokeSolid (withAlpha 0.85 (rgb 0.10 0.12 0.18)) 1.05) Nothing False Nothing []]
        , sceneMarkers3d  = [Marker3D minPt eqDot 7.5 7.5 Nothing True]
        , sceneOverlays2d = [ov4]
        }
      view4 = ViewSpec
        (CameraSpec (4.9, 4.4, 3.5) (0.26, 0.0, 0.18) 34.0 Nothing Nothing Nothing)
        (LightingSpec (1.2, 1.3, 2.5) 0.46 0.54)
        defaultRender
        Nothing
  p4 <- renderScene view4 vp sc4

  let page = vcat
        [ hcat [p1, strutX 10.0, p2]
        , strutY 10.0
        , hcat [p3, strutX 10.0, p4]
        ]
  void (shipoutPdf "review/phase39_curvature_heatmap_demo.pdf" (PdfSpec PdfOutlines Nothing) page)
  shipoutSvg "review/phase39_curvature_heatmap_demo.svg" page

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  res <- runMathDraw sock buildDemo
  case res of
    Right () -> putStrLn "Rendered review/phase39_curvature_heatmap_demo.pdf and .svg"
    Left err -> do
      putStrLn ("Phase39CurvatureHeatmapDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
