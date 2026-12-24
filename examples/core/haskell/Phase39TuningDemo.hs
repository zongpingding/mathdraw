module Main (main, renderPreview) where

import Control.Monad (void)
import Data.Maybe (fromMaybe)
import MathDraw.Core
import MathDraw.Core.Dual (Dual, constD, evalSurfaceWithNormal, evalWithDeriv)
import MathDraw.Core.Tuning (TuningSpec (..))
import System.Directory (createDirectoryIfMissing)
import System.Environment (getArgs, lookupEnv)
import System.Exit (exitFailure)
import System.FilePath (takeDirectory)

identityMat4 :: Mat4
identityMat4 =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , 0.0, 0.0, 0.0, 1.0
  ]

translateMat4 :: Vec3 -> Mat4
translateMat4 (tx, ty, tz) =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , tx,  ty,  tz,  1.0
  ]

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

withAlpha :: Double -> Color -> Color
withAlpha a (Color r g b _) = Color r g b a

cobalt :: Color
cobalt = rgb 0.18 0.42 0.72

coral :: Color
coral = rgb 0.90 0.42 0.36

strokeSolid :: Color -> Double -> StrokeStyle
strokeSolid c w = StrokeStyle c w [] JoinRound CapRound 4

strokeDashed :: Color -> Double -> Double -> Double -> StrokeStyle
strokeDashed c w d g = StrokeStyle c w [d, g] JoinRound CapRound 4

defaultLightingSpec :: LightingSpec
defaultLightingSpec = LightingSpec (1.2, 1.4, 2.2) 0.36 0.64

defaultRenderSpec :: RenderSpec
defaultRenderSpec = RenderSpec HiddenLine OpaqueOnly Nothing Nothing

defaultTuningSpec :: TuningSpec
defaultTuningSpec = TuningSpec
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

sampleCurve :: (Dual -> (Dual, Dual, Dual)) -> (Double, Double) -> Int -> Curve3D
sampleCurve f (t0, t1) n =
  let pairs =
        [ evalWithDeriv f (t0 + (t1 - t0) * fromIntegral i / fromIntegral n)
        | i <- [0 .. n]
        ]
  in Curve3D (map fst pairs) (map snd pairs)

circle2d :: Double -> Int -> Profile2D
circle2d r n =
  ClosedProfile
    [ let a = 2.0 * pi * fromIntegral i / fromIntegral n
      in (r * cos a, r * sin a)
    | i <- [0 .. n - 1]
    ]

plasmaRgb :: Double -> (Double, Double, Double)
plasmaRgb rawT =
  let t = max 0.0 (min 1.0 rawT)
      lerp3 (r0, g0, b0) (r1, g1, b1) u =
        (r0 + u * (r1 - r0), g0 + u * (g1 - g0), b0 + u * (b1 - b0))
      c0 = (0.050, 0.030, 0.528)
      c1 = (0.494, 0.012, 0.658)
      c2 = (0.798, 0.280, 0.470)
      c3 = (0.973, 0.586, 0.254)
      c4 = (0.940, 0.975, 0.131)
  in if t < 0.25 then lerp3 c0 c1 (t / 0.25)
     else if t < 0.50 then lerp3 c1 c2 ((t - 0.25) / 0.25)
     else if t < 0.75 then lerp3 c2 c3 ((t - 0.50) / 0.25)
     else lerp3 c3 c4 ((t - 0.75) / 0.25)

buildParamScalarMesh
  :: (Dual -> Dual -> (Dual, Dual, Dual))
  -> (Double -> Double -> Double)
  -> (Double, Double)
  -> (Double, Double)
  -> (Double, Double)
  -> (Int, Int)
  -> (Bool, Bool)
  -> Draw Mesh3D
