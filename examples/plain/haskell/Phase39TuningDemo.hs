module Main (main, renderPreview) where

import Data.Maybe (fromMaybe)
import MathDraw.Plain
import System.Directory (createDirectoryIfMissing)
import System.Environment (getArgs, lookupEnv)
import System.Exit (exitFailure)
import System.FilePath (takeDirectory)

cobalt :: Color
cobalt = rgb 0.18 0.42 0.72

coral :: Color
coral = rgb 0.90 0.42 0.36

panelLighting :: LightingSpec
panelLighting = LightingSpec (1.2, 1.4, 2.2) 0.36 0.64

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
      revOpts = RevolveSpec True True
  -- Intentionally pass 3*pi (> 2*pi) to exercise automatic full-turn clamping & periodic V-seam.
  torus <- meshRevolve revOpts torusProf (0.0, 3.0 * pi) 48
  innerRing <- meshCone (ConeSpec (0.0, 0.0, -0.55) 0.52 0.0 1.10 36 8 True 1.0e-5)

  let glossyMat = defaultMaterial
        |> withBaseColor (withAlpha 0.96 cobalt)
        |> withSpecular 0.55
        |> withShading Gouraud
        |> (\m -> m { matShininess = 96.0, matCreaseAngleDeg = 55.0 })
      coneMat = defaultMaterial
        |> withBaseColor (rgba 0.92 0.64 0.16 0.65)
        |> withSpecular 0.35
        |> withShading Gouraud
        |> (\m -> m { matShininess = 48.0, matCreaseAngleDeg = 20.0 })
      torusSil = silBoth
        (strokeSolid (rgb 0.07 0.14 0.28) 0.78)
        (strokeDashed (rgb 0.82 0.93 1.00) 0.85 2.1 1.9)
      coneSil = silSolid (strokeSolid (rgb 0.38 0.20 0.05) 0.72)
      cam = CameraSpec (4.6, -4.2, 2.8) (0.0, 0.0, 0.0) 34.0 Nothing Nothing Nothing
        |> withClip 0.1 120.0
      titleInk = rgb 0.10 0.14 0.22

  titleLbl <- assetText (TextLayoutSpec (AssetFlattenSpec 12 0.15) Nothing) "revolveWith + shininess=96" 9.0 titleInk
  let (tw, th) = assetSizePt titleLbl
      scene = mconcat
        [ meshNode torus glossyMat torusSil
        , meshNode innerRing coneMat coneSil
        , labelNode (Label3D (0.0, 0.0, 1.05) (-52.0, 8.0) titleLbl tw th (Just titleInk))
        ]
      view = defaultView
        |> withCamera cam
        |> withLighting panelLighting
        |> withRender (defaultRender { outlineVisibility = HiddenLine })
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

  let closedMat = defaultMaterial
        |> withBaseColor (rgba 0.16 0.64 0.44 0.95)
        |> withSpecular 0.34
        |> withShading Gouraud
        |> (\m -> m { matShininess = 40.0, matCreaseAngleDeg = 35.0 })
      openMat = defaultMaterial
        |> withBaseColor (withAlpha 0.95 coral)
        |> withSpecular 0.30
        |> withShading Gouraud
        |> (\m -> m { matCreaseAngleDeg = 28.0 })
      closedSil = silSolid (strokeSolid (rgb 0.06 0.26 0.16) 0.72)
      openSil   = silSolid (strokeSolid (rgb 0.42 0.12 0.10) 0.72)
      cam = CameraSpec (4.8, -4.6, 3.0) (0.0, 0.0, 0.0) 34.0 Nothing Nothing Nothing
        |> withClip 0.15 180.0
      scene = mconcat
        [ meshNodeAt (matTranslate (-0.95, 0.0, 0.25)) knotClosed closedMat closedSil
        , meshNodeAt (matTranslate (1.05, 0.0, -0.15)) arcCapped openMat openSil
        ]
      view = defaultView |> withCamera cam |> withLighting panelLighting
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

  let surfMat = defaultMaterial
        |> withBaseColor (withAlpha 0.96 white)
        |> withSpecular 0.16
        |> withShading Gouraud
        |> (\m -> m { matCreaseAngleDeg = 35.0 })
      surfSil = silSolid (strokeSolid (rgb 0.15 0.14 0.22) 0.60)
      cam = CameraSpec (5.4, -5.0, 3.6) (0.0, 0.0, 0.0) 35.0 Nothing Nothing Nothing
      borderlessTuning = defaultTuning
        { tunPanelBorderWidthPt = 0.0
        , tunAntiSeamBevelPt    = 0.22
        }
      scene = mconcat
        [ meshNodeAt (matTranslate (-1.55, 0.0, 0.0)) surfHi surfMat surfSil
        , meshNodeAt (matTranslate (1.55, 0.0, 0.0)) surfLo surfMat surfSil
        ]
      view = defaultView
        |> withCamera cam
        |> withLighting panelLighting
        |> withTuning (Just borderlessTuning)
  renderScene view (Viewport 230.0 190.0) scene

