module Main (main, renderPreview) where

import Control.Arrow ((>>>))
import MathDraw.Core
import MathDraw.Core.Dual (constD)
import System.Environment (getArgs, lookupEnv)
import System.Exit (exitFailure)

-- Panel 1: Closed-profile revolveWith (clamp_full_turn + closed_v) + glossy shininess & creaseAngle.
buildRevolveGlossPanel :: Draw Diagram2D
buildRevolveGlossPanel = do
  let n = 28 :: Int
      torusProf =
        [ let a = 2.0 * pi * fromIntegral i / fromIntegral n
          in (1.35 + 0.45 * cos a, 0.45 * sin a)
        | i <- [0 .. n]
        ]
      revOpts = defaultRevolve
        { revolveClampFull = True
        , revolveClosedV   = True
        }
  -- Intentionally pass 3*pi (> 2*pi) to exercise automatic full-turn clamping & periodic V-seam.
  torus <- revolveWith revOpts torusProf (0.0, 3.0 * pi) 48
  innerRing <- cone defaultCone { coneCenter = (0.0, 0.0, -0.55), coneBottomRadius = 0.52, coneTopRadius = 0.0, coneHeight = 1.10, coneUSegs = 36, coneVSegs = 8, coneApexEpsRatio = 1.0e-5 }

  let glossyMat = defaultMaterial
        { matBaseColor = withAlpha 0.96 cobalt
        , matSpecular  = 0.55
        }
        |> shininess 96.0
        |> creaseAngle 55.0
      coneMat = defaultMaterial
        { matBaseColor = Color 0.92 0.64 0.16 0.65
        , matSpecular  = 0.35
        }
        |> shininess 48.0
        |> creaseAngle 20.0
      torusStyle =
        material glossyMat
          >>> transparency PerSheetGroup
          >>> shading Gouraud
          >>> silhouette (stroke (rgb 0.07 0.14 0.28) |> strokeWidthPt 0.78)
          >>> hiddenSilhouette (strokeDashed (rgb 0.82 0.93 1.00) 0.85 2.1 1.9)
      coneStyle =
        material coneMat
          >>> transparency PerSheetGroup
          >>> shading Gouraud
          >>> silhouette (stroke (rgb 0.38 0.20 0.05) |> strokeWidthPt 0.72)
      cam = defaultCamera
        { camEye    = (4.6, -4.2, 2.8)
        , camTarget = (0.0, 0.0, 0.0)
        , camFovDeg = 34.0
        }

  titleLbl <- textLayoutWith defaultTextLayout { textFlatten = defaultAssetFlatten { flattenCurveSteps = 12 } }
    "revolveWith + shininess=96"
    9.0

  ( meshNode torus |> torusStyle
    <> meshNode innerRing |> coneStyle
    <> label3dAt (0.0, 0.0, 1.05) (-52.0, 8.0) (assetHeightPt titleLbl) (Just (rgb 0.10 0.14 0.22)) titleLbl
    )
    |> lighting defaultLighting
    |> camera cam
    |> cameraClip (0.1, 120.0)
    |> renderWith (defaultRender { outlineVisibility = HiddenLine }) (viewport 230.0 190.0)

-- Panel 2: Explicit sweepClosed override (Just True seamless loop vs Just False capped open loop).
buildSweepClosurePanel :: Draw Diagram2D
buildSweepClosurePanel = do
  let loopSpine = curve3d
        (\u ->
          let a = constD (2.0 * pi) * u
          in ( constD 0.95 * cos a + constD 0.35 * cos (constD 2.0 * a)
             , constD 0.95 * sin a - constD 0.35 * sin (constD 2.0 * a)
             , constD 0.42 * sin (constD 3.0 * a)
             )
        )
        (0.0, 1.0)
        84
      arcSpine = curve3d
        (\u ->
          let a = constD (1.55 * pi) * u - constD (0.75 * pi)
          in ( constD 0.85 * cos a
             , constD 0.85 * sin a
             , constD 0.45 * (u - constD 0.5)
             )
        )
        (0.0, 1.0)
        48
      closedOpts = defaultSweep
        { sweepCap        = True
        , sweepClosed     = Just True
        , sweepClosureEps = 1.0e-3
        }
      openOpts = defaultSweep
        { sweepCap        = True
        , sweepClosed     = Just False
        , sweepClosureEps = 1.0e-5
        }
  knotClosed <- loopSpine |> sweep (circle2d 0.15 18) closedOpts
  arcCapped  <- arcSpine  |> sweep (circle2d 0.14 18) openOpts

  let closedStyle =
        material (defaultMaterial { matBaseColor = Color 0.16 0.64 0.44 0.95, matSpecular = 0.34 } |> shininess 40.0)
          >>> transparency PerSheetGroup
          >>> shading Gouraud
          >>> silhouette (stroke (rgb 0.06 0.26 0.16) |> strokeWidthPt 0.72)
      openStyle =
        material (defaultMaterial { matBaseColor = withAlpha 0.95 coral, matSpecular = 0.30 } |> creaseAngle 28.0)
          >>> transparency PerSheetGroup
          >>> shading Gouraud
          >>> silhouette (stroke (rgb 0.42 0.12 0.10) |> strokeWidthPt 0.72)
      cam = defaultCamera
        { camEye    = (4.8, -4.6, 3.0)
        , camTarget = (0.0, 0.0, 0.0)
        , camFovDeg = 34.0
        }

  ( meshNode (translate3d (-0.95, 0.0, 0.25) knotClosed) |> closedStyle
    <> meshNode (translate3d (1.05, 0.0, -0.15) arcCapped) |> openStyle
    )
    |> lighting defaultLighting
    |> camera cam
    |> cameraClip (0.15, 180.0)
    |> renderWith defaultRender (viewport 230.0 190.0)

