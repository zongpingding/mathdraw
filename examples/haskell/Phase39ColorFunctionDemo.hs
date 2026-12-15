module Main (main, renderPreview) where

import System.Exit (exitFailure)
import MathDraw.Core
import MathDraw.Core.Dual (Dual, constD)

-- 3D spherical spiral winding from south pole to north pole on radius R = 1.06
sphericalSpiral :: Dual -> (Dual, Dual, Dual)
sphericalSpiral t =
  let r   = constD 1.06
      lat = constD 1.38 * t
      lon = constD 14.0 * t
  in (r * cos lat * cos lon, r * cos lat * sin lon, r * sin lat)

-- Smooth 3D harmonic wave surface z = 0.42 * cos(1.6*x) * sin(1.6*y)
waveSurf :: Dual -> Dual -> (Dual, Dual, Dual)
waveSurf x y =
  (x, y, constD 0.42 * cos (constD 1.6 * x) * sin (constD 1.6 * y))

waveZ :: Double -> Double -> Double
waveZ x y = 0.42 * cos (1.6 * x) * sin (1.6 * y)

-- Space trajectory gliding smoothly just above the wave surface
waveOrbit :: Dual -> (Dual, Dual, Dual)
waveOrbit t =
  let x = constD 1.32 * cos t
      y = constD 1.32 * sin (constD 2.0 * t) * constD 0.85
      z = constD 0.42 * cos (constD 1.6 * x) * sin (constD 1.6 * y) + constD 0.16
  in (x, y, z)

scaledW :: Double -> Asset2D -> Double
scaledW targetH a = targetH * assetWidthPt a / max 1.0e-3 (assetHeightPt a)

colorbarOverlay :: Colormap -> String -> String -> String -> String -> Draw Overlay2DLayer
colorbarOverlay pal loTxt hiTxt titleTxt subTxt = do
  aLo  <- textLayout loTxt 6.8
  aHi  <- textLayout hiTxt 6.8
  aTit <- textLayout titleTxt 9.0
  aSub <- textLayout subTxt 7.2
  let x0 = 198.0
      y0 = 24.0
      bw = 7.5
      bh = 108.0
      nSegs = 28 :: Int
      dy = bh / fromIntegral nSegs
      rects =
        [ path2dItem
            [ moveTo (x0, y0 + dy * fromIntegral i)
            , lineTo (x0 + bw, y0 + dy * fromIntegral i)
            , lineTo (x0 + bw, y0 + dy * fromIntegral (i + 1) + 0.35)
            , lineTo (x0, y0 + dy * fromIntegral (i + 1) + 0.35)
            , closePath
            ]
            (Just (evalColormapHs pal ((fromIntegral i + 0.5) / fromIntegral nSegs)))
            Nothing
        | i <- [0 .. nSegs - 1]
        ]
      frame = path2dItem
        [ moveTo (x0, y0), lineTo (x0 + bw, y0)
        , lineTo (x0 + bw, y0 + bh), lineTo (x0, y0 + bh), closePath
        ]
        Nothing
        (Just (strokeSolid (rgb 0.24 0.28 0.34) 0.55))
      tickH = 7.0
      loW = scaledW tickH aLo
      hiW = scaledW tickH aHi
      loX = min (221.0 - loW) (x0 + bw * 0.5 - loW * 0.5)
      hiX = min (221.0 - hiW) (x0 + bw * 0.5 - hiW * 0.5)
  return $ Overlay2DLayer
    Nothing
    (rects ++ [frame])
    [ stampAsset2d 12.0 175.0 (min 185.0 (scaledW 9.5 aTit)) 9.5 (Just (rgb 0.10 0.16 0.24)) aTit
    , stampAsset2d 12.0 163.0 (min 185.0 (scaledW 7.2 aSub)) 7.2 (Just (rgb 0.36 0.42 0.50)) aSub
    , stampAsset2d loX (y0 - 11.0) loW tickH (Just (rgb 0.18 0.22 0.28)) aLo
    , stampAsset2d hiX (y0 + bh + 4.0) hiW tickH (Just (rgb 0.18 0.22 0.28)) aHi
    ]

