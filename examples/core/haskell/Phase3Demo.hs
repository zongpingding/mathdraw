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

orthoCam :: Pt3 -> Pt3 -> Double -> CameraSpec
orthoCam eye target halfH = CameraSpec eye target 35.0 (Just halfH) Nothing Nothing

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

arc2d :: Double -> Double -> Double -> Int -> Profile2D
arc2d r a0 a1 n =
  OpenProfile
    [ let a = a0 + (a1 - a0) * fromIntegral i / fromIntegral n
      in (r * cos a, r * sin a)
    | i <- [0 .. n]
    ]

projectCurveOntoPlane :: Plane3D -> Curve3D -> Curve3D
projectCurveOntoPlane (a, b, c, d) (Curve3D pts tans) =
  let denom = a * a + b * b + c * c
      projPt (x, y, z) =
        let s = (a * x + b * y + c * z + d) / denom
        in (x - s * a, y - s * b, z - s * c)
      projTan (tx, ty, tz) =
        let s = (a * tx + b * ty + c * tz) / denom
        in (tx - s * a, ty - s * b, tz - s * c)
  in if denom <= 1.0e-12
       then Curve3D pts tans
       else Curve3D (map projPt pts) (map projTan tans)

buildBooleanAndShadowScene :: Draw (Mesh3D, Scene3D, ViewSpec)
buildBooleanAndShadowScene = do
  sph <- meshSphere (SphereSpec (0.0, 0.0, 0.0) 1.65 64 40)
  cyl <- meshCylinder (CylinderSpec (0.45, 0.0, 0.0) 0.78 (-2.1) 2.1 64 8 True)

  drilled <- meshBool (BoolSpec SolverAuto 35.0) BoolDifference sph cyl

  let floorPlane = (0.0, 0.0, 1.0, 2.05)
  orthoShadow   <- meshProject floorPlane Nothing drilled
  obliqueShadow <- meshProject floorPlane (Just (0.48, 0.28, -1.0)) drilled

  let bodyMat = MaterialSpec
        { matBaseColor      = withAlpha 0.88 cobalt
        , matBackColor      = Nothing
        , matSpecular       = 0.28
        , matShininess      = 24.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      bodySil = SilhouetteSpec
        (Just (StrokeStyle (Color 0.08 0.20 0.38 0.95) 0.85 [] JoinRound CapRound 4))
        (Just (StrokeStyle (Color 0.96 0.86 0.35 0.92) 0.72 [2.3, 1.725] JoinRound CapRound 4))
      orthoMat = MaterialSpec
        { matBaseColor      = Color 0.52 0.58 0.68 0.42
        , matBackColor      = Nothing
        , matSpecular       = 0.0
        , matShininess      = 24.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Faceted
        }
      obliqueMat = MaterialSpec
        { matBaseColor      = Color 0.78 0.48 0.42 0.36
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
      cam = CameraSpec (6.2, -5.8, 3.6) (0.3, 0.0, -0.35) 34.0 Nothing Nothing Nothing
      scene = mempty
        { sceneMeshes =
            [ MeshNode orthoShadow   identityMat4 orthoMat   noSil
            , MeshNode obliqueShadow identityMat4 obliqueMat noSil
            , MeshNode drilled       identityMat4 bodyMat    bodySil
            ]
        }
      view = ViewSpec cam defaultLightingSpec defaultRenderSpec Nothing
  pure (drilled, scene, view)

buildOrthoHlrPanel :: Draw Box2D
buildOrthoHlrPanel = do
  let freq = 1.65 * pi :: Double
      pipeSpine = sampleCurve
        (\u ->
          let a = constD freq * u
          in (constD (-0.85) + constD 0.75 * sin a, constD 0.85 * cos a, constD 1.55 * u)
        )
        (-1.0, 1.0)
        64
      ribbonSpine = sampleCurve
        (\u ->
          let a = constD (1.15 * pi) * u
          in (constD 1.05 + constD 0.48 * cos a, constD 0.58 * sin a, constD 1.65 * u)
        )
        (-1.0, 1.0)
        64

  pipe   <- meshSweep (SweepSpec True Nothing 1.0e-4) (circle2d 0.24 24) pipeSpine
  ribbon <- meshSweep (SweepSpec False Nothing 1.0e-4) (arc2d 0.32 (-pi * 0.42) (pi * 0.42) 12) ribbonSpine

  let pipeMat = MaterialSpec
        { matBaseColor      = Color 0.22 0.56 0.78 0.92
        , matBackColor      = Nothing
        , matSpecular       = 0.30
        , matShininess      = 24.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      pipeSil = SilhouetteSpec
        (Just (StrokeStyle (rgb 0.08 0.20 0.32) 0.80 [] JoinRound CapRound 4))
        (Just (StrokeStyle (Color 0.98 0.92 0.45 0.95) 0.72 [2.2, 1.65] JoinRound CapRound 4))
      ribbonMat = MaterialSpec
        { matBaseColor      = withAlpha 0.84 coral
        , matBackColor      = Nothing
        , matSpecular       = 0.22
        , matShininess      = 24.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      ribbonSil = SilhouetteSpec
        (Just (StrokeStyle (rgb 0.45 0.16 0.14) 0.70 [] JoinRound CapRound 4))
        (Just (StrokeStyle (Color 0.98 0.92 0.45 0.92) 0.68 [2.2, 1.65] JoinRound CapRound 4))
      cam = orthoCam (5.6, -5.6, 3.2) (0.0, 0.0, 0.0) 2.55
      scene = mempty
        { sceneMeshes =
            [ MeshNode pipe   identityMat4 pipeMat   pipeSil
            , MeshNode ribbon identityMat4 ribbonMat ribbonSil
            ]
        }
      view = ViewSpec cam defaultLightingSpec defaultRenderSpec Nothing
  renderScene view (Viewport 230.0 205.0) scene

buildTopDownOrthoPanel :: Mesh3D -> [Curve3D] -> Draw Box2D
buildTopDownOrthoPanel drilled branches = do
  let bodyMat = MaterialSpec
        { matBaseColor      = withAlpha 0.72 cobalt
        , matBackColor      = Nothing
        , matSpecular       = 0.25
        , matShininess      = 24.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      bodySil = SilhouetteSpec (Just (StrokeStyle (Color 0.08 0.20 0.38 0.95) 0.85 [] JoinRound CapRound 4)) Nothing
      projStroke = StrokeStyle crimson 1.15 [] JoinRound CapRound 4
      projCurves =
        [ CurveNode (projectCurveOntoPlane (0.0, 0.0, 1.0, -1.75) br) projStroke Nothing False Nothing []
        | br <- branches
        ]
      -- True top-down Z-collinear orthographic camera exercises safe_up_vector fallback.
      cam = orthoCam (0.0, 0.0, 7.5) (0.0, 0.0, 0.0) 2.25
      scene = mempty
        { sceneMeshes = [MeshNode drilled identityMat4 bodyMat bodySil]
        , sceneCurves = projCurves
        }
      view = ViewSpec cam defaultLightingSpec defaultRenderSpec Nothing
  renderScene view (Viewport 230.0 205.0) scene

buildPhase3Demo :: FilePath -> FilePath -> FilePath -> Draw ()
buildPhase3Demo outPdf outSvg outGlb = do
  (drilled, boolScene, boolView) <- buildBooleanAndShadowScene
  let ssiSpec = SsiSpec ((-3.0, -3.0, -3.0), (3.0, 3.0, 3.0)) 24 (Just 3000) 12 1.0e-7 2048 False
  ssiRes <- intersectSurfaces ssiSpec
    (ImplicitEq "x^2 + y^2 + z^2 == 4")
    (ImplicitEq "(x - 1)^2 + y^2 == 1")
  let branches = ssiBranches ssiRes
  case branches of
    [] -> drawError (DrawError "EMPTY_SSI" "No intersection branches found")
    _  -> pure ()

  topLeft  <- renderScene boolView (Viewport 230.0 205.0) boolScene
  topRight <- buildOrthoHlrPanel
  botLeft  <- buildTopDownOrthoPanel drilled branches

  cylHost <- meshCylinder (CylinderSpec (1.0, 0.0, 0.0) 1.0 (-2.2) 2.2 48 12 True)
  let uvStyle = StrokeStyle crimson 1.35 [] JoinRound CapRound 4
  botRight <- unwrapUV cylHost (Viewport 230.0 205.0) Nothing
    [UVCurve (CurveNode c uvStyle Nothing False Nothing []) | c <- branches]

  let row1 = hcat [topLeft, strutX 12.0, topRight]
      row2 = hcat [botLeft, strutX 12.0, botRight]
      page = vcat [row1, strutY 12.0, row2]
  void (shipoutPdf outPdf (PdfSpec PdfOutlines Nothing) page)
  shipoutSvg outSvg page
  shipoutGlb outGlb boolScene

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  res <- runMathDraw sock $
    buildPhase3Demo "review/phase3_demo.pdf" "review/phase3_demo.svg" "review/phase3_demo.glb"
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () -> putStrLn "Rendered review/phase3_demo.{pdf,svg,glb} via mathdraw-daemon"

main :: IO ()
main = do
  args <- getArgs
  defaultSocket <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  let (sockPath, outPdf, outSvg, outGlb) = case args of
        [s, p, g, b] -> (s, p, g, b)
        [s, p]       -> (s, p, "review/phase3_demo.svg", "review/phase3_demo.glb")
        _            -> (defaultSocket, "review/phase3_demo.pdf", "review/phase3_demo.svg", "review/phase3_demo.glb")
  createDirectoryIfMissing True (takeDirectory outPdf)
  createDirectoryIfMissing True (takeDirectory outSvg)
  createDirectoryIfMissing True (takeDirectory outGlb)
  res <- runMathDraw sockPath (buildPhase3Demo outPdf outSvg outGlb)
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () ->
      putStrLn ("Generated Phase 3 EDSL deliverables: " ++ outPdf ++ ", " ++ outSvg ++ ", " ++ outGlb)
