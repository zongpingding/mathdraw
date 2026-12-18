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

csgLighting :: LightingSpec
csgLighting = LightingSpec (1.2, 1.4, 2.2) 0.36 0.64

buildCsgPanel :: Color -> Mesh3D -> Draw Box2D
buildCsgPanel col mesh =
  let mat = defaultMaterial
        |> withBaseColor (withAlpha 0.88 col)
        |> withSpecular 0.28
        |> withShading Gouraud
        |> (\m -> m { matCreaseAngleDeg = 35.0 })
      sil = silBoth
        (strokeSolid (rgba 0.10 0.16 0.26 0.92) 0.80)
        (strokeDashed (rgba 0.98 0.88 0.36 0.92) 0.72 2.3 1.725)
      cam = CameraSpec (5.8, -5.2, 4.2) (0.2, 0.0, 0.0) 34.0 Nothing Nothing Nothing
      scene = meshNode mesh mat sil
      view = defaultView |> withCamera cam |> withLighting csgLighting
  in renderScene view (Viewport 210.0 210.0) scene

buildCsgDemo :: FilePath -> FilePath -> FilePath -> Draw ()
buildCsgDemo outPdf outSvg outGlb = do
  sph <- meshSphere (SphereSpec (0.0, 0.0, 0.0) 1.55 64 40)
  cyl <- meshCylinder (CylinderSpec (0.55, 0.0, 0.0) 0.82 (-1.85) 1.85 64 8 True)

  uMesh <- meshBool defaultBool BoolUnion sph cyl
  iMesh <- meshBool defaultBool BoolIntersect sph cyl
  dMesh <- meshBool defaultBool BoolDifference sph cyl

  let cutPlane = planeFromPointNormal (0.0, 0.0, 0.0) (0.22, 0.14, 1.0)
  cutRes <- meshSplit (defaultSplit { splitSolver = SolverManifold }) (PlaneCutter cutPlane defaultPlaneCut) dMesh

  pUnion <- buildCsgPanel cobalt uMesh
  pInter <- buildCsgPanel coral iMesh

  let lowerMat = defaultMaterial
        |> withBaseColor (withAlpha 0.90 cobalt)
        |> withSpecular 0.28
        |> withShading Gouraud
        |> (\m -> m { matCreaseAngleDeg = 35.0 })
      lowerSil = silBoth
        (strokeSolid (rgba 0.08 0.18 0.34 0.92) 0.80)
        (strokeDashed (rgba 0.98 0.88 0.36 0.92) 0.72 2.3 1.725)
      upperMat = defaultMaterial
        |> withBaseColor (rgba 0.92 0.62 0.26 0.86)
        |> withSpecular 0.26
        |> withShading Gouraud
        |> (\m -> m { matCreaseAngleDeg = 35.0 })
      upperSil = silSolid (strokeSolid (rgba 0.46 0.26 0.08 0.92) 0.80)
      camCut = CameraSpec (6.0, -5.4, 3.6) (0.2, 0.0, 0.2) 34.0 Nothing Nothing Nothing
      cutScene = mconcat
        [ meshNode (splitNegative cutRes) lowerMat lowerSil
        , meshNodeAt (matTranslate (0.0, 0.0, 0.52)) (splitPositive cutRes) upperMat upperSil
        ]
      cutView = defaultView |> withCamera camCut |> withLighting csgLighting

  pCut <- renderScene cutView (Viewport 210.0 210.0) cutScene

  let page = hcatSep 12.0 [pUnion, pInter, pCut]
  shipoutPdf outPdf Nothing page
  shipoutSvg outSvg page
  shipoutGlb outGlb cutScene

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  res <- runMathDrawDefault $
    buildCsgDemo "review/phase3_csg_demo.pdf" "review/phase3_csg_demo.svg" "review/phase3_csg_demo.glb"
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () -> putStrLn "Rendered review/phase3_csg_demo.{pdf,svg,glb} via mathdraw-daemon"

main :: IO ()
main = do
  args <- getArgs
  defaultSocket <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  let (sockPath, outPdf, outSvg, outGlb) = case args of
        [s, p, g, b] -> (s, p, g, b)
        [s, p]       -> (s, p, "review/phase3_csg_demo.svg", "review/phase3_csg_demo.glb")
        _            -> (defaultSocket, "review/phase3_csg_demo.pdf", "review/phase3_csg_demo.svg", "review/phase3_csg_demo.glb")
  createDirectoryIfMissing True (takeDirectory outPdf)
  createDirectoryIfMissing True (takeDirectory outSvg)
  createDirectoryIfMissing True (takeDirectory outGlb)
  res <- runMathDraw sockPath (buildCsgDemo outPdf outSvg outGlb)
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () ->
      putStrLn ("Generated Phase 3 CSG deliverables: " ++ outPdf ++ ", " ++ outSvg ++ ", " ++ outGlb)
