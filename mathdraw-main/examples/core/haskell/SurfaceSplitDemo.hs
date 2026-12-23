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

planeFromPointNormal :: Pt3 -> Vec3 -> Plane3D
planeFromPointNormal (px, py, pz) (nx, ny, nz) =
  let len = sqrt (nx * nx + ny * ny + nz * nz)
      (a, b, c) = if len <= 1.0e-12 then (0.0, 0.0, 1.0) else (nx / len, ny / len, nz / len)
      d = -(a * px + b * py + c * pz)
  in (a, b, c, d)

lowerMaterial :: MaterialSpec
lowerMaterial = MaterialSpec
  { matBaseColor      = Color 0.18 0.44 0.74 0.94
  , matBackColor      = Nothing
  , matSpecular       = 0.28
  , matShininess      = 26.0
  , matCreaseAngleDeg = 32.0
  , matCelBands       = Nothing
  , matMeshEdge       = Nothing
  , matTransparency   = PerSheetGroup
  , matShading        = Gouraud
  }

upperMaterial :: MaterialSpec
upperMaterial = MaterialSpec
  { matBaseColor      = Color 0.92 0.56 0.22 0.90
  , matBackColor      = Nothing
  , matSpecular       = 0.30
  , matShininess      = 28.0
  , matCreaseAngleDeg = 32.0
  , matCelBands       = Nothing
  , matMeshEdge       = Nothing
  , matTransparency   = PerSheetGroup
  , matShading        = Gouraud
  }

lowerOutline :: SilhouetteSpec
lowerOutline = SilhouetteSpec
  (Just (StrokeStyle (Color 0.08 0.18 0.34 0.94) 0.38 [] JoinRound CapRound 4))
  (Just (StrokeStyle (Color 0.95 0.85 0.36 0.80) 0.32 [1.8, 1.3] JoinRound CapRound 4))

upperOutline :: SilhouetteSpec
upperOutline = SilhouetteSpec
  (Just (StrokeStyle (Color 0.46 0.22 0.06 0.94) 0.38 [] JoinRound CapRound 4))
  Nothing

renderSplitPanel :: Vec3 -> SplitResult -> Draw Box2D
renderSplitPanel upperShift cutRes =
  let cam = CameraSpec (5.8, -5.2, 3.8) (0.15, 0.0, 0.20) 34.0 Nothing Nothing Nothing
      lighting = LightingSpec (1.2, 1.4, 2.2) 0.36 0.64
      renderSpec = RenderSpec HiddenLine OpaqueOnly Nothing Nothing
      view = ViewSpec cam lighting renderSpec Nothing
      scene = mempty
        { sceneMeshes =
            [ MeshNode (splitNegative cutRes) identityMat4               lowerMaterial lowerOutline
            , MeshNode (splitPositive cutRes) (translateMat4 upperShift) upperMaterial upperOutline
            ]
        }
  in renderScene view (Viewport 210.0 210.0) scene

buildSurfaceSplitDemo :: FilePath -> FilePath -> Draw ()
buildSurfaceSplitDemo outPdf outSvg = do
  sphere <- meshSphere (SphereSpec (0.0, 0.0, 0.0) 1.45 56 36)

  -- 1. Planar cut: negative = n.x + d <= 0, positive = n.x + d >= 0.
  let cutPlane = planeFromPointNormal (0.0, 0.0, 0.0) (0.25, 0.15, 1.0)
      splitSpec = SplitSpec SolverManifold 32.0
  planeRes <- meshSplit splitSpec (PlaneCutter cutPlane (PlaneCutSpec True 1.0e-8)) sphere

  -- 2. Solid cutter split: negative = outside cutter, positive = inside cutter.
  cutterCyl <- meshCylinder (CylinderSpec (0.45, 0.0, 0.0) 0.78 (-2.0) 2.0 48 6 True)
  meshRes <- meshSplit splitSpec (MeshCutter cutterCyl) sphere

  -- 3. Curved implicit half-space split: negative = { f <= level }, positive = { f >= level }.
  let impOpts = ImplicitCutSpec (Just 0.14) 0.0 (Just 1.0e-4)
      waveEq = ImplicitEq "z - 0.32*sin(2.1*x)*cos(2.1*y)"
  impRes <- meshSplit splitSpec (ImplicitCutter waveEq impOpts) sphere

  pPlane    <- renderSplitPanel (0.0, 0.0, 0.48)  planeRes
  pMesh     <- renderSplitPanel (0.58, 0.0, 0.34) meshRes
  pImplicit <- renderSplitPanel (0.0, 0.0, 0.56)  impRes

  let page = hcat [pPlane, strutX 12.0, pMesh, strutX 12.0, pImplicit]
  void (shipoutPdf outPdf (PdfSpec PdfOutlines Nothing) page)
  shipoutSvg outSvg page

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  res <- runMathDraw sock $
    buildSurfaceSplitDemo "review/core_surface_split_demo.pdf" "review/core_surface_split_demo.svg"
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () -> putStrLn "Rendered review/core_surface_split_demo.{pdf,svg} via mathdraw-daemon"

main :: IO ()
main = do
  args <- getArgs
  defaultSocket <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  let (sockPath, outPdf, outSvg) = case args of
        [s, p, g] -> (s, p, g)
        [s, p]    -> (s, p, "review/core_surface_split_demo.svg")
        _         -> (defaultSocket, "review/core_surface_split_demo.pdf", "review/core_surface_split_demo.svg")
  createDirectoryIfMissing True (takeDirectory outPdf)
  createDirectoryIfMissing True (takeDirectory outSvg)
  res <- runMathDraw sockPath (buildSurfaceSplitDemo outPdf outSvg)
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () ->
      putStrLn ("Generated Surface Split demo: " ++ outPdf ++ ", " ++ outSvg)
