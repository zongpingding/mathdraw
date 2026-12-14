module Main (main, renderPreview) where

import Control.Arrow ((>>>))
import MathDraw.Core
import MathDraw.Core.Dual (constD)
import System.Environment (getArgs, lookupEnv)
import System.Exit (exitFailure)

buildBooleanAndShadowScene :: Draw (Geometry3D, Scene3D)
buildBooleanAndShadowScene = do
  let sph = sphere defaultSphere { sphRadius = 1.65, sphUSegs = 64, sphVSegs = 40 }
              |> withSolver SolverManifold
      cyl = cylinder defaultCyl
              { cylCenter = (0.45, 0.0, 0.0)
              , cylRadius = 0.78
              , cylZMin   = -2.1
              , cylZMax   = 2.1
              , cylUSegs  = 64
              , cylVSegs  = 8
              }

  drilled <- boolDiff sph cyl

  let floorPlane = planeXY (-2.05)
  orthoShadow   <- drilled |> projectMeshOntoPlane floorPlane
  obliqueShadow <- drilled |> projectMeshAlong floorPlane (0.48, 0.28, -1.0)

  let bodyStyle =
        material defaultMat { matBaseColor = withAlpha 0.88 cobalt, matSpecular = 0.28 }
          >>> transparency PerSheetGroup
          >>> shading Gouraud
          >>> silhouetteBoth
                (stroke (Color 0.08 0.20 0.38 0.95) |> strokeWidthPt 0.85)
                (stroke (Color 0.96 0.86 0.35 0.92) |> strokeWidthPt 0.72 |> dashed 1.15)

      orthoStyle =
        material defaultMat { matBaseColor = Color 0.52 0.58 0.68 0.42, matSpecular = 0.0 }
          >>> transparency PerSheetGroup
          >>> shading Faceted

      obliqueStyle =
        material defaultMat { matBaseColor = Color 0.78 0.48 0.42 0.36, matSpecular = 0.0 }
          >>> transparency PerSheetGroup
          >>> shading Faceted

      cam = defaultCamera
              { camEye    = (6.2, -5.8, 3.6)
              , camTarget = (0.3, 0.0, -0.35)
              , camFovDeg = 34.0
              }

      scene =
        ( meshNode orthoShadow   |> orthoStyle
          <> meshNode obliqueShadow |> obliqueStyle
          <> meshNode drilled       |> bodyStyle
        )
          |> lighting defaultLight
          |> camera cam
  pure (drilled, scene)

buildOrthoHlrPanel :: Draw Diagram2D
buildOrthoHlrPanel = do
  let freq = 1.65 * pi :: Double
      pipeSpine = curve3d
        (\u ->
          let a = constD freq * u
          in (constD (-0.85) + constD 0.75 * sin a, constD 0.85 * cos a, constD 1.55 * u)
        )
        (-1.0, 1.0)
        64
      ribbonSpine = curve3d
        (\u ->
          let a = constD (1.15 * pi) * u
          in (constD 1.05 + constD 0.48 * cos a, constD 0.58 * sin a, constD 1.65 * u)
        )
        (-1.0, 1.0)
        64

  pipe   <- pipeSpine |> sweep (circle2d 0.24 24) defaultSweep { sweepCap = True }
  ribbon <- ribbonSpine |> sweep (arc2d 0.32 (-pi * 0.42) (pi * 0.42) 12) defaultSweep { sweepCap = False }

  let pipeStyle =
        material defaultMat { matBaseColor = Color 0.22 0.56 0.78 0.92, matSpecular = 0.30 }
          >>> transparency PerSheetGroup
          >>> shading Gouraud
          >>> silhouetteBoth
                (stroke (rgb 0.08 0.20 0.32) |> strokeWidthPt 0.80)
                (stroke (Color 0.98 0.92 0.45 0.95) |> strokeWidthPt 0.72 |> dashed 1.10)

      ribbonStyle =
        material defaultMat { matBaseColor = withAlpha 0.84 coral, matSpecular = 0.22 }
          >>> transparency PerSheetGroup
          >>> shading Gouraud
          >>> silhouetteBoth
                (stroke (rgb 0.45 0.16 0.14) |> strokeWidthPt 0.70)
                (stroke (Color 0.98 0.92 0.45 0.92) |> strokeWidthPt 0.68 |> dashed 1.10)

      cam = orthoCamera (5.6, -5.6, 3.2) (0.0, 0.0, 0.0) 2.55

  ( meshNode pipe   |> pipeStyle
    <> meshNode ribbon |> ribbonStyle
    )
    |> lighting defaultLight
    |> camera cam
    |> renderWith defaultRenderOptions (viewport 230.0 205.0)

