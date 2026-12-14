module Main (main, renderPreview) where

import Control.Arrow ((>>>))
import MathDraw.Core
import System.Environment (getArgs, lookupEnv)
import System.Exit (exitFailure)

buildCsgPanel :: Color -> Geometry3D -> Draw Diagram2D
buildCsgPanel col geom =
  let style =
        material defaultMat { matBaseColor = withAlpha 0.88 col, matSpecular = 0.28 }
          >>> transparency PerSheetGroup
          >>> shading Gouraud
          >>> silhouetteBoth
                (stroke (Color 0.10 0.16 0.26 0.92) |> strokeWidthPt 0.80)
                (stroke (Color 0.98 0.88 0.36 0.92) |> strokeWidthPt 0.72 |> dashed 1.15)
      cam = defaultCamera
              { camEye    = (5.8, -5.2, 4.2)
              , camTarget = (0.2, 0.0, 0.0)
              , camFovDeg = 34.0
              }
  in (meshNode geom |> style)
       |> lighting defaultLight
       |> camera cam
       |> renderWith defaultRenderOptions (viewport 210.0 210.0)

buildCsgDemo :: FilePath -> FilePath -> FilePath -> Draw ()
buildCsgDemo outPdf outSvg outGlb = do
  let sph = sphere defaultSphere { sphRadius = 1.55, sphUSegs = 64, sphVSegs = 40 }
              |> withSolver SolverManifold
      cyl = cylinder defaultCyl
              { cylCenter = (0.55, 0.0, 0.0)
              , cylRadius = 0.82
              , cylZMin   = -1.85
              , cylZMax   = 1.85
              , cylUSegs  = 64
              , cylVSegs  = 8
              }

  uMesh <- boolUnion sph cyl
  iMesh <- boolIntersect sph cyl
  dMesh <- boolDiff sph cyl

  let cutPlane = planeFromPointNormal (0.0, 0.0, 0.0) (0.22, 0.14, 1.0)
  cutRes <- dMesh |> withSolver SolverManifold |> cutByPlane cutPlane defaultCut

  pUnion <- buildCsgPanel cobalt uMesh
  pInter <- buildCsgPanel coral iMesh

  let lowerStyle =
        material defaultMat { matBaseColor = withAlpha 0.90 cobalt, matSpecular = 0.28 }
          >>> transparency PerSheetGroup
          >>> shading Gouraud
          >>> silhouetteBoth
                (stroke (Color 0.08 0.18 0.34 0.92) |> strokeWidthPt 0.80)
                (stroke (Color 0.98 0.88 0.36 0.92) |> strokeWidthPt 0.72 |> dashed 1.15)
      upperStyle =
        material defaultMat { matBaseColor = Color 0.92 0.62 0.26 0.86, matSpecular = 0.26 }
          >>> transparency PerSheetGroup
          >>> shading Gouraud
          >>> silhouette (stroke (Color 0.46 0.26 0.08 0.92) |> strokeWidthPt 0.80)
      camCut = defaultCamera
                 { camEye    = (6.0, -5.4, 3.6)
                 , camTarget = (0.2, 0.0, 0.2)
                 , camFovDeg = 34.0
                 }
      cutScene =
        ( meshNode (cutLower cutRes) |> lowerStyle
          <> meshNode (cutUpper cutRes |> translate3d (0.0, 0.0, 0.52)) |> upperStyle
        )
          |> lighting defaultLight
          |> camera camCut

  pCut <- cutScene |> renderWith defaultRenderOptions (viewport 210.0 210.0)

  let page = pUnion ||| strutX 12.0 ||| pInter ||| strutX 12.0 ||| pCut
  outputPdf outPdf page
  outputSvg outSvg page
  outputGlb outGlb cutScene

renderPreview :: IO ()
renderPreview = do
  res <- runMathDrawDefault $
    buildCsgDemo "../review/phase3_csg_demo.pdf" "../review/phase3_csg_demo.svg" "../review/phase3_csg_demo.glb"
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () -> putStrLn "Rendered ../review/phase3_csg_demo.{pdf,svg,glb} via mathdraw-daemon"

main :: IO ()
main = do
  args <- getArgs
  defaultSocket <- maybe "/tmp/mathdraw-daemon.sock" id <$> lookupEnv "MATHDRAW_SOCKET"
  let (sockPath, outPdf, outSvg, outGlb) = case args of
        [s, p, g, b] -> (s, p, g, b)
        [s, p]       -> (s, p, "../review/phase3_csg_demo.svg", "../review/phase3_csg_demo.glb")
        _            -> (defaultSocket, "../review/phase3_csg_demo.pdf", "../review/phase3_csg_demo.svg", "../review/phase3_csg_demo.glb")
  res <- runMathDraw sockPath (buildCsgDemo outPdf outSvg outGlb)
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () ->
      putStrLn ("Generated Phase 3 CSG deliverables: " ++ outPdf ++ ", " ++ outSvg ++ ", " ++ outGlb)
