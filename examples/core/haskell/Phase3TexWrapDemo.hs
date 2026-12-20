module Main (main, renderPreview) where

import Control.Monad (void)
import Data.Maybe (fromMaybe)
import MathDraw.Core
import MathDraw.Core.Dual (Dual, constD, evalWithDeriv)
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

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

withAlpha :: Double -> Color -> Color
withAlpha a (Color r g b _) = Color r g b a

cobalt :: Color
cobalt = rgb 0.18 0.42 0.72

coral :: Color
coral = rgb 0.90 0.42 0.36

crimson :: Color
crimson = rgb 0.80 0.14 0.22

defaultLightingSpec :: LightingSpec
defaultLightingSpec = LightingSpec (1.2, 1.4, 2.2) 0.36 0.64

defaultRenderSpec :: RenderSpec
defaultRenderSpec = RenderSpec HiddenLine OpaqueOnly Nothing Nothing

sampleCurve :: (Dual -> (Dual, Dual, Dual)) -> (Double, Double) -> Int -> Curve3D
sampleCurve f (t0, t1) n =
  let pairs =
        [ evalWithDeriv f (t0 + (t1 - t0) * fromIntegral i / fromIntegral n)
        | i <- [0 .. n]
        ]
  in Curve3D (map fst pairs) (map snd pairs)

circle2d :: Double -> Int -> Profile2D
circle2d r n =
  ClosedProfile
    [ let a = 2.0 * pi * fromIntegral i / fromIntegral n
      in (r * cos a, r * sin a)
    | i <- [0 .. n - 1]
    ]

planeFromPoints :: Pt3 -> Pt3 -> Pt3 -> Plane3D
planeFromPoints (x0, y0, z0) (x1, y1, z1) (x2, y2, z2) =
  let ux = x1 - x0
      uy = y1 - y0
      uz = z1 - z0
      vx = x2 - x0
      vy = y2 - y0
      vz = z2 - z0
      nx = uy * vz - uz * vy
      ny = uz * vx - ux * vz
      nz = ux * vy - uy * vx
      len = sqrt (nx * nx + ny * ny + nz * nz)
      (a, b, c) = if len <= 1.0e-12 then (0.0, 0.0, 1.0) else (nx / len, ny / len, nz / len)
      d = -(a * x0 + b * y0 + c * z0)
  in (a, b, c, d)

projectCurveAlong :: Plane3D -> Vec3 -> Curve3D -> Curve3D
projectCurveAlong (a, b, c, d) (dx, dy, dz) (Curve3D pts tans) =
  let denom = a * dx + b * dy + c * dz
      projPt (x, y, z) =
        let s = -(a * x + b * y + c * z + d) / denom
        in (x + s * dx, y + s * dy, z + s * dz)
      projTan (tx, ty, tz) =
        let s = -(a * tx + b * ty + c * tz) / denom
        in (tx + s * dx, ty + s * dy, tz + s * dz)
  in if abs denom <= 1.0e-12
       then Curve3D pts tans
       else Curve3D (map projPt pts) (map projTan tans)