-- Panel 4: meshBool with crease + assetSvgPath + custom silhouette & HLR TuningSpec.
buildCreaseBoolPanel :: Draw Box2D
buildCreaseBoolPanel = do
  sp <- meshSphere (SphereSpec (0.0, 0.0, 0.0) 1.35 44 28)
  cy <- meshCylinder (CylinderSpec (0.45, 0.0, 0.0) 0.68 (-1.8) 1.8 40 10 True)
  carved <- meshBool (BoolSpec SolverManifold 22.0) BoolDifference sp cy

  let starD = "M 0 -10 L 3 -3 L 10 -3 L 4 2 L 6 10 L 0 5 L -6 10 L -4 2 L -10 -3 L -3 -3 Z"
  badge <- assetSvgPath
    (AssetFlattenSpec 18 0.25)
    starD
    (Just (rgb 0.92 0.65 0.12))
    (Just (strokeSolid (rgb 0.22 0.14 0.04) 1.0))

  let carvedMat = defaultMaterial
        |> withBaseColor (rgba 0.34 0.62 0.88 0.94)
        |> withSpecular 0.30
        |> withShading Gouraud
        |> (\m -> m { matShininess = 36.0, matCreaseAngleDeg = 22.0 })
      carvedSil = silBoth
        (strokeSolid (rgb 0.08 0.16 0.30) 0.80)
        (strokeDashed (rgb 0.42 0.50 0.62) 0.55 2.4 1.8)
      cam = CameraSpec (4.6, -4.0, 2.6) (0.0, 0.0, 0.0) 34.0 Nothing Nothing Nothing
      fineTuning = defaultTuning
        { tunSilCornerSplitDeg = 30.0
        , tunSilSimplifyPt     = 0.20
        , tunHlrRayBias        = 0.0020
        }
      scene = mconcat
        [ meshNode carved carvedMat carvedSil
        , marker3dNode (Marker3D (0.45, 0.0, 1.45) badge 16.0 16.0 Nothing False)
        ]
      view = defaultView
        |> withCamera cam
        |> withLighting panelLighting
        |> withTuning (Just fineTuning)
  renderScene view (Viewport 230.0 190.0) scene

buildTuningDemo :: FilePath -> FilePath -> Draw ()
buildTuningDemo outPdf outSvg = do
  p1 <- buildRevolveGlossPanel
  p2 <- buildSweepClosurePanel
  p3 <- buildFixedColormapPanel
  p4 <- buildCreaseBoolPanel
  let page = grid2D 12.0 12.0 [[p1, p2], [p3, p4]]
  shipoutPdf outPdf Nothing page
  shipoutSvg outSvg page

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  res <- runMathDrawDefault $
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
