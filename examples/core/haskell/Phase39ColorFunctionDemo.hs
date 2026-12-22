module Main (main, renderPreview) where

import Control.Monad (void)
import Data.Maybe (fromMaybe)
import MathDraw.Core
import MathDraw.Core.Dual (Dual, constD, evalSurfaceWithNormal, evalWithDeriv)
import System.Directory (createDirectoryIfMissing)
import System.Environment (lookupEnv)
import System.Exit (exitFailure)

data Colormap = Viridis | Plasma | Turbo deriving (Show, Eq)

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

strokeDashed :: Color -> Double -> Double -> Double -> StrokeStyle
strokeDashed col w onPt offPt = StrokeStyle col w [onPt, offPt] JoinRound CapRound 4

defaultTextSpec :: TextSpec
defaultTextSpec = TextSpec (FontSpec BundledFont 0 []) (ShapingSpec [] Nothing Nothing Nothing) 10

defaultRender :: RenderSpec
defaultRender = RenderSpec HiddenLine OpaqueOnly Nothing Nothing

evalColormapRgb :: Colormap -> Double -> (Double, Double, Double)
evalColormapRgb pal tIn =
  let t = max 0.0 (min 1.0 tIn)
      stops = case pal of
        Viridis ->
          [ (0.267, 0.005, 0.329), (0.230, 0.322, 0.546), (0.128, 0.567, 0.551)
          , (0.369, 0.789, 0.383), (0.993, 0.906, 0.144) ]
        Plasma ->
          [ (0.050, 0.030, 0.528), (0.494, 0.012, 0.658), (0.798, 0.280, 0.470)
          , (0.973, 0.586, 0.254), (0.940, 0.975, 0.131) ]
        Turbo ->
          [ (0.190, 0.072, 0.232), (0.160, 0.733, 0.925), (0.482, 0.955, 0.355)
          , (0.985, 0.720, 0.130), (0.480, 0.016, 0.012) ]
      scaled = t * 4.0
      i0 = min 3 (floor scaled :: Int)
      f  = scaled - fromIntegral i0
      (r0, g0, b0) = stops !! i0
      (r1, g1, b1) = stops !! (i0 + 1)
  in (r0 + (r1 - r0) * f, g0 + (g1 - g0) * f, b0 + (b1 - b0) * f)

evalColormap :: Colormap -> Double -> Color
evalColormap pal t =
  let (r, g, b) = evalColormapRgb pal t
  in rgb r g b

sampleCurve :: (Dual -> (Dual, Dual, Dual)) -> (Double, Double) -> Int -> Curve3D
sampleCurve f (t0, t1) n =
  let samples =
        [ evalWithDeriv f (t0 + (t1 - t0) * fromIntegral i / fromIntegral n)
        | i <- [0 .. n]
        ]
  in Curve3D (map fst samples) (map snd samples)

colorFunctionCurve
  :: (Pt3 -> Double -> Color)
  -> StrokeStyle
  -> Maybe StrokeStyle
  -> Curve3D
  -> CurveNode
colorFunctionCurve colFn vis hid c =
  let pts = curvePoints c
      n = max 1 (length pts - 1)
      cols =
        [ colFn pt (fromIntegral i / fromIntegral n)
        | (i, pt) <- zip ([0 :: Int ..]) pts
        ]
  in CurveNode c vis hid False (Just cols) []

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
      vColors = [evalColormapRgb pal ((val - lo) / spanVal) | val <- vals]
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

-- 3D spherical spiral winding from south pole to north pole on radius R = 1.06
sphericalSpiral :: Dual -> (Dual, Dual, Dual)
sphericalSpiral t =
  let r   = constD 1.06
      lat = constD 1.38 * t
      lon = constD 14.0 * t
  in (r * cos lat * cos lon, r * cos lat * sin lon, r * sin lat)

-- Smooth 3D harmonic wave surface z = 0.42 * cos(1.6*x) * sin(1.6*y)
waveSurf :: Dual -> Dual -> (Dual, Dual, Dual)
waveSurf x y =
  (x, y, constD 0.42 * cos (constD 1.6 * x) * sin (constD 1.6 * y))

waveZ :: Double -> Double -> Double
waveZ x y = 0.42 * cos (1.6 * x) * sin (1.6 * y)

-- Space trajectory gliding smoothly just above the wave surface
waveOrbit :: Dual -> (Dual, Dual, Dual)
waveOrbit t =
  let x = constD 1.32 * cos t
      y = constD 1.32 * sin (constD 2.0 * t) * constD 0.85
      z = constD 0.42 * cos (constD 1.6 * x) * sin (constD 1.6 * y) + constD 0.16
  in (x, y, z)

scaledW :: Double -> Asset2D -> Double
scaledW targetH a =
  let (aw, ah) = assetSizePt a
  in targetH * aw / max 1.0e-3 ah

