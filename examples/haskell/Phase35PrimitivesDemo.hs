module Main (main, renderPreview) where

import System.Exit (exitFailure)
import MathDraw.Core
import MathDraw.Core.Dual (Dual, constD)

-- 1x1 tilted spatial plane patch (triggers automatic Rust planar fast-path).
tiltedPlane :: Dual -> Dual -> (Dual, Dual, Dual)
tiltedPlane u v =
  ( u * constD 0.92 - v * constD 0.28
  , u * constD 0.25 + v * constD 0.82
  , constD 0.35 + u * constD 0.22 + v * constD 0.48
  )

-- Reference ground plane z = -1.22 to anchor vertical drop lines from P1 and P2.
groundPlane :: Dual -> Dual -> (Dual, Dual, Dual)
groundPlane u v = (u, v, constD (-1.22))

-- Smooth 3D curve cleanly piercing the rotated ellipsoid on both sides.
piercingCurve :: Dual -> (Dual, Dual, Dual)
piercingCurve t =
  ( constD 2.15 * t
  , constD 0.42 * sin (constD 1.6 * t)
  , constD 0.28 * cos (constD 1.3 * t) + constD 0.22 * t
  )

buildDemo :: Draw ()
buildDemo = do
  let vp = viewport 220.0 195.0
      hidSil = strokeDashed (rgb 0.20 0.28 0.38 |> withAlpha 0.62) 0.55 2.5 2.0
      visSil = strokeSolid (rgb 0.14 0.19 0.26) 0.90

  -- Panel 1: High-res smooth translucent rotated ellipsoid + curve-surface intersection drop lines
  ellip0 <- scale3d (1.32, 0.92, 0.82) (sphere (SphereSpec (0.0, 0.0, 0.0) 1.0 72 48))
  ellip1 <- rotateAxis (1.0, 1.0, 0.0) (pi / 5.5) ellip0
  ellip  <- rotateFromTo (0.0, 0.0, 1.0) (0.20, 0.12, 0.97) ellip1

  gPlane <- paramSurface groundPlane (-1.62, 1.62) (-1.18, 1.18) (1, 1) (False, False)

  let ray = curve3d piercingCurve (-1.38, 1.15) 140
  hits <- intersectCurveSurface ray ellip

  let dropLines =
        [ stroke3d
            (strokeDashed (rgb 0.08 0.48 0.38) 1.05 2.6 1.8)
            (Just (strokeDashed (rgb 0.08 0.48 0.38 |> withAlpha 0.45) 0.85 2.6 1.8))
            (segment3d (hx, hy, hz) (hx, hy, -1.22))
        | (hx, hy, hz) <- hits
        ]
      footSpan = case hits of
        ((x1, y1, _) : (x2, y2, _) : _) ->
          stroke3d
            (strokeSolid (rgb 0.12 0.44 0.36 |> withAlpha 0.85) 0.95)
            Nothing
            (segment3d (x1, y1, -1.22) (x2, y2, -1.22))
        _ -> mempty
      arcPt = evalCurveAtArc 0.92 ray

  hitLabels <- sequence
    [ textLabel3d (hx + 0.06, hy, hz + 0.12) ("P" ++ show idx) 9.5 (rgb 0.78 0.12 0.14)
    | (idx, (hx, hy, hz)) <- zip ([1 :: Int ..]) hits
    ]
  footLabels <- sequence
    [ textLabel3d
        (if idx == 1 then (hx - 0.24, hy + 0.12, -1.20) else (hx + 0.28, hy - 0.22, -1.24))
        ("P" ++ show idx ++ "'")
        8.5
        (rgb 0.08 0.44 0.35)
    | (idx, (hx, hy, _)) <- zip ([1 :: Int ..]) hits
    ]
  lblArc <- textLabel3d (let (mx, my, mz) = arcPt in (mx, my, mz - 0.22)) "s = 0.92" 8.5 (rgb 0.10 0.28 0.62)
  lblTex <- texLabel3d (-0.20, 0.0, 1.08) "\\mathcal{S}" 13.0 (rgb 0.10 0.14 0.22)

  let glassMat = defaultMaterial
        { matBaseColor = rgb 0.64 0.78 0.93 |> withAlpha 0.48
        , matSpecular = 0.28
        , matTransparency = PerSheetGroup
        , matShading = Gouraud
        }
      groundMat = defaultMaterial
        { matBaseColor = rgb 0.93 0.95 0.97 |> withAlpha 0.88
        , matSpecular = 0.0
        , matTransparency = PerSheetGroup
        , matShading = Faceted
        }
      groundBorder = strokeSolid (rgb 0.56 0.62 0.70 |> withAlpha 0.80) 0.65
      leftScene = (
        (gPlane |> meshNode |> material groundMat |> silhouette groundBorder)
        <> (ellip |> meshNode |> material glassMat |> silhouette visSil |> hiddenSilhouette hidSil)
        <> stroke3d (strokeSolid (crimson |> withAlpha 0.96) 1.45)
                    (Just (strokeDashed (crimson |> withAlpha 0.68) 1.05 2.8 2.0))
                    ray
        <> mconcat dropLines
        <> footSpan
        <> mconcat hitLabels
        <> mconcat footLabels
        <> lblArc
        <> lblTex
        ) |> lighting (LightingSpec (1.3, 1.2, 2.2) 0.36 0.64)
        |> camera (CameraSpec (5.1, 4.7, 2.45) (0.0, 0.0, -0.16) 34.0 Nothing)
  pLeft <- renderWith defaultRender vp leftScene

  -- Panel 2: 1x1 planar paramSurface (planar fast-path) + compound-hole text & TeX wrapping
  planePatch <- paramSurface tiltedPlane (-1.45, 1.45) (-1.0, 1.0) (1, 1) (False, False)
  plainTxt <- textLayout "MATHDRAW OA0" 14.0
  texEq    <- texAsset "\\iint K\\,dA = 2\\pi\\chi"
  svgBadge <- input "assets/p35_samples/badge_multicolor.svg"

  wrappedTxt <- wrapWith
    planePatch
    (uvRect (-1.28, 1.28) (0.35, 0.82))
    (WrapSpec 0.015 0.05)
    (defaultWrapStyle { wrapTint = (Just (rgb 0.10 0.18 0.34)) })
    (WrapAsset plainTxt)

  wrappedTex <- wrapWith
    planePatch
    (uvRect (-1.20, 1.20) (-0.30, 0.22))
    (WrapSpec 0.015 0.05)
    (defaultWrapStyle { wrapTint = (Just (rgb 0.72 0.14 0.18)) })
    (WrapAsset texEq)

  wrappedLogo <- wrapWith
    planePatch
    (uvRect (-0.55, 0.55) (-0.90, -0.38))
    (WrapSpec 0.015 0.05)
    defaultWrapStyle
    (WrapAsset svgBadge)

  lblPlanar <- textLabel3d (0.0, 0.0, 1.25) "Planar 1x1 Fast-Path" 9.0 (rgb 0.14 0.20 0.28)
  let planeMat = defaultMaterial
        { matBaseColor = rgb 0.94 0.95 0.97 |> withAlpha 0.92
        , matTransparency = PerSheetGroup
        , matShading = Faceted
        }
      rightScene = (
        (planePatch |> meshNode |> material planeMat |> silhouette visSil |> hiddenSilhouette hidSil)
        <> wrappedNode wrappedTxt
        <> wrappedNode wrappedTex
        <> wrappedNode wrappedLogo
        <> lblPlanar
        ) |> lighting (LightingSpec (1.1, 1.2, 2.4) 0.45 0.55)
        |> camera (CameraSpec (3.6, -3.4, 2.7) (0.0, 0.0, 0.30) 34.0 Nothing)
  pRight <- renderWith defaultRender vp rightScene

  let page = pLeft ||| strutX 12.0 ||| pRight
  outputPdf "review/phase35_primitives_demo.pdf" page
  outputSvg "review/phase35_primitives_demo.svg" page

renderPreview :: IO ()
renderPreview = do
  res <- runMathDrawDefault buildDemo
  case res of
    Right () -> putStrLn "Rendered review/phase35_primitives_demo.pdf and .svg"
    Left err -> do
      putStrLn ("Phase35PrimitivesDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
