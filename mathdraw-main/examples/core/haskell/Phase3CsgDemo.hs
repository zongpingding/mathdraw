module Main (main, renderPreview) where

import Control.Monad (void)
import Data.Maybe (fromMaybe)
import MathDraw.Core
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

withAlpha :: Double -> Color -> Color
withAlpha a (Color r g b _) = Color r g b a

cobalt :: Color
cobalt = Color 0.18 0.42 0.72 1.0

coral :: Color
coral = Color 0.90 0.42 0.36 1.0

defaultLightingSpec :: LightingSpec
defaultLightingSpec = LightingSpec (1.2, 1.4, 2.2) 0.36 0.64

defaultRenderSpec :: RenderSpec
defaultRenderSpec = RenderSpec HiddenLine OpaqueOnly Nothing Nothing

planeFromPointNormal :: Pt3 -> Vec3 -> Plane3D
planeFromPointNormal (px, py, pz) (nx, ny, nz) =
  let len = sqrt (nx * nx + ny * ny + nz * nz)
      (a, b, c) = if len <= 1.0e-12 then (0.0, 0.0, 1.0) else (nx / len, ny / len, nz / len)
      d = -(a * px + b * py + c * pz)
  in (a, b, c, d)

buildCsgPanel :: Color -> Mesh3D -> Draw Box2D
buildCsgPanel col mesh =
  let mat = MaterialSpec
        { matBaseColor      = withAlpha 0.88 col
        , matBackColor      = Nothing
        , matSpecular       = 0.28
        , matShininess      = 24.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      sil = SilhouetteSpec
        (Just (StrokeStyle (Color 0.10 0.16 0.26 0.92) 0.80 [] JoinRound CapRound 4))
        (Just (StrokeStyle (Color 0.98 0.88 0.36 0.92) 0.72 [2.3, 1.725] JoinRound CapRound 4))
      cam = CameraSpec (5.8, -5.2, 4.2) (0.2, 0.0, 0.0) 34.0 Nothing Nothing Nothing
      scene = mempty { sceneMeshes = [MeshNode mesh identityMat4 mat sil] }
      view = ViewSpec cam defaultLightingSpec defaultRenderSpec Nothing
  in renderScene view (Viewport 210.0 210.0) scene

buildCsgDemo :: FilePath -> FilePath -> FilePath -> Draw ()
buildCsgDemo outPdf outSvg outGlb = do
  sph <- meshSphere (SphereSpec (0.0, 0.0, 0.0) 1.55 64 40)
  cyl <- meshCylinder (CylinderSpec (0.55, 0.0, 0.0) 0.82 (-1.85) 1.85 64 8 True)

  let bSpec = BoolSpec SolverAuto 35.0
  uMesh <- meshBool bSpec BoolUnion sph cyl
  iMesh <- meshBool bSpec BoolIntersect sph cyl
  dMesh <- meshBool bSpec BoolDifference sph cyl

  let cutPlane = planeFromPointNormal (0.0, 0.0, 0.0) (0.22, 0.14, 1.0)
  cutRes <- meshSplit (SplitSpec SolverManifold 32.0) (PlaneCutter cutPlane (PlaneCutSpec True 1e-8)) dMesh

  pUnion <- buildCsgPanel cobalt uMesh
  pInter <- buildCsgPanel coral iMesh

  let lowerMat = MaterialSpec
        { matBaseColor      = withAlpha 0.90 cobalt
        , matBackColor      = Nothing
        , matSpecular       = 0.28
        , matShininess      = 24.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      lowerSil = SilhouetteSpec
        (Just (StrokeStyle (Color 0.08 0.18 0.34 0.92) 0.80 [] JoinRound CapRound 4))
        (Just (StrokeStyle (Color 0.98 0.88 0.36 0.92) 0.72 [2.3, 1.725] JoinRound CapRound 4))
      upperMat = MaterialSpec
        { matBaseColor      = Color 0.92 0.62 0.26 0.86
        , matBackColor      = Nothing
        , matSpecular       = 0.26
        , matShininess      = 24.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      upperSil = SilhouetteSpec
        (Just (StrokeStyle (Color 0.46 0.26 0.08 0.92) 0.80 [] JoinRound CapRound 4))
        Nothing
      camCut = CameraSpec (6.0, -5.4, 3.6) (0.2, 0.0, 0.2) 34.0 Nothing Nothing Nothing
      cutScene = mempty
        { sceneMeshes =
            [ MeshNode (splitNegative cutRes) identityMat4                    lowerMat lowerSil
            , MeshNode (splitPositive cutRes) (translateMat4 (0.0, 0.0, 0.52)) upperMat upperSil
            ]
        }
      cutView = ViewSpec camCut defaultLightingSpec defaultRenderSpec Nothing

  pCut <- renderScene cutView (Viewport 210.0 210.0) cutScene

  let page = hcat [pUnion, strutX 12.0, pInter, strutX 12.0, pCut]
  void (shipoutPdf outPdf (PdfSpec PdfOutlines Nothing) page)
  shipoutSvg outSvg page
  shipoutGlb outGlb cutScene

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  res <- runMathDraw sock $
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