colorbarOverlay :: Colormap -> String -> String -> String -> String -> Draw Overlay2DLayer
colorbarOverlay pal loTxt hiTxt titleTxt subTxt = do
  let inkTick  = rgb 0.18 0.22 0.28
      inkTitle = rgb 0.10 0.16 0.24
      inkSub   = rgb 0.36 0.42 0.50
  aLo  <- shapeText (defaultTextSpec { textSizePt = 6.8 }) loTxt >>= assetGlyphRun inkTick
  aHi  <- shapeText (defaultTextSpec { textSizePt = 6.8 }) hiTxt >>= assetGlyphRun inkTick
  aTit <- shapeText (defaultTextSpec { textSizePt = 9.0 }) titleTxt >>= assetGlyphRun inkTitle
  aSub <- shapeText (defaultTextSpec { textSizePt = 7.2 }) subTxt >>= assetGlyphRun inkSub
  let x0 = 198.0
      y0 = 24.0
      bw = 7.5
      bh = 108.0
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
            (Just (evalColormap pal ((fromIntegral i + 0.5) / fromIntegral nSegs)))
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
      loW = scaledW tickH aLo
      hiW = scaledW tickH aHi
      loX = min (221.0 - loW) (x0 + bw * 0.5 - loW * 0.5)
      hiX = min (221.0 - hiW) (x0 + bw * 0.5 - hiW * 0.5)
  pure $ Overlay2DLayer
    Nothing
    FillNonZero
    1.0
    (map OverlayPath (rects ++ [frame]) ++ map OverlayStamp
    [ StampedAsset2D 12.0 175.0 (min 185.0 (scaledW 9.5 aTit)) 9.5 aTit (Just inkTitle)
    , StampedAsset2D 12.0 163.0 (min 185.0 (scaledW 7.2 aSub)) 7.2 aSub (Just inkSub)
    , StampedAsset2D loX (y0 - 11.0) loW tickH aLo (Just inkTick)
    , StampedAsset2D hiX (y0 + bh + 4.0) hiW tickH aHi (Just inkTick)
    ])

buildDemo :: Draw ()
buildDemo = do
  let vp = Viewport 225.0 195.0
      visSil = strokeSolid (withAlpha 0.85 (rgb 0.16 0.20 0.28)) 0.75
      hidSil = strokeDashed (withAlpha 0.45 (rgb 0.24 0.30 0.40)) 0.45 2.4 2.0

  -- Panel 1: Curve3D ColorFunction (height-colored spherical spiral with HLR hidden dashed gradient)
  sph <- meshSphere (SphereSpec (0.0, 0.0, 0.0) 0.96 60 40)
  let sphMat = MaterialSpec
        { matBaseColor      = withAlpha 0.58 (rgb 0.80 0.86 0.93)
        , matBackColor      = Nothing
        , matSpecular       = 0.28
        , matShininess      = 24.0
        , matCreaseAngleDeg = 30.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      spiral = sampleCurve sphericalSpiral (-0.98, 0.98) 240
      spiralColFn (_, _, z) _ = evalColormap Turbo ((z + 1.06) / 2.12)
      visCurve = strokeSolid (rgb 0.0 0.0 0.0) 1.85
      hidCurve = Just (strokeDashed (withAlpha 0.50 (rgb 0.0 0.0 0.0)) 1.25 2.8 2.2)
  ov1 <- colorbarOverlay Turbo "-z" "+z" "Curve3D ColorFunction" "Spherical spiral (Turbo + HLR)"
  let sc1 = mempty
        { sceneMeshes     = [MeshNode sph idMat4 sphMat (SilhouetteSpec (Just visSil) (Just hidSil))]
        , sceneCurves     = [colorFunctionCurve spiralColFn visCurve hidCurve spiral]
        , sceneOverlays2d = [ov1]
        }
      view1 = ViewSpec
        (CameraSpec (3.9, 3.5, 2.0) (0.18, 0.0, 0.06) 34.0 Nothing Nothing Nothing)
        (LightingSpec (1.4, 1.3, 2.3) 0.38 0.62)
        defaultRender
        Nothing
  p1 <- renderScene view1 vp sc1

  -- Panel 2: Combined Surface ColorFunction (Plasma) + Curve ColorFunction (Viridis)
  waveM <- paramSurfaceWithScalar Plasma
    waveSurf
    waveZ
    (-1.55, 1.55) (-1.55, 1.55) (52, 52) (False, False)
  let surfMat = sphMat
        { matBaseColor    = withAlpha 0.94 (rgb 1.0 1.0 1.0)
        , matSpecular     = 0.20
        , matTransparency = PerFacet
        }
      orbitC = sampleCurve waveOrbit (0.0, 2.0 * pi) 200
      orbitColFn _ t = evalColormap Viridis t
      visOrb = strokeSolid (rgb 0.0 0.0 0.0) 2.10
      hidOrb = Just (strokeDashed (withAlpha 0.50 (rgb 0.0 0.0 0.0)) 1.30 2.6 2.0)
  ov2 <- colorbarOverlay Plasma "min z" "max z" "Surface + Curve ColorFunction" "Plasma surface + Viridis trajectory"
  let sc2 = mempty
        { sceneMeshes     = [MeshNode waveM idMat4 surfMat (SilhouetteSpec (Just visSil) Nothing)]
        , sceneCurves     = [colorFunctionCurve orbitColFn visOrb hidOrb orbitC]
        , sceneOverlays2d = [ov2]
        }
      view2 = ViewSpec
        (CameraSpec (4.5, 4.1, 3.2) (0.24, 0.0, 0.14) 34.0 Nothing Nothing Nothing)
        (LightingSpec (1.3, 1.4, 2.5) 0.46 0.54)
        defaultRender
        Nothing
  p2 <- renderScene view2 vp sc2

  let page = hcat [p1, strutX 12.0, p2]
  void (shipoutPdf "review/phase39_colorfunction_demo.pdf" (PdfSpec PdfOutlines Nothing) page)
  shipoutSvg "review/phase39_colorfunction_demo.svg" page

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  res <- runMathDraw sock buildDemo
  case res of
    Right () -> putStrLn "Rendered review/phase39_colorfunction_demo.pdf and .svg"
    Left err -> do
      putStrLn ("Phase39ColorFunctionDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
