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

circle2d :: Double -> Int -> Profile2D
circle2d r n =
  ClosedProfile
    [ let a = 2.0 * pi * fromIntegral i / fromIntegral n
      in (r * cos a, r * sin a)
    | i <- [0 .. n - 1]
    ]

projectCurveAlong :: Plane3D -> Vec3 -> Curve3D -> Curve3D
projectCurveAlong (a, b, c, d) dir (Curve3D pts tans) =
  let n = (a, b, c)
      denom = vDot n dir
      projPt p = vAdd p (vScale (-(vDot n p + d) / denom) dir)
      projTan t = vAdd t (vScale (-(vDot n t) / denom) dir)
  in if abs denom <= 1.0e-12
       then Curve3D pts tans
       else Curve3D (map projPt pts) (map projTan tans)

buildTexWrapPanel :: Draw Box2D
buildTexWrapPanel = do
  cyl <- meshCylinder (defaultCylinder { cylRadius = 1.25, cylZMin = -1.85, cylZMax = 1.85 })

  -- Vectorize LaTeX formula on-demand via DvisvgmProvider (cached in DaemonCache).
  formula <- assetFormula FormulaLaTeX "$\\mathcal{M} = S^2 \\setminus C$"
  let rect = UVRect (-1.40) 0.40 (-0.28) 0.28
      visCol = rgba 0.80 0.12 0.18 0.96
      style = WrapStyle 1.0 (Just visCol) (FadeBack (0.25 / 0.96))
  glyphs <- wrapOnto cyl rect (defaultWrap { wrapSubdivMax = 0.05 }) style (WrapAsset formula)

  -- Foreground swept bar crossing in front of the cylinder to trigger i_overlay 2D clipping.
  let barSpine = sampleCurve
        (\u -> (constD 1.65, constD (-1.55) + constD 3.10 * u, constD (-0.65) + constD 1.30 * u))
        (0.0, 1.0)
        28
  fgBar <- meshSweep defaultSweep (circle2d 0.20 20) barSpine

  let cylMat = demoMat |> withBaseColor (rgba 0.78 0.84 0.90 0.72) |> withSpecular 0.24 |> withShading Gouraud
      cylSil = silBoth
        (strokeSolid (rgba 0.14 0.22 0.32 0.92) 0.80)
        (strokeDashed (rgba 0.98 0.88 0.36 0.90) 0.68 2.3 1.725)
      barMat = demoMat |> withBaseColor coral |> withSpecular 0.28 |> withShading Gouraud
      barSil = silSolid (strokeSolid (rgb 0.45 0.16 0.14) 0.75)
      cam = defaultCamera { camEye = (5.4, -4.4, 2.2), camTarget = (0.1, 0.0, 0.0), camFovDeg = 34.0 }
      scene = mconcat
        [ meshNode cyl   cylMat cylSil
        , meshNode fgBar barMat barSil
        , wrappedNode glyphs
        ]
      view = defaultView |> withCamera cam |> withLighting demoLighting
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
  knotMesh <- meshSweep (defaultSweep { sweepCap = False }) (circle2d 0.16 18) knotSpine

  -- Arbitrary tilted plane constructed from 3 non-collinear points.
  let p0 = (-2.0, -2.0, -1.35)
      p1 = ( 2.0, -2.0, -1.85)
      p2 = (-2.0,  2.0, -1.55)
      tiltedPlane = planeFromPointNormal p0 (vCross (vSub p1 p0) (vSub p2 p0))
      projCurve   = projectCurveAlong tiltedPlane (0.35, 0.25, -1.0) knotSpine
  projMesh <- meshProject tiltedPlane Nothing knotMesh

  let knotMat   = demoMat |> withBaseColor (withAlpha 0.94 cobalt) |> withSpecular 0.30 |> withShading Gouraud
      knotSil   = silSolid (strokeSolid (rgba 0.08 0.18 0.34 0.90) 0.75)
      shadowMat = demoMat |> withBaseColor (rgba 0.48 0.54 0.64 0.42) |> withSpecular 0.0
      cam = defaultCamera { camEye = (6.0, -5.5, 3.6), camTarget = (0.0, 0.0, -0.35), camFovDeg = 34.0 }
      scene = mconcat
        [ meshNode projMesh shadowMat noSilhouette
        , meshNode knotMesh knotMat   knotSil
        , curveNode projCurve (strokeSolid crimson 1.15) Nothing
        ]
      view = defaultView |> withCamera cam |> withLighting demoLighting
  renderScene view (Viewport 245.0 215.0) scene

buildTexWrapDemo :: FilePath -> FilePath -> Draw ()
buildTexWrapDemo outPdf outSvg = do
  leftPanel  <- buildTexWrapPanel
  rightPanel <- buildTiltedPlaneProjPanel
  let page = hcatSep 14.0 [leftPanel, rightPanel]
  shipoutPdf outPdf Nothing page
  shipoutSvg outSvg page

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  res <- runMathDrawDefault $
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
