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

crimson :: Color
crimson = rgb 0.80 0.14 0.22

demoLighting :: LightingSpec
demoLighting = LightingSpec (1.2, 1.4, 2.2) 0.36 0.64

demoMat :: MaterialSpec
demoMat = defaultMaterial { matCreaseAngleDeg = 35.0 }

orthoCam :: Pt3 -> Pt3 -> Double -> CameraSpec
orthoCam eye target halfH =
  defaultCamera { camEye = eye, camTarget = target, camFovDeg = 35.0 } |> withOrtho halfH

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
  let n = (a, b, c)
      denom = vNormSq n
      projPt p = vSub p (vScale ((vDot n p + d) / denom) n)
      projTan t = vSub t (vScale (vDot n t / denom) n)
  in if denom <= 1.0e-12
       then Curve3D pts tans
       else Curve3D (map projPt pts) (map projTan tans)

buildBooleanAndShadowScene :: Draw (Mesh3D, Scene3D, ViewSpec)
buildBooleanAndShadowScene = do
  sph <- meshSphere (defaultSphere { sphRadius = 1.65, sphUSegs = 64, sphVSegs = 40 })
  cyl <- meshCylinder
    (defaultCylinder { cylCenter = (0.45, 0.0, 0.0), cylRadius = 0.78, cylZMin = -2.1, cylZMax = 2.1, cylUSegs = 64, cylVSegs = 8 })

  drilled <- meshBool defaultBool BoolDifference sph cyl

  let floorPlane = planeXY (-2.05)
  orthoShadow   <- meshProject floorPlane Nothing drilled
  obliqueShadow <- meshProject floorPlane (Just (0.48, 0.28, -1.0)) drilled

  let bodyMat = demoMat |> withBaseColor (withAlpha 0.88 cobalt) |> withSpecular 0.28 |> withShading Gouraud
      bodySil = silBoth
        (strokeSolid (rgba 0.08 0.20 0.38 0.95) 0.85)
        (strokeDashed (rgba 0.96 0.86 0.35 0.92) 0.72 2.3 1.725)
      orthoMat   = demoMat |> withBaseColor (rgba 0.52 0.58 0.68 0.42) |> withSpecular 0.0
      obliqueMat = demoMat |> withBaseColor (rgba 0.78 0.48 0.42 0.36) |> withSpecular 0.0
      cam = defaultCamera { camEye = (6.2, -5.8, 3.6), camTarget = (0.3, 0.0, -0.35), camFovDeg = 34.0 }
      scene = mconcat
        [ meshNode orthoShadow   orthoMat   noSilhouette
        , meshNode obliqueShadow obliqueMat noSilhouette
        , meshNode drilled       bodyMat    bodySil
        ]
      view = defaultView |> withCamera cam |> withLighting demoLighting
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

  pipe   <- meshSweep defaultSweep (circle2d 0.24 24) pipeSpine
  ribbon <- meshSweep (defaultSweep { sweepCap = False }) (arc2d 0.32 (-pi * 0.42) (pi * 0.42) 12) ribbonSpine

  let pipeMat = demoMat |> withBaseColor (rgba 0.22 0.56 0.78 0.92) |> withSpecular 0.30 |> withShading Gouraud
      pipeSil = silBoth
        (strokeSolid (rgb 0.08 0.20 0.32) 0.80)
        (strokeDashed (rgba 0.98 0.92 0.45 0.95) 0.72 2.2 1.65)
      ribbonMat = demoMat |> withBaseColor (withAlpha 0.84 coral) |> withSpecular 0.22 |> withShading Gouraud
      ribbonSil = silBoth
        (strokeSolid (rgb 0.45 0.16 0.14) 0.70)
        (strokeDashed (rgba 0.98 0.92 0.45 0.92) 0.68 2.2 1.65)
      cam = orthoCam (5.6, -5.6, 3.2) (0.0, 0.0, 0.0) 2.55
      scene = mconcat
        [ meshNode pipe   pipeMat   pipeSil
        , meshNode ribbon ribbonMat ribbonSil
        ]
      view = defaultView |> withCamera cam |> withLighting demoLighting
  renderScene view (Viewport 230.0 205.0) scene

buildTopDownOrthoPanel :: Mesh3D -> [Curve3D] -> Draw Box2D
buildTopDownOrthoPanel drilled branches = do
  let bodyMat = demoMat |> withBaseColor (withAlpha 0.72 cobalt) |> withSpecular 0.25 |> withShading Gouraud
      bodySil = silSolid (strokeSolid (rgba 0.08 0.20 0.38 0.95) 0.85)
      projStroke = strokeSolid crimson 1.15
      projCurves =
        [ curveNode (projectCurveOntoPlane (planeXY 1.75) br) projStroke Nothing
        | br <- branches
        ]
      -- True top-down Z-collinear orthographic camera exercises safe_up_vector fallback.
      cam = orthoCam (0.0, 0.0, 7.5) (0.0, 0.0, 0.0) 2.25
      scene = mconcat (meshNode drilled bodyMat bodySil : projCurves)
      view = defaultView |> withCamera cam |> withLighting demoLighting
  renderScene view (Viewport 230.0 205.0) scene

buildPhase3Demo :: FilePath -> FilePath -> FilePath -> Draw ()
buildPhase3Demo outPdf outSvg outGlb = do
  (drilled, boolScene, boolView) <- buildBooleanAndShadowScene
  let ssiSpec = defaultSsi
        { ssiBbox          = ((-3.0, -3.0, -3.0), (3.0, 3.0, 3.0))
        , ssiTimeoutMs     = Just 3000
        , ssiTol           = 1.0e-7
        , ssiMaxTraceSteps = 2048
        }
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

  cylHost <- meshCylinder (defaultCylinder { cylCenter = (1.0, 0.0, 0.0), cylZMin = -2.2, cylZMax = 2.2 })
  let uvStyle = strokeSolid crimson 1.35
  botRight <- unwrapUV cylHost (Viewport 230.0 205.0) Nothing
    [UVCurve (CurveNode c uvStyle Nothing False Nothing []) | c <- branches]

  let page = grid2D 12.0 12.0 [[topLeft, topRight], [botLeft, botRight]]
  shipoutPdf outPdf Nothing page
  shipoutSvg outSvg page
  shipoutGlb outGlb boolScene

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  res <- runMathDrawDefault $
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
