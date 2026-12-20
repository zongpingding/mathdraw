module Main (main, renderPreview) where

import Control.Monad (void)
import Data.Maybe (fromMaybe)
import MathDraw.Core
import MathDraw.Core.Dual (Dual, constD, evalSurfaceWithNormal)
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

rotateYMat4 :: Double -> Mat4
rotateYMat4 deg =
  let rad = deg * pi / 180.0
      c   = cos rad
      s   = sin rad
  in [  c,  0.0, -s,  0.0
     , 0.0, 1.0, 0.0, 0.0
     ,  s,  0.0,  c,  0.0
     , 0.0, 0.0, 0.0, 1.0
     ]

planeFromPointNormal :: Pt3 -> Vec3 -> Plane3D
planeFromPointNormal (px, py, pz) (nx, ny, nz) =
  let len = sqrt (nx * nx + ny * ny + nz * nz)
      (a, b, c) = if len <= 1.0e-12 then (0.0, 0.0, 1.0) else (nx / len, ny / len, nz / len)
      d = -(a * px + b * py + c * pz)
  in (a, b, c, d)

makeTorus :: Double -> Double -> Int -> Int -> Draw Mesh3D
makeTorus majorR minorR nu nv =
  let uCount = nu + 1
      vCount = nv + 1
      f :: Dual -> Dual -> (Dual, Dual, Dual)
      f u v =
        let r = constD majorR + constD minorR * cos v
        in (r * cos u, r * sin u, constD minorR * sin v)
      samples =
        [ evalSurfaceWithNormal f u v
        | iv <- [0 .. vCount - 1]
        , let v = 2.0 * pi * fromIntegral iv / fromIntegral nv
        , iu <- [0 .. uCount - 1]
        , let u = 2.0 * pi * fromIntegral iu / fromIntegral nu
        ]
  in meshParamSurface ParamGridSpec
       { paramUCount    = uCount
       , paramVCount    = vCount
       , paramURange    = (0.0, 2.0 * pi)
       , paramVRange    = (0.0, 2.0 * pi)
       , paramPoints    = map fst samples
       , paramNormals   = map snd samples
       , paramUPeriodic = True
       , paramVPeriodic = True
       }

mkMaterial :: Color -> MaterialSpec
mkMaterial col = MaterialSpec
  { matBaseColor      = col
  , matBackColor      = Nothing
  , matSpecular       = 0.30
  , matShininess      = 28.0
  , matCreaseAngleDeg = 32.0
  , matCelBands       = Nothing
  , matMeshEdge       = Nothing
  , matTransparency   = PerSheetGroup
  , matShading        = Gouraud
  }

renderSplitPanel :: CameraSpec -> Color -> Color -> Vec3 -> SplitResult -> Draw Box2D
renderSplitPanel cam negCol posCol posShift cutRes =
  let lighting   = LightingSpec (1.3, 1.5, 2.4) 0.36 0.64
      renderSpec = RenderSpec HiddenLine HiddenLine Nothing Nothing
      view       = ViewSpec cam lighting renderSpec Nothing
      negOutline = SilhouetteSpec
        (Just (StrokeStyle (Color 0.08 0.16 0.30 0.92) 0.28 [] JoinRound CapRound 4))
        (Just (StrokeStyle (Color 0.96 0.86 0.36 0.82) 0.24 [1.5, 1.1] JoinRound CapRound 4))
      posOutline = SilhouetteSpec
        (Just (StrokeStyle (Color 0.42 0.18 0.06 0.92) 0.28 [] JoinRound CapRound 4))
        Nothing
      scene = mempty
        { sceneMeshes =
            [ MeshNode (splitNegative cutRes) identityMat4             (mkMaterial negCol) negOutline
            , MeshNode (splitPositive cutRes) (translateMat4 posShift) (mkMaterial posCol) posOutline
            ]
        }
  in renderScene view (Viewport 210.0 210.0) scene

