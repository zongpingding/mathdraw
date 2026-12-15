module Main (main, renderPreview) where

import Control.Arrow ((>>>))
import MathDraw.Core
import MathDraw.Core.Dual (constD)
import System.Environment (getArgs, lookupEnv)
import System.Exit (exitFailure)

buildVivianiPanel :: Draw Diagram2D
buildVivianiPanel = do
  branches <- intersectSurfaces
    (sym "x^2 + y^2 + z^2 == 4")
    (sym "(x - 1)^2 + y^2 == 1")
  _ <- firstBranch branches

  let sph = sphere defaultSphere
      cyl = cylinder defaultCylinder { cylZMin = -2.4, cylZMax = 2.4 }

      sphStyle =
        material defaultMaterial { matBaseColor = withAlpha 0.42 cobalt, matSpecular = 0.25 }
          >>> transparency PerSheetGroup
          >>> shading Gouraud
          >>> silhouette (stroke (Color 0.14 0.28 0.52 0.85) |> strokeWidthPt 0.75)

      cylStyle =
        material defaultMaterial { matBaseColor = Color 0.90 0.52 0.22 0.45, matSpecular = 0.20 }
          >>> transparency PerSheetGroup
          >>> shading Gouraud
          >>> silhouette (stroke (Color 0.55 0.28 0.10 0.80) |> strokeWidthPt 0.65)

      visStroke = stroke crimson |> strokeWidthPt 1.6
      hidStroke = Just (stroke crimson |> withAlphaStroke 0.75 |> strokeWidthPt 1.0 |> dashed 1.15)
      ssiCurves = mconcat [ br |> stroke3d visStroke hidStroke | br <- branches ]

      cam = defaultCamera { camEye = (6.8, -6.2, 3.8), camTarget = (0.2, 0.0, 0.0), camFovDeg = 34.0 }

  ( meshNode sph |> sphStyle
    <> meshNode cyl |> cylStyle
    <> ssiCurves
    )
    |> lighting defaultLighting
    |> camera cam
    |> renderWith defaultRender (viewport 250.0 230.0)

buildSweepPanel :: Draw Diagram2D
buildSweepPanel = do
  let freq  = 1.65 * pi :: Double
      pitch = 1.65 :: Double
      pipeSpine = curve3d
        (\u ->
          let a = constD freq * u
          in (constD (-1.10) + constD 0.80 * sin a, constD 0.90 * cos a, constD pitch * u)
        )
        (-1.0, 1.0)
        72
      ribbonSpine = curve3d
        (\u ->
          let a = constD (1.15 * pi) * u
          in (constD 1.30 + constD 0.52 * cos a, constD 0.62 * sin a, constD 1.85 * u)
        )
        (-1.0, 1.0)
        72

  pipe   <- pipeSpine |> sweep (circle2d 0.24 28) defaultSweep { sweepCap = True }
  ribbon <- ribbonSpine |> sweep (arc2d 0.32 (-pi * 0.42) (pi * 0.42) 12) defaultSweep { sweepCap = False }

  let pipeStyle =
        material defaultMaterial { matBaseColor = Color 0.22 0.56 0.78 1.0, matSpecular = 0.32 }
          >>> transparency PerSheetGroup
          >>> shading Gouraud
          >>> silhouette (stroke (rgb 0.10 0.22 0.34) |> strokeWidthPt 0.75)

      ribbonStyle =
        material defaultMaterial { matBaseColor = withAlpha 0.82 coral, matSpecular = 0.22 }
          >>> transparency PerSheetGroup
          >>> shading Gouraud
          >>> silhouette (stroke (rgb 0.45 0.16 0.14) |> strokeWidthPt 0.65)

      cam = defaultCamera { camEye = (5.7, -5.7, 3.0), camTarget = (0.0, 0.0, 0.0), camFovDeg = 34.0 }

  ( meshNode pipe   |> pipeStyle
    <> meshNode ribbon |> ribbonStyle
    )
    |> lighting defaultLighting
    |> camera cam
    |> renderWith defaultRender (viewport 250.0 230.0)

buildPhase2Demo :: FilePath -> Draw ()
buildPhase2Demo outPdf = do
  leftPanel  <- buildVivianiPanel
  rightPanel <- buildSweepPanel
  outputPdf outPdf (leftPanel ||| strutX 14.0 ||| rightPanel)

-- Zero-argument entry point for ghcid hot-reload: ghcid --test=renderPreview
renderPreview :: IO ()
renderPreview = do
  res <- runMathDrawDefault (buildPhase2Demo "review/phase2_demo.pdf")
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () -> putStrLn "Rendered review/phase2_demo.pdf via mathdraw-daemon"

main :: IO ()
main = do
  args <- getArgs
  defaultSocket <- maybe "/tmp/mathdraw-daemon.sock" id <$> lookupEnv "MATHDRAW_SOCKET"
  let (sockPath, outPdf) = case args of
        [s, o] -> (s, o)
        [o]    -> (defaultSocket, o)
        _      -> (defaultSocket, "review/phase2_demo.pdf")
  res <- runMathDraw sockPath (buildPhase2Demo outPdf)
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () ->
      putStrLn ("Generated Phase 2 EDSL PDF via mathdraw-daemon: " ++ outPdf)