buildParamScalarMesh surfFn scalarFn (sMin, sMax) (u0, u1) (v0, v1) (uSegs, vSegs) (uPer, vPer) = do
  let uCount = uSegs + 1
      vCount = vSegs + 1
      uvs =
        [ ( u0 + (u1 - u0) * fromIntegral iu / fromIntegral uSegs
          , v0 + (v1 - v0) * fromIntegral iv / fromIntegral vSegs
          )
        | iv <- [0 .. vSegs]
        , iu <- [0 .. uSegs]
        ]
      pn = [evalSurfaceWithNormal surfFn u v | (u, v) <- uvs]
      grid = ParamGridSpec
        { paramUCount    = uCount
        , paramVCount    = vCount
        , paramURange    = (u0, u1)
        , paramVRange    = (v0, v1)
        , paramPoints    = map fst pn
        , paramNormals   = map snd pn
        , paramUPeriodic = uPer
        , paramVPeriodic = vPer
        }
      spanS = if abs (sMax - sMin) <= 1.0e-12 then 1.0 else sMax - sMin
      cols = [plasmaRgb ((scalarFn u v - sMin) / spanS) | (u, v) <- uvs]
  m <- meshParamSurface grid
  meshSetVertexColors cols m

-- Panel 1: Closed-profile meshRevolve (clamp_full_turn + closed_v) + glossy shininess & creaseAngle.
buildRevolveGlossPanel :: Draw Box2D
buildRevolveGlossPanel = do
  let n = 28 :: Int
      torusProf =
        [ let a = 2.0 * pi * fromIntegral i / fromIntegral n
          in (1.35 + 0.45 * cos a, 0.45 * sin a)
        | i <- [0 .. n]
        ]
      revOpts = RevolveSpec True True False
  -- Intentionally pass 3*pi (> 2*pi) to exercise automatic full-turn clamping & periodic V-seam.
  torus <- meshRevolve revOpts torusProf (0.0, 3.0 * pi) 48
  innerRing <- meshCone (ConeSpec (0.0, 0.0, -0.55) 0.52 0.0 1.10 36 8 True 1.0e-5)

  let glossyMat = MaterialSpec
        { matBaseColor      = withAlpha 0.96 cobalt
        , matBackColor      = Nothing
        , matSpecular       = 0.55
        , matShininess      = 96.0
        , matCreaseAngleDeg = 55.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      coneMat = MaterialSpec
        { matBaseColor      = Color 0.92 0.64 0.16 0.65
        , matBackColor      = Nothing
        , matSpecular       = 0.35
        , matShininess      = 48.0
        , matCreaseAngleDeg = 20.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      torusSil = SilhouetteSpec
        (Just (strokeSolid (rgb 0.07 0.14 0.28) 0.78))
        (Just (strokeDashed (rgb 0.82 0.93 1.00) 0.85 2.1 1.9))
      coneSil = SilhouetteSpec
        (Just (strokeSolid (rgb 0.38 0.20 0.05) 0.72))
        Nothing
      cam = CameraSpec (4.6, -4.2, 2.8) (0.0, 0.0, 0.0) 34.0 Nothing (Just 0.1) (Just 120.0)
      ink = rgb 0.10 0.14 0.22

  titleLbl <- shapeText ((TextSpec (FontSpec BundledFont 0 []) (ShapingSpec [] Nothing Nothing Nothing) 10) { textSizePt = 9.0 }) "revolveWith + shininess=96" >>= assetGlyphRun ink
  let (tw, th) = assetSizePt titleLbl
      scene = Scene3D
        { sceneMeshes =
            [ MeshNode torus     identityMat4 glossyMat torusSil
            , MeshNode innerRing identityMat4 coneMat   coneSil
            ]
        , sceneCurves     = []
        , sceneWrapped    = []
        , sceneLabels     = [Label3D (0.0, 0.0, 1.05) (-52.0, 8.0) titleLbl tw th (Just ink)]
        , sceneMarkers3d  = []
        , sceneOverlays2d = []
        }
      view = ViewSpec cam defaultLightingSpec (RenderSpec HiddenLine HiddenLine Nothing Nothing) Nothing
  renderScene view (Viewport 230.0 190.0) scene

-- Panel 2: Explicit sweepClosed override (Just True seamless loop vs Just False capped open loop).
buildSweepClosurePanel :: Draw Box2D
buildSweepClosurePanel = do
  let loopSpine = sampleCurve
        (\u ->
          let a = constD (2.0 * pi) * u
          in ( constD 0.95 * cos a + constD 0.35 * cos (constD 2.0 * a)
             , constD 0.95 * sin a - constD 0.35 * sin (constD 2.0 * a)
             , constD 0.42 * sin (constD 3.0 * a)
             )
        )
        (0.0, 1.0)
        84
      arcSpine = sampleCurve
        (\u ->
          let a = constD (1.55 * pi) * u - constD (0.75 * pi)
          in ( constD 0.85 * cos a
             , constD 0.85 * sin a
             , constD 0.45 * (u - constD 0.5)
             )
        )
        (0.0, 1.0)
        48
      closedOpts = SweepSpec True (Just True) 1.0e-3
      openOpts   = SweepSpec True (Just False) 1.0e-5
  knotClosed <- meshSweep closedOpts (circle2d 0.15 18) loopSpine
  arcCapped  <- meshSweep openOpts   (circle2d 0.14 18) arcSpine

  let closedMat = MaterialSpec
        { matBaseColor      = Color 0.16 0.64 0.44 0.95
        , matBackColor      = Nothing
        , matSpecular       = 0.34
        , matShininess      = 40.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      openMat = MaterialSpec
        { matBaseColor      = withAlpha 0.95 coral
        , matBackColor      = Nothing
        , matSpecular       = 0.30
        , matShininess      = 24.0
        , matCreaseAngleDeg = 28.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      closedSil = SilhouetteSpec (Just (strokeSolid (rgb 0.06 0.26 0.16) 0.72)) Nothing
      openSil   = SilhouetteSpec (Just (strokeSolid (rgb 0.42 0.12 0.10) 0.72)) Nothing
      cam = CameraSpec (4.8, -4.6, 3.0) (0.0, 0.0, 0.0) 34.0 Nothing (Just 0.15) (Just 180.0)
      scene = mempty
        { sceneMeshes =
            [ MeshNode knotClosed (translateMat4 (-0.95, 0.0, 0.25)) closedMat closedSil
            , MeshNode arcCapped  (translateMat4 (1.05, 0.0, -0.15)) openMat   openSil
            ]
        }
      view = ViewSpec cam defaultLightingSpec defaultRenderSpec Nothing
  renderScene view (Viewport 230.0 190.0) scene

-- Panel 3: Fixed scalar domain colormap + borderless TuningSpec (panelBorderWidthPt = 0).
buildFixedColormapPanel :: Draw Box2D
buildFixedColormapPanel = do
  let waveHi u v =
        let r2 = u * u + v * v
        in (u, v, constD 0.95 * cos (constD 1.8 * sqrt (r2 + constD 0.04)) * exp (constD (-0.35) * r2))
      waveLo u v =
        let r2 = u * u + v * v
        in (u, v, constD 0.40 * cos (constD 1.8 * sqrt (r2 + constD 0.04)) * exp (constD (-0.35) * r2))
      scalarHi u v =
        let r2 = u * u + v * v
        in 0.95 * cos (1.8 * sqrt (r2 + 0.04)) * exp (-0.35 * r2)
      scalarLo u v =
        let r2 = u * u + v * v
        in 0.40 * cos (1.8 * sqrt (r2 + 0.04)) * exp (-0.35 * r2)
  surfHi <- buildParamScalarMesh waveHi scalarHi (-1.0, 1.0) (-1.5, 1.5) (-1.5, 1.5) (26, 26) (False, False)
  surfLo <- buildParamScalarMesh waveLo scalarLo (-1.0, 1.0) (-1.5, 1.5) (-1.5, 1.5) (26, 26) (False, False)

  let surfMat = MaterialSpec
        { matBaseColor      = Color 1.0 1.0 1.0 0.96
        , matBackColor      = Nothing
        , matSpecular       = 0.16
        , matShininess      = 24.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      surfSil = SilhouetteSpec (Just (strokeSolid (rgb 0.15 0.14 0.22) 0.60)) Nothing
      cam = CameraSpec (5.4, -5.0, 3.6) (0.0, 0.0, 0.0) 35.0 Nothing Nothing Nothing
      borderlessTuning = defaultTuningSpec
        { tunPanelBorderWidthPt = 0.0
        , tunAntiSeamBevelPt    = 0.22
        }
      scene = mempty
        { sceneMeshes =
            [ MeshNode surfHi (translateMat4 (-1.55, 0.0, 0.0)) surfMat surfSil
            , MeshNode surfLo (translateMat4 (1.55, 0.0, 0.0))  surfMat surfSil
            ]
        }
      view = ViewSpec cam defaultLightingSpec defaultRenderSpec (Just borderlessTuning)
  renderScene view (Viewport 230.0 190.0) scene

-- Panel 4: meshBool with crease + assetSvgPath + custom silhouette & HLR TuningSpec.
buildCreaseBoolPanel :: Draw Box2D
buildCreaseBoolPanel = do
  sp <- meshSphere (SphereSpec (0.0, 0.0, 0.0) 1.35 44 28)
  cy <- meshCylinder (CylinderSpec (0.45, 0.0, 0.0) 0.68 (-1.8) 1.8 40 10 True)
  carved <- meshBool (BoolSpec SolverManifold 22.0) BoolDifference sp cy

  let starD = "M 0 -10 L 3 -3 L 10 -3 L 4 2 L 6 10 L 0 5 L -6 10 L -4 2 L -10 -3 L -3 -3 Z"
  badge <- assetSvgPath
    (AssetFlattenSpec 18)
    starD
    (Just (rgb 0.92 0.65 0.12))
    (Just (strokeSolid (rgb 0.22 0.14 0.04) 1.0))

  let carvedMat = MaterialSpec
        { matBaseColor      = Color 0.34 0.62 0.88 0.94
        , matBackColor      = Nothing
        , matSpecular       = 0.30
        , matShininess      = 36.0
        , matCreaseAngleDeg = 22.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      carvedSil = SilhouetteSpec
        (Just (strokeSolid (rgb 0.08 0.16 0.30) 0.80))
        (Just (strokeDashed (rgb 0.42 0.50 0.62) 0.55 2.4 1.8))
      cam = CameraSpec (4.6, -4.0, 2.6) (0.0, 0.0, 0.0) 34.0 Nothing Nothing Nothing
      fineTuning = defaultTuningSpec
        { tunSilCornerSplitDeg = 30.0
        , tunSilSimplifyPt     = 0.20
        , tunHlrRayBias        = 0.0020
        }
      scene = mempty
        { sceneMeshes    = [MeshNode carved identityMat4 carvedMat carvedSil]
        , sceneMarkers3d = [Marker3D (0.45, 0.0, 1.45) badge 16.0 16.0 Nothing False]
        }
      view = ViewSpec cam defaultLightingSpec defaultRenderSpec (Just fineTuning)
  renderScene view (Viewport 230.0 190.0) scene

buildTuningDemo :: FilePath -> FilePath -> Draw ()
buildTuningDemo outPdf outSvg = do
  p1 <- buildRevolveGlossPanel
  p2 <- buildSweepClosurePanel
  p3 <- buildFixedColormapPanel
  p4 <- buildCreaseBoolPanel
  let topRow = hcat [p1, strutX 12.0, p2]
      botRow = hcat [p3, strutX 12.0, p4]
      page   = vcat [topRow, strutY 12.0, botRow]
  void (shipoutPdf outPdf (PdfSpec PdfOutlines Nothing) page)
  shipoutSvg outSvg page

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  res <- runMathDraw sock $
    buildTuningDemo "review/phase39_tuning_demo.pdf" "review/phase39_tuning_demo.svg"
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () -> putStrLn "Rendered review/phase39_tuning_demo.{pdf,svg}"

main :: IO ()
main = do
  args <- getArgs
  defaultSocket <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  let (sockPath, outPdf, outSvg) = case args of
        [s, p, g] -> (s, p, g)
        [s, p]    -> (s, p, "review/phase39_tuning_demo.svg")
        _         -> (defaultSocket, "review/phase39_tuning_demo.pdf", "review/phase39_tuning_demo.svg")
  createDirectoryIfMissing True (takeDirectory outPdf)
  createDirectoryIfMissing True (takeDirectory outSvg)
  res <- runMathDraw sockPath (buildTuningDemo outPdf outSvg)
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () ->
      putStrLn ("Generated Phase 3.9 tuning override demo: " ++ outPdf ++ ", " ++ outSvg)
