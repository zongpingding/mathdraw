module Main (main) where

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

defaultCameraSpec :: CameraSpec
defaultCameraSpec = CameraSpec (7.4, 5.4, 3.6) (0.95, 0.0, 0.32) 35.0 Nothing Nothing Nothing

defaultLightingSpec :: LightingSpec
defaultLightingSpec = LightingSpec (1.2, 1.0, 2.0) 0.34 0.66

defaultRenderSpec :: RenderSpec
defaultRenderSpec = RenderSpec HiddenLine OpaqueOnly Nothing Nothing

-- Samples Viviani's curve: r(t) = (1 + cos t, sin t, 2 sin(t/2)), t in [-2pi, 2pi].
sampleViviani :: Int -> [Pt3]
sampleViviani n =
  [ let t = (-2.0 * pi) + (fromIntegral i / fromIntegral n) * (4.0 * pi)
    in (1.0 + cos t, sin t, 2.0 * sin (0.5 * t))
  | i <- [0 .. n]
  ]

-- Crisp 2D "V" badge polygon in normalized [0, 1]^2 for wrapOnto verification.
badgePoly2d :: [Pt2]
badgePoly2d =
  [ (0.05, 0.92), (0.24, 0.92), (0.50, 0.28), (0.76, 0.92)
  , (0.95, 0.92), (0.58, 0.06), (0.42, 0.06)
  ]

buildPanel :: Mesh3D -> Mesh3D -> Wrapped3D -> MaterialSpec -> Draw Box2D
buildPanel cylLower cylUpper badge mat =
  let sil = SilhouetteSpec (Just (StrokeStyle (Color 0.14 0.18 0.24 0.90) 0.75 [] JoinRound CapRound 4)) Nothing
      vis = StrokeStyle (Color 0.80 0.12 0.18 1.0) 1.55 [] JoinRound CapRound 4
      hid = StrokeStyle (Color 0.80 0.12 0.18 0.42) 1.10 [3.0, 2.2] JoinRound CapRound 4
      viviani = CurveNode (Curve3D (sampleViviani 240) []) vis (Just hid) False Nothing []
      scene = mempty
        { sceneMeshes =
            [ MeshNode cylLower identityMat4                    mat sil
            , MeshNode cylUpper (translateMat4 (0.0, 0.0, 0.65)) mat sil
            ]
        , sceneCurves  = [viviani]
        , sceneWrapped = [badge]
        }
      view = ViewSpec defaultCameraSpec defaultLightingSpec defaultRenderSpec Nothing
  in renderScene view (Viewport 200.0 220.0) scene

buildBenchmark :: FilePath -> Draw ()
buildBenchmark outPdf = do
  cyl <- meshCylinder (CylinderSpec (1.0, 0.0, 0.0) 1.0 (-2.0) 2.0 48 12 True)
  cutRes <- meshSplit (SplitSpec SolverLightCut 32.0) (PlaneCutter (0.0, 0.0, 1.0, -0.65) (PlaneCutSpec True 1.0e-8)) cyl
  let cylLower = splitNegative cutRes
      cylUpper = splitPositive cutRes

  badge <- wrapOnto
    cylLower
    (UVRect 0.15 1.25 (-1.15) (-0.15))
    (WrapSpec 0.015 0.04)
    (WrapStyle 1.0 Nothing (FadeBack 0.30))
    (WrapPolygon badgePoly2d (Color 0.11 0.14 0.19 1.0))

  let baseColor = Color 0.70 0.78 0.87 0.56
      matFaceted = MaterialSpec
        { matBaseColor      = baseColor
        , matBackColor      = Nothing
        , matSpecular       = 0.18
        , matShininess      = 24.0
        , matCreaseAngleDeg = 32.0
        , matCelBands       = Nothing
        , matMeshEdge       = Just (TriangleEdges (StrokeStyle (Color 0.28 0.36 0.46 0.36) 0.28 [] JoinRound CapRound 4))
        , matTransparency   = PerFacet
        , matShading        = Faceted
        }
      matSheetGroup = MaterialSpec
        { matBaseColor      = baseColor
        , matBackColor      = Nothing
        , matSpecular       = 0.22
        , matShininess      = 24.0
        , matCreaseAngleDeg = 32.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Faceted
        }

  viewA <- buildPanel cylLower cylUpper badge matFaceted
  viewB <- buildPanel cylLower cylUpper badge matSheetGroup

  let layout = hcat [viewA, strutX 14.0, viewB]
  void (shipoutPdf outPdf (PdfSpec PdfOutlines Nothing) layout)

main :: IO ()
main = do
  args <- getArgs
  defaultSocket <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  let (sockPath, outPdf) = case args of
        [s, o] -> (s, o)
        [o]    -> (defaultSocket, o)
        _      -> (defaultSocket, "review/vivianim0b.pdf")
  createDirectoryIfMissing True (takeDirectory outPdf)
  res <- runMathDraw sockPath (buildBenchmark outPdf)
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () ->
      putStrLn ("Generated M0b benchmark PDF via mathdraw-daemon: " ++ outPdf)