buildTexWrapPanel :: Draw Box2D
buildTexWrapPanel = do
  cyl <- meshCylinder (CylinderSpec (0.0, 0.0, 0.0) 1.25 (-1.85) 1.85 48 12 True)

  -- Vectorize LaTeX formula on-demand via DvisvgmProvider (cached in DaemonCache).
  formula <- assetFormula FormulaLaTeX "$\\mathcal{M} = S^2 \\setminus C$"
  let rect = UVRect (-1.40) 0.40 (-0.28) 0.28
      visCol = Color 0.80 0.12 0.18 0.96
      style = WrapStyle 1.0 (Just visCol) (FadeBack (0.25 / 0.96))
  glyphs <- wrapOnto cyl rect (WrapSpec 0.015 0.05) style (WrapAsset formula)

  -- Foreground swept bar crossing in front of the cylinder to trigger i_overlay 2D clipping.
  let barSpine = sampleCurve
        (\u -> (constD 1.65, constD (-1.55) + constD 3.10 * u, constD (-0.65) + constD 1.30 * u))
        (0.0, 1.0)
        28
  fgBar <- meshSweep (SweepSpec True Nothing 1.0e-4) (circle2d 0.20 20) barSpine

  let cylMat = MaterialSpec
        { matBaseColor      = Color 0.78 0.84 0.90 0.72
        , matBackColor      = Nothing
        , matSpecular       = 0.24
        , matShininess      = 24.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      cylSil = SilhouetteSpec
        (Just (StrokeStyle (Color 0.14 0.22 0.32 0.92) 0.80 [] JoinRound CapRound 4))
        (Just (StrokeStyle (Color 0.98 0.88 0.36 0.90) 0.68 [2.3, 1.725] JoinRound CapRound 4))
      barMat = MaterialSpec
        { matBaseColor      = coral
        , matBackColor      = Nothing
        , matSpecular       = 0.28
        , matShininess      = 24.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      barSil = SilhouetteSpec (Just (StrokeStyle (rgb 0.45 0.16 0.14) 0.75 [] JoinRound CapRound 4)) Nothing
      cam = CameraSpec (5.4, -4.4, 2.2) (0.1, 0.0, 0.0) 34.0 Nothing Nothing Nothing
      scene = mempty
        { sceneMeshes =
            [ MeshNode cyl   identityMat4 cylMat cylSil
            , MeshNode fgBar identityMat4 barMat barSil
            ]
        , sceneWrapped = [glyphs]
        }
      view = ViewSpec cam defaultLightingSpec defaultRenderSpec Nothing
  renderScene view (Viewport 245.0 215.0) scene

buildTiltedPlaneProjPanel :: Draw Box2D
buildTiltedPlaneProjPanel = do
  let knotSpine = sampleCurve
        (\u ->
          let a = constD (2.0 * pi) * u
          in ( cos a + constD 0.45 * cos (constD 2.0 * a)
             , sin a - constD 0.45 * sin (constD 2.0 * a)
             , constD 0.55 * sin (constD 3.0 * a) + constD 0.65
             )
        )
        (0.0, 1.0)
        96
  knotMesh <- meshSweep (SweepSpec False Nothing 1.0e-4) (circle2d 0.16 18) knotSpine

  -- Arbitrary tilted plane constructed from 3 non-collinear points.
  let tiltedPlane = planeFromPoints (-2.0, -2.0, -1.35) (2.0, -2.0, -1.85) (-2.0, 2.0, -1.55)
      projCurve   = projectCurveAlong tiltedPlane (0.35, 0.25, -1.0) knotSpine
  projMesh <- meshProject tiltedPlane Nothing knotMesh

  let knotMat = MaterialSpec
        { matBaseColor      = withAlpha 0.94 cobalt
        , matBackColor      = Nothing
        , matSpecular       = 0.30
        , matShininess      = 24.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      knotSil = SilhouetteSpec (Just (StrokeStyle (Color 0.08 0.18 0.34 0.90) 0.75 [] JoinRound CapRound 4)) Nothing
      shadowMat = MaterialSpec
        { matBaseColor      = Color 0.48 0.54 0.64 0.42
        , matBackColor      = Nothing
        , matSpecular       = 0.0
        , matShininess      = 24.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Faceted
        }
      noSil = SilhouetteSpec Nothing Nothing
      obliqueStroke = StrokeStyle crimson 1.15 [] JoinRound CapRound 4
      cam = CameraSpec (6.0, -5.5, 3.6) (0.0, 0.0, -0.35) 34.0 Nothing Nothing Nothing
      scene = mempty
        { sceneMeshes =
            [ MeshNode projMesh identityMat4 shadowMat noSil
            , MeshNode knotMesh identityMat4 knotMat   knotSil
            ]
        , sceneCurves =
            [ CurveNode projCurve obliqueStroke Nothing False Nothing [] ]
        }
      view = ViewSpec cam defaultLightingSpec defaultRenderSpec Nothing
  renderScene view (Viewport 245.0 215.0) scene

buildTexWrapDemo :: FilePath -> FilePath -> Draw ()
buildTexWrapDemo outPdf outSvg = do
  leftPanel  <- buildTexWrapPanel
  rightPanel <- buildTiltedPlaneProjPanel
  let page = hcat [leftPanel, strutX 14.0, rightPanel]
  void (shipoutPdf outPdf (PdfSpec PdfOutlines Nothing) page)
  shipoutSvg outSvg page

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  res <- runMathDraw sock $
    buildTexWrapDemo "review/phase3_tex_wrap_demo.pdf" "review/phase3_tex_wrap_demo.svg"
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () -> putStrLn "Rendered review/phase3_tex_wrap_demo.{pdf,svg} via mathdraw-daemon"

main :: IO ()
main = do
  args <- getArgs
  defaultSocket <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  let (sockPath, outPdf, outSvg) = case args of
        [s, p, g] -> (s, p, g)
        [s, p]    -> (s, p, "review/phase3_tex_wrap_demo.svg")
        _         -> (defaultSocket, "review/phase3_tex_wrap_demo.pdf", "review/phase3_tex_wrap_demo.svg")
  createDirectoryIfMissing True (takeDirectory outPdf)
  createDirectoryIfMissing True (takeDirectory outSvg)
  res <- runMathDraw sockPath (buildTexWrapDemo outPdf outSvg)
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () ->
      putStrLn ("Generated Phase 3 TeX-wrap & projection deliverables: " ++ outPdf ++ ", " ++ outSvg)
