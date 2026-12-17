module Main (main) where

import Data.Maybe (fromMaybe)
import MathDraw.Plain
import System.Directory (createDirectoryIfMissing)
import System.Environment (getArgs, lookupEnv)
import System.Exit (exitFailure)
import System.FilePath (takeDirectory)

-- Samples Viviani's curve: r(t) = (1 + cos t, sin t, 2 sin(t/2)), t in [-2pi, 2pi].
vivianiCurve :: Int -> Curve3D
vivianiCurve =
  sampleCurveNum (\t -> (1.0 + cos t, sin t, 2.0 * sin (0.5 * t))) (-2.0 * pi, 2.0 * pi)

-- Crisp 2D "V" badge polygon in normalized [0, 1]^2 for wrapOnto verification.
badgePoly2d :: [Pt2]
badgePoly2d =
  [ (0.05, 0.92), (0.24, 0.92), (0.50, 0.28), (0.76, 0.92)
  , (0.95, 0.92), (0.58, 0.06), (0.42, 0.06)
  ]

buildPanel :: Mesh3D -> Mesh3D -> Wrapped3D -> MaterialSpec -> Draw Box2D
buildPanel cylLower cylUpper badge mat =
  let sil = silSolid (strokeSolid (rgba 0.14 0.18 0.24 0.90) 0.75)
      vis = strokeSolid (rgba 0.80 0.12 0.18 1.0) 1.55
      hid = strokeDashed (rgba 0.80 0.12 0.18 0.42) 1.10 3.0 2.2
      scene = mconcat
        [ meshNode cylLower mat sil
        , meshNodeAt (matTranslate (0.0, 0.0, 0.65)) cylUpper mat sil
        , curveNode (vivianiCurve 240) vis (Just hid)
        , wrappedNode badge
        ]
  in renderScene defaultView (Viewport 200.0 220.0) scene

buildBenchmark :: FilePath -> Draw ()
buildBenchmark outPdf = do
  cyl <- meshCylinder (defaultCylinder { cylCenter = (1.0, 0.0, 0.0) })
  cutRes <- meshSplit (defaultSplit { splitSolver = SolverLightCut }) (PlaneCutter (planeXY 0.65) defaultPlaneCut) cyl
  let cylLower = splitNegative cutRes
      cylUpper = splitPositive cutRes

  badge <- wrapOnto
    cylLower
    (UVRect 0.15 1.25 (-1.15) (-0.15))
    defaultWrap
    (WrapStyle 1.0 Nothing (FadeBack 0.30))
    (WrapPolygon badgePoly2d ink)

  let matFaceted = defaultMaterial
        |> withMeshEdge (Just (TriangleEdges (strokeSolid (rgba 0.28 0.36 0.46 0.36) 0.28)))
        |> withTransparency PerFacet
      matSheetGroup = defaultMaterial |> withSpecular 0.22

  viewA <- buildPanel cylLower cylUpper badge matFaceted
  viewB <- buildPanel cylLower cylUpper badge matSheetGroup

  shipoutPdf outPdf Nothing (hcatSep 14.0 [viewA, viewB])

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