-- Panel 3: Fixed scalar domain colormap + borderless TuningSpec (panelBorderWidthPt = 0).
buildFixedColormapPanel :: Draw Diagram2D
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
      shared = ScalarSpec Plasma (FixedRange (-1) 1)
  surfHi <- paramSurfaceWithScalar shared waveHi scalarHi (-1.5, 1.5) (-1.5, 1.5) (26, 26) (False, False)
  surfLo <- paramSurfaceWithScalar shared waveLo scalarLo (-1.5, 1.5) (-1.5, 1.5) (26, 26) (False, False)

  let surfStyle =
        material (defaultMaterial { matBaseColor = Color 1.0 1.0 1.0 0.96, matSpecular = 0.16 })
          >>> transparency PerSheetGroup
          >>> shading Gouraud
          >>> silhouette (stroke (rgb 0.15 0.14 0.22) |> strokeWidthPt 0.60)
      cam = defaultCamera
        { camEye    = (5.4, -5.0, 3.6)
        , camTarget = (0.0, 0.0, 0.0)
        , camFovDeg = 35.0
        }
      borderlessTuning = defaultTuning
        { tunPanelBorderWidthPt = 0.0
        , tunAntiSeamBevelPt    = 0.22
        }

  ( meshNode (translate3d (-1.55, 0.0, 0.0) surfHi) |> surfStyle
    <> meshNode (translate3d (1.55, 0.0, 0.0) surfLo) |> surfStyle
    )
    |> lighting defaultLighting
    |> camera cam
    |> tuning borderlessTuning
    |> renderWith defaultRender (viewport 230.0 190.0)

-- Panel 4: boolOpWithCrease + svgPathWith + custom silhouette & HLR TuningSpec.
buildCreaseBoolPanel :: Draw Diagram2D
buildCreaseBoolPanel = do
  let sp = sphere defaultSphere { sphCenter = (0.0, 0.0, 0.0), sphRadius = 1.35, sphUSegs = 44, sphVSegs = 28 }
      cy = cylinder defaultCylinder { cylCenter = (0.45, 0.0, 0.0), cylRadius = 0.68, cylZMin = -1.8, cylZMax = 1.8, cylUSegs = 40, cylVSegs = 10 }
  carved <- boolOpWith (BoolSpec SolverManifold 22) BoolDifference sp cy

  let starD = "M 0 -10 L 3 -3 L 10 -3 L 4 2 L 6 10 L 0 5 L -6 10 L -4 2 L -10 -3 L -3 -3 Z"
  badge <- svgPathWith
    defaultAssetFlatten { flattenCurveSteps = 18, flattenMiterMinCos = 0.25 }
    starD
    (Just (rgb 0.92 0.65 0.12))
    (Just (stroke (rgb 0.22 0.14 0.04) |> strokeWidthPt 1.0))

  let carvedStyle =
        material (defaultMaterial { matBaseColor = Color 0.34 0.62 0.88 0.94, matSpecular = 0.30 } |> creaseAngle 22.0 |> shininess 36.0)
          >>> transparency PerSheetGroup
          >>> shading Gouraud
          >>> silhouette (stroke (rgb 0.08 0.16 0.30) |> strokeWidthPt 0.80)
          >>> hiddenSilhouette (stroke (rgb 0.42 0.50 0.62) |> strokeWidthPt 0.55 |> dashed 1.2)
      cam = defaultCamera
        { camEye    = (4.6, -4.0, 2.6)
        , camTarget = (0.0, 0.0, 0.0)
        , camFovDeg = 34.0
        }
      fineTuning = defaultTuning
        { tunSilCornerSplitDeg = 30.0
        , tunSilSimplifyPt     = 0.20
        , tunHlrRayBias        = 0.0020
        }

  ( meshNode carved |> carvedStyle
    <> marker3d (0.45, 0.0, 1.45) badge 16.0 16.0 Nothing False
    )
    |> lighting defaultLighting
    |> camera cam
    |> tuning fineTuning
    |> renderWith defaultRender (viewport 230.0 190.0)

buildTuningDemo :: FilePath -> FilePath -> Draw ()
buildTuningDemo outPdf outSvg = do
  p1 <- buildRevolveGlossPanel
  p2 <- buildSweepClosurePanel
  p3 <- buildFixedColormapPanel
  p4 <- buildCreaseBoolPanel
  let topRow = p1 ||| strutX 12.0 ||| p2
      botRow = p3 ||| strutX 12.0 ||| p4
      page   = topRow === strutY 12.0 === botRow
  outputPdf outPdf page
  outputSvg outSvg page

renderPreview :: IO ()
renderPreview = do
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
  defaultSocket <- maybe "/tmp/mathdraw-daemon.sock" id <$> lookupEnv "MATHDRAW_SOCKET"
  let (sockPath, outPdf, outSvg) = case args of
        [s, p, g] -> (s, p, g)
        [s, p]    -> (s, p, "review/phase39_tuning_demo.svg")
        _         -> (defaultSocket, "review/phase39_tuning_demo.pdf", "review/phase39_tuning_demo.svg")
  res <- runMathDraw sockPath (buildTuningDemo outPdf outSvg)
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () ->
      putStrLn ("Generated Phase 3.9 tuning override demo: " ++ outPdf ++ ", " ++ outSvg)