buildDemo :: FilePath -> FilePath -> Draw ()
buildDemo outPdf outSvg = do
  let splitSpec = SplitSpec SolverManifold 32.0

  -- Panel 1: Oblique plane section of a genus-1 torus.
  torus <- makeTorus 1.32 0.54 72 40
  let torusPlane = planeFromPointNormal (0.0, 0.0, 0.12) (0.36, 0.20, 0.91)
  torusRes <- meshSplit splitSpec
    (PlaneCutter torusPlane (PlaneCutSpec True 1.0e-8))
    torus

  -- Panel 2: Oblique cone-cylinder piercing intersection (twisted space quartic).
  cone <- meshCone (ConeSpec (0.0, 0.0, -1.25) 1.48 0.20 2.50 64 16 True 0.02)
  cylRaw <- meshCylinder (CylinderSpec (0.38, 0.0, 0.0) 0.60 (-1.90) 1.90 56 12 True)
  cylRot <- meshTransform (rotateYMat4 24.0) cylRaw
  coneCylRes <- meshSplit splitSpec (MeshCutter cylRot) cone

  -- Panel 3: Saddle hyperbolic paraboloid implicit cut through a sphere-cylinder CSG solid.
  sph <- meshSphere (SphereSpec (0.0, 0.0, 0.0) 1.28 56 36)
  pin <- meshCylinder (CylinderSpec (0.0, 0.0, 0.0) 0.56 (-1.65) 1.65 48 10 True)
  csgSolid <- meshBool (BoolSpec SolverManifold 32.0) BoolUnion sph pin
  let saddleEq   = ImplicitEq "z - 0.42*(x^2 - y^2) + 0.16*sin(2.2*x)"
      saddleSpec = ImplicitCutSpec (Just 0.08) 0.0 (Just 1.0e-4)
  saddleRes <- meshSplit splitSpec (ImplicitCutter saddleEq saddleSpec) csgSolid

  let cam1 = CameraSpec (6.4, -5.6, 4.4) (0.0,  0.0, 0.18) 34.0 Nothing Nothing Nothing
      cam2 = CameraSpec (6.2, -5.6, 3.8) (0.20, 0.0, 0.08) 34.0 Nothing Nothing Nothing
      cam3 = CameraSpec (6.2, -5.6, 4.0) (0.0,  0.0, 0.22) 34.0 Nothing Nothing Nothing

  p1 <- renderSplitPanel cam1 (Color 0.18 0.44 0.74 0.94) (Color 0.92 0.56 0.22 0.90) (0.20, 0.12, 0.58) torusRes
  p2 <- renderSplitPanel cam2 (Color 0.20 0.52 0.46 0.94) (Color 0.88 0.42 0.34 0.90) (0.62, 0.00, 0.36) coneCylRes
  p3 <- renderSplitPanel cam3 (Color 0.28 0.38 0.68 0.94) (Color 0.90 0.64 0.24 0.90) (0.00, 0.00, 0.56) saddleRes

  let page = hcat [p1, strutX 12.0, p2, strutX 12.0, p3]
  void (shipoutPdf outPdf (PdfSpec PdfOutlines Nothing) page)
  shipoutSvg outSvg page

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  res <- runMathDraw sock $
    buildDemo "review/core_section_intersection_demo.pdf" "review/core_section_intersection_demo.svg"
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () -> putStrLn "Rendered review/core_section_intersection_demo.{pdf,svg} via mathdraw-daemon"

main :: IO ()
main = do
  args <- getArgs
  case args of
    [outPdf, outSvg] -> do
      createDirectoryIfMissing True (takeDirectory outPdf)
      createDirectoryIfMissing True (takeDirectory outSvg)
      sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
      res <- runMathDraw sock (buildDemo outPdf outSvg)
      case res of
        Left err -> do
          putStrLn ("MathDraw error: " ++ show err)
          exitFailure
        Right () -> putStrLn ("Rendered " ++ outPdf ++ " and " ++ outSvg)
    _ -> renderPreview
