module Main (main, renderPreview) where

import System.Exit (exitFailure)
import MathDraw.Core
import MathDraw.Core.Dual (Dual, constD)

torusSurface :: Double -> Double -> Dual -> Dual -> (Dual, Dual, Dual)
torusSurface bigR smallR u v =
  let rTerm = constD bigR + constD smallR * cos v
  in (rTerm * cos u, rTerm * sin u, constD smallR * sin v)

saddleSurface :: Dual -> Dual -> (Dual, Dual, Dual)
saddleSurface u v = (u, v, constD 0.36 * (u * u - v * v))

-- Primary (1, 2) + harmonic wave curve on the torus.
torusWaveA :: Double -> Double -> Dual -> (Dual, Dual, Dual)
torusWaveA bigR smallR t =
  let u = t
      v = constD 2.0 * t + constD 0.45 * sin (constD 3.0 * t)
      rTerm = constD bigR + constD (smallR + 0.015) * cos v
  in (rTerm * cos u, rTerm * sin u, constD (smallR + 0.015) * sin v)

-- Complementary (1, -1) braided wave curve on the torus for a richer UV atlas.
torusWaveB :: Double -> Double -> Dual -> (Dual, Dual, Dual)
torusWaveB bigR smallR t =
  let u = t
      v = constD (-1.0) * t + constD 0.38 * cos (constD 2.0 * t) + constD 1.15
      rTerm = constD bigR + constD (smallR + 0.015) * cos v
  in (rTerm * cos u, rTerm * sin u, constD (smallR + 0.015) * sin v)

-- Gentle S-wave spine for an unoccluded open swept ribbon facing the camera.
ribbonSpine :: Dual -> (Dual, Dual, Dual)
ribbonSpine t =
  ( constD 1.12 * t
  , constD 0.24 * sin (constD 2.2 * t)
  , constD 0.20 * cos (constD 1.8 * t)
  )