buildDemo :: Draw ()
buildDemo = do
  let vp = viewport 225.0 195.0
      visSil = strokeSolid (rgb 0.16 0.20 0.28 |> withAlpha 0.85) 0.75
      hidSil = strokeDashed (rgb 0.24 0.30 0.40 |> withAlpha 0.45) 0.45 2.4 2.0

  -- Panel 1: Curve3D ColorFunction (height-colored spherical spiral with HLR hidden dashed gradient)
  let sph = sphere (SphereSpec (0.0, 0.0, 0.0) 0.96 60 40)
      sphMat = defaultMaterial
        { matBaseColor = rgb 0.80 0.86 0.93 |> withAlpha 0.58
        , matSpecular = 0.28
        , matTransparency = PerSheetGroup
        , matShading = Gouraud
        }
      spiral = curve3d sphericalSpiral (-0.98, 0.98) 240
      spiralColFn (_, _, z) _ = evalColormapHs Turbo ((z + 1.06) / 2.12)
      visCurve = strokeSolid (rgb 0.0 0.0 0.0) 1.85
      hidCurve = Just (strokeDashed (rgb 0.0 0.0 0.0 |> withAlpha 0.50) 1.25 2.8 2.2)
  ov1 <- colorbarOverlay Turbo "-z" "+z" "Curve3D ColorFunction" "Spherical spiral (Turbo + HLR)"
  let sc1 = (
        (sph |> meshNode |> material sphMat |> silhouette visSil |> hiddenSilhouette hidSil)
        <> colorFunctionCurve spiralColFn visCurve hidCurve spiral
        <> overlay2d ov1
        ) |> lighting (LightingSpec (1.4, 1.3, 2.3) 0.38 0.62)
        |> camera (CameraSpec (3.9, 3.5, 2.0) (0.18, 0.0, 0.06) 34.0 Nothing)
  p1 <- renderWith defaultRender vp sc1

  -- Panel 2: Combined Surface ColorFunction (Plasma) + Curve ColorFunction (Viridis)
  waveM <- paramSurfaceWithScalar (ScalarSpec Plasma AutoRange)
    waveSurf
    waveZ
    (-1.55, 1.55) (-1.55, 1.55) (52, 52) (False, False)
  let surfMat = defaultMaterial
        { matBaseColor = rgb 1.0 1.0 1.0 |> withAlpha 0.94
        , matSpecular = 0.20
        , matTransparency = PerFacet
        , matShading = Gouraud
        }
      orbitC = curve3d waveOrbit (0.0, 2.0 * pi) 200
      orbitColFn _ t = evalColormapHs Viridis t
      visOrb = strokeSolid (rgb 0.0 0.0 0.0) 2.10
      hidOrb = Just (strokeDashed (rgb 0.0 0.0 0.0 |> withAlpha 0.50) 1.30 2.6 2.0)
  ov2 <- colorbarOverlay Plasma "min z" "max z" "Surface + Curve ColorFunction" "Plasma surface + Viridis trajectory"
  let sc2 = (
        (waveM |> meshNode |> material surfMat |> silhouette visSil)
        <> colorFunctionCurve orbitColFn visOrb hidOrb orbitC
        <> overlay2d ov2
        ) |> lighting (LightingSpec (1.3, 1.4, 2.5) 0.46 0.54)
        |> camera (CameraSpec (4.5, 4.1, 3.2) (0.24, 0.0, 0.14) 34.0 Nothing)
  p2 <- renderWith defaultRender vp sc2

  let page = p1 ||| strutX 12.0 ||| p2
  outputPdf "review/phase39_colorfunction_demo.pdf" page
  outputSvg "review/phase39_colorfunction_demo.svg" page

renderPreview :: IO ()
renderPreview = do
  res <- runMathDrawDefault buildDemo
  case res of
    Right () -> putStrLn "Rendered review/phase39_colorfunction_demo.pdf and .svg"
    Left err -> do
      putStrLn ("Phase39ColorFunctionDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