buildTopDownOrthoPanel :: Geometry3D -> [Curve3DData] -> Draw Diagram2D
buildTopDownOrthoPanel drilled branches = do
  let bodyStyle =
        material defaultMat { matBaseColor = withAlpha 0.72 cobalt, matSpecular = 0.25 }
          >>> transparency PerSheetGroup
          >>> shading Gouraud
          >>> silhouette (stroke (Color 0.08 0.20 0.38 0.95) |> strokeWidthPt 0.85)
      projStroke = stroke crimson |> strokeWidthPt 1.15
      projCurves = mconcat
        [ projectCurveOntoPlane (planeXY 1.75) br |> stroke3d projStroke Nothing
        | br <- branches
        ]
      -- True top-down Z-collinear orthographic camera exercises safe_up_vector fallback.
      cam = orthoCamera (0.0, 0.0, 7.5) (0.0, 0.0, 0.0) 2.25

  ( meshNode drilled |> bodyStyle
    <> projCurves
    )
    |> lighting defaultLight
    |> camera cam
    |> renderWith defaultRenderOptions (viewport 230.0 205.0)

buildPhase3Demo :: FilePath -> FilePath -> FilePath -> Draw ()
buildPhase3Demo outPdf outSvg outGlb = do
  (drilled, boolScene) <- buildBooleanAndShadowScene
  branches <- intersectSurfacesWithTimeout
    3000
    ((-2.5, -2.5, -2.5), (2.5, 2.5, 2.5))
    30
    (sym "x^2 + y^2 + z^2 == 4")
    (sym "(x - 1)^2 + y^2 == 1")
  _ <- firstBranch branches

  topLeft  <- boolScene |> renderWith defaultRenderOptions (viewport 230.0 205.0)
  topRight <- buildOrthoHlrPanel
  botLeft  <- buildTopDownOrthoPanel drilled branches

  let cylHost = cylinder defaultCyl { cylZMin = -2.2, cylZMax = 2.2 }
      uvStyle = stroke crimson |> strokeWidthPt 1.35
  botRight <- unwrapUVItems cylHost (viewport 230.0 205.0)
    [UVCurve (Curve3D (curveDataPts c) uvStyle Nothing Nothing) | c <- branches]

  let row1 = topLeft ||| strutX 12.0 ||| topRight
      row2 = botLeft ||| strutX 12.0 ||| botRight
      page = row1 === strutY 12.0 === row2
  outputPdf outPdf page
  outputSvg outSvg page
  outputGlb outGlb boolScene

-- Zero-argument entry point for ghcid hot-reload: ghcid --test=renderPreview
renderPreview :: IO ()
renderPreview = do
  res <- runMathDrawDefault $
    buildPhase3Demo "../review/phase3_demo.pdf" "../review/phase3_demo.svg" "../review/phase3_demo.glb"
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () -> putStrLn "Rendered ../review/phase3_demo.{pdf,svg,glb} via mathdraw-daemon"

main :: IO ()
main = do
  args <- getArgs
  defaultSocket <- maybe "/tmp/mathdraw-daemon.sock" id <$> lookupEnv "MATHDRAW_SOCKET"
  let (sockPath, outPdf, outSvg, outGlb) = case args of
        [s, p, g, b] -> (s, p, g, b)
        [s, p]       -> (s, p, "../review/phase3_demo.svg", "../review/phase3_demo.glb")
        _            -> (defaultSocket, "../review/phase3_demo.pdf", "../review/phase3_demo.svg", "../review/phase3_demo.glb")
  res <- runMathDraw sockPath (buildPhase3Demo outPdf outSvg outGlb)
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () ->
      putStrLn ("Generated Phase 3 EDSL deliverables: " ++ outPdf ++ ", " ++ outSvg ++ ", " ++ outGlb)