buildDemo :: Draw ()
buildDemo = do
  let vp = viewport 195.0 175.0
      hidSil = strokeDashed (rgb 0.22 0.28 0.36 |> withAlpha 0.65) 0.55 2.5 2.0
      visSil = strokeSolid (rgb 0.14 0.18 0.24) 0.90

  -- 1. Pure-Rust external asset imports (SVG, multi-page PDF, raster PNG)
  svgBadge <- input "assets/p35_samples/badge_multicolor.svg"
  pdfDoc   <- inputPdfDoc "assets/p35_samples/atlas_multipage.pdf"
  pdfP1    <- pdfPage 1 pdfDoc
  pdfP2    <- pdfPage 2 pdfDoc
  pngGrid  <- input "assets/p35_samples/earth_grid.png"

  -- Panel 1: Torus paramSurface + multi-color SVG + braided harmonic curves
  torus <- paramSurface (torusSurface 1.55 0.58) (-pi, pi) (-pi, pi) (60, 36) (True, True)
  wrappedSvg <- wrapWith
    torus
    (uvRect (-0.60, 0.70) (-0.65, 0.75))
    (WrapOptions 0.025 0.05)
    defaultWrapStyle
    (WrapAsset svgBadge)
  let waveA = curve3d (torusWaveA 1.55 0.58) (-pi, pi) 240
      waveB = curve3d (torusWaveB 1.55 0.58) (-pi, pi) 220
      meridians =
        [ curve3d (\v -> torusSurface 1.55 0.595 (constD u0) v) (-pi, pi) 72
        | u0 <- [-pi / 2.0, 0.0, pi / 2.0]
        ]
      parallels =
        [ curve3d (\u -> torusSurface 1.55 0.595 u (constD v0)) (-pi, pi) 96
        | v0 <- [-pi / 2.0, 0.0, pi / 2.0]
        ]
      waveAVis = strokeSolid (crimson |> withAlpha 0.96) 1.40
      waveAHid = strokeDashed (crimson |> withAlpha 0.48) 0.85 2.5 2.0
      waveBVis = strokeSolid (rgb 0.07 0.52 0.46 |> withAlpha 0.95) 1.30
      waveBHid = strokeDashed (rgb 0.07 0.52 0.46 |> withAlpha 0.45) 0.80 2.5 2.0
      gridStroke = strokeSolid (rgb 0.48 0.58 0.70 |> withAlpha 0.42) 0.55
      axisStroke = strokeSolid (rgb 0.30 0.42 0.58 |> withAlpha 0.65) 0.75
  lblP1 <- textLabel3d (-0.55, 0.0, 1.05) "Torus + SVG" 9.0 (rgb 0.10 0.16 0.24)
  let torusMat = defaultMat
        { matBaseColor = rgb 0.78 0.85 0.93 |> withAlpha 0.72
        , matTransparency = PerSheetGroup
        , matShading = Gouraud
        }
      torusScene = (
        (torus |> meshNode |> material torusMat |> silhouetteBoth visSil hidSil)
        <> wrappedNode wrappedSvg
        <> stroke3d waveAVis (Just waveAHid) waveA
        <> stroke3d waveBVis (Just waveBHid) waveB
        <> lblP1
        ) |> lighting (LightingSpec (1.2, 1.4, 2.2) 0.36 0.64)
        |> camera (CameraSpec (4.8, 3.6, 3.1) (0.0, 0.0, 0.0) 34.0 Nothing)
  p1 <- renderWith defaultRenderOptions vp torusScene

  -- Panel 2: Rich UV unwrap of torus braided curves + UV grid + multi-color SVG
  let gridCurves =
        [ Curve3D (curveDataPts c) (if i == (1 :: Int) then axisStroke else gridStroke) Nothing Nothing
        | (i, c) <- zip [0 ..] meridians
        ]
        ++ [ Curve3D (curveDataPts c) (if i == (1 :: Int) then axisStroke else gridStroke) Nothing Nothing
           | (i, c) <- zip [0 ..] parallels
           ]
  p2 <- unwrapUVItems
    torus
    vp
    (UVDecal wrappedSvg : map UVCurve ( gridCurves
      ++ [ Curve3D (curveDataPts waveB) waveBVis Nothing Nothing
         , Curve3D (curveDataPts waveA) waveAVis Nothing Nothing
         ]
    ))

  -- Panel 3: Sphere (PDF page 1) + Front-facing S-wave Swept Open Ribbon (PDF page 2)
  let sph = sphere (SphereSpec (-1.20, 0.0, 0.0) 1.02 56 36)
  wrappedP1 <- wrapWith
    sph
    (uvRect (0.85, 2.25) (0.85, 2.05))
    (WrapOptions 0.02 0.05)
    defaultWrapStyle
    (WrapAsset pdfP1)
  let spine = curve3d ribbonSpine (-1.0, 1.0) 44
      -- Open shallow arc profile; rotateX (-pi / 2.2) turns the wrapped +normal face toward the +Y camera
      arcProf = arc2d 0.92 (-0.68) 0.68 18
  ribbonRaw <- sweep arcProf (defaultSweep { sweepCap = False }) spine
  ribbonRot <- rotateX (-2.45) ribbonRaw
  let ribbon = translate3d (1.30, 0.15, 0.0) ribbonRot
  wrappedP2 <- wrapWith
    ribbon
    (uvRect (0.08, 0.92) (0.08, 0.92))
    (WrapOptions 0.02 0.05)
    defaultWrapStyle
    (WrapAsset pdfP2)
  lblP3a <- textLabel3d (-0.65, 0.0, 1.24) "PDF p.1" 8.5 (rgb 0.10 0.22 0.45)
  lblP3b <- textLabel3d (1.45, 0.0, 1.24) "PDF p.2 (Sweep)" 8.5 (rgb 0.10 0.38 0.30)
  let sphMat = defaultMat
        { matBaseColor = rgb 0.86 0.89 0.94 |> withAlpha 0.84
        , matTransparency = PerSheetGroup
        , matShading = Gouraud
        }
      ribMat = defaultMat
        { matBaseColor = rgb 0.92 0.88 0.81 |> withAlpha 0.92
        , matTransparency = PerFacet
        , matShading = Gouraud
        }
      pdfScene = (
        (sph |> meshNode |> material sphMat |> silhouetteBoth visSil hidSil)
        <> (ribbon |> meshNode |> material ribMat |> silhouetteBoth visSil hidSil)
        <> wrappedNode wrappedP1
        <> wrappedNode wrappedP2
        <> lblP3a
        <> lblP3b
        ) |> lighting (LightingSpec (1.4, 1.6, 2.1) 0.38 0.62)
        |> camera (CameraSpec (0.1, 7.6, 2.6) (0.1, 0.0, 0.0) 34.0 Nothing)
  p3 <- renderWith defaultRenderOptions vp pdfScene

  -- Panel 4: Saddle paramSurface + Raster PNG image (inverse-UV + vector clip)
  saddle <- paramSurface saddleSurface (-1.4, 1.4) (-1.4, 1.4) (36, 36) (False, False)
  wrappedPng <- wrapWith
    saddle
    (uvRect (-1.15, 1.15) (-1.15, 1.15))
    (WrapOptions 0.02 0.05)
    defaultWrapStyle
    (WrapAsset pngGrid)
  lblP4 <- textLabel3d (0.0, 0.0, 1.05) "Saddle + PNG" 9.0 (rgb 0.12 0.20 0.32)
  let sadMat = defaultMat
        { matBaseColor = rgb 0.84 0.87 0.90 |> withAlpha 0.85
        , matTransparency = PerFacet
        , matShading = Gouraud
        }
      sadScene = (
        (saddle |> meshNode |> material sadMat |> silhouetteBoth visSil hidSil)
        <> wrappedNode wrappedPng
        <> lblP4
        ) |> lighting (LightingSpec (1.2, 1.1, 2.2) 0.36 0.64)
        |> camera (CameraSpec (4.2, 3.8, 3.1) (0.0, 0.0, 0.0) 34.0 Nothing)
  p4 <- renderWith defaultRenderOptions vp sadScene

  let page = (p1 ||| strutX 10.0 ||| p2) === strutY 10.0 === (p3 ||| strutX 10.0 ||| p4)
  outputPdf "review/phase35_wrap_demo.pdf" page
  outputSvg "review/phase35_wrap_demo.svg" page

renderPreview :: IO ()
renderPreview = do
  res <- runMathDrawDefault buildDemo
  case res of
    Right () -> putStrLn "Rendered review/phase35_wrap_demo.pdf and .svg"
    Left err -> do
      putStrLn ("Phase35WrapDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
