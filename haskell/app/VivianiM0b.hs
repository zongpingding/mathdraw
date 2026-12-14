module Main (main) where

import MathDraw.Core
import System.Environment (getArgs, lookupEnv)
import System.Exit (exitFailure)

-- Samples Viviani's curve: r(t) = (1 + cos t, sin t, 2 sin(t/2)), t in [-2pi, 2pi].
sampleViviani :: Int -> [Pt3]
sampleViviani n =
  [ let t = (-2.0 * pi) + (fromIntegral i / fromIntegral n) * (4.0 * pi)
    in (1.0 + cos t, sin t, 2.0 * sin (0.5 * t))
  | i <- [0 .. n]
  ]

-- Crisp 2D "V" badge polygon in normalized [0, 1]^2 for wrapWith verification.
badgePoly2d :: [Pt2]
badgePoly2d =
  [ (0.05, 0.92), (0.24, 0.92), (0.50, 0.28), (0.76, 0.92)
  , (0.95, 0.92), (0.58, 0.06), (0.42, 0.06)
  ]

buildPanel :: Geometry3D -> Geometry3D -> Wrapped3D -> MaterialSpec -> Draw Diagram2D
buildPanel cylLower cylUpper badge mat =
  let silStroke = Just (strokeSolid (Color 0.14 0.18 0.24 0.90) 0.75)
      viviani = Curve3D
        { curvePoints  = sampleViviani 240
        , curveVisible = strokeSolid (Color 0.80 0.12 0.18 1.0) 1.55
        , curveHidden  = Just (strokeDashed (Color 0.80 0.12 0.18 0.42) 1.10 3.0 2.2)
          , curveVertexColors = Nothing
        }
      scene = mempty
        { sceneMeshes   =
            [ SceneMeshItem cylLower mat silStroke Nothing
            , SceneMeshItem cylUpper mat silStroke Nothing
            ]
        , sceneCurves   = [viviani]
        , sceneWrapped  = [badge]
        , sceneLabels   = []
        , sceneLighting = defaultLight
        , sceneCamera   = defaultCamera
        }
  in scene |> renderWith defaultRenderOptions (viewport 200 220)

buildBenchmark :: FilePath -> Draw ()
buildBenchmark outPdf = do
  let cyl = cylinder defaultCyl
  cutRes <- cyl |> withSolver SolverLightCut |> cutByPlane (planeZ 0.65) defaultCut
  let cylLower = cutLower cutRes
      cylUpper = cutUpper cutRes |> translate3d (0.0, 0.0, 0.65)

  badge <- wrapWith
    cylLower
    (uvRect (0.15, 1.25) (-1.15, -0.15))
    defaultWrap
    (defaultWrapStyle { wrapBack = FadeBack 0.30 })
    (WrapPolygon badgePoly2d (rgb 0.11 0.14 0.19))

  let matFaceted = defaultMat
        { matMeshEdge     = Just (strokeSolid (Color 0.28 0.36 0.46 0.36) 0.28)
        , matTransparency = PerFacet
        }
      matSheetGroup = defaultMat
        { matSpecular     = 0.22
        , matMeshEdge     = Nothing
        , matTransparency = PerSheetGroup
        }

  viewA <- buildPanel cylLower cylUpper badge matFaceted
  viewB <- buildPanel cylLower cylUpper badge matSheetGroup

  let layout = viewA ||| strutX 14.0 ||| viewB
  outputPdf outPdf layout

main :: IO ()
main = do
  args <- getArgs
  defaultSocket <- maybe "/tmp/mathdraw-daemon.sock" id <$> lookupEnv "MATHDRAW_SOCKET"
  let (sockPath, outPdf) = case args of
        [s, o] -> (s, o)
        [o]    -> (defaultSocket, o)
        _      -> (defaultSocket, "review/vivianim0b.pdf")
  res <- runMathDraw sockPath (buildBenchmark outPdf)
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () ->
      putStrLn ("Generated M0b benchmark PDF via mathdraw-daemon: " ++ outPdf)
