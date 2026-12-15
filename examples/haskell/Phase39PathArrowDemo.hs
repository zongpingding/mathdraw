module Main (main, renderPreview) where

import System.Exit (exitFailure)
import MathDraw.Core
import MathDraw.Core.Dual (Dual, constD)

-- Smooth 3D helical arc winding around a translucent sphere.
orbitArc :: Dual -> (Dual, Dual, Dual)
orbitArc t =
  let r = constD 1.28
  in (r * cos t, r * sin t, constD 0.42 * sin (constD 2.0 * t))

-- Build a crisp rounded rectangle using raw PDF PathCmds (moveTo/lineTo/arcTo/closePath).
roundedRectCmds :: Double -> Double -> Double -> Double -> Double -> [PathCmd]
roundedRectCmds x y w h r =
  [ moveTo (x + r, y)
  , lineTo (x + w - r, y)
  , arcTo r r 0.0 False True (x + w, y + r)
  , lineTo (x + w, y + h - r)
  , arcTo r r 0.0 False True (x + w - r, y + h)
  , lineTo (x + r, y + h)
  , arcTo r r 0.0 False True (x, y + h - r)
  , lineTo (x, y + r)
  , arcTo r r 0.0 False True (x + r, y)
  , closePath
  ]

buildDemo :: Draw ()
buildDemo = do
  let vp = viewport 225.0 195.0

  -- 1. Hand-written PDF Path2D primitives (moveTo, lineTo, cubicTo, quadTo, arcTo, closePath)
  stealthArrow <- path2d
    [ path2dItem
        [ moveTo (0.0, 0.15)
        , lineTo (1.0, 0.50)
        , lineTo (0.0, 0.85)
        , cubicTo (0.28, 0.62) (0.28, 0.38) (0.0, 0.15)
        , closePath
        ]
        (Just (rgb 0.78 0.14 0.18))
        Nothing
    ]

  -- 2. SVG path `d` string primitives parsed via pure-Rust usvg
  svgStar <- svgPath
    "M50 5 L61 36 L95 36 L68 56 L78 88 L50 68 L22 88 L32 56 L5 36 L39 36 Z"
    (Just (rgb 0.92 0.66 0.10))
    (Just (strokeSolid (rgb 0.45 0.28 0.04) 2.5))

  svgDiamond <- svgPath
    "M10 0 L20 10 L10 20 L0 10 Z"
    (Just (rgb 0.10 0.45 0.72))
    Nothing

  svgDot <- svgPath
    "M10 2 A8 8 0 1 0 10 18 A8 8 0 1 0 10 2 Z"
    (Just (rgb 0.08 0.52 0.42))
    Nothing

  -- Panel 1: Pure 2D vector sheet demonstrating PDF PathCmds, clipBy2d, and svgPath stamps
  titleL  <- textLayout "PDF Path2D + clipBy2d + svgPath" 9.5
  lblCub  <- textLayout "cubicTo / quadTo" 7.8
  lblClip <- textLayout "clipBy2d (arcTo)" 7.8
  lblSvg  <- textLayout "svgPath d=\"...\"" 7.8

  let clipCircle =
        [ moveTo (62.0, 118.0)
        , arcTo 34.0 34.0 0.0 True True (62.0, 50.0)
        , arcTo 34.0 34.0 0.0 True True (62.0, 118.0)
        , closePath
        ]
      stripeItems =
        [ path2dItem
            [ moveTo (24.0 + d, 46.0)
            , lineTo (54.0 + d, 124.0)
            ]
            Nothing
            (Just (strokeSolid (rgb 0.22 0.48 0.76 |> withAlpha 0.45) 3.2))
        | d <- [0.0, 10.0 .. 70.0]
        ]
      clipBg = path2dItem clipCircle (Just (rgb 0.92 0.96 0.99)) Nothing
      cubicRibbon = path2dItem
        [ moveTo (112.0, 122.0)
        , cubicTo (136.0, 158.0) (168.0, 88.0) (204.0, 134.0)
        , lineTo (204.0, 118.0)
        , cubicTo (168.0, 72.0) (136.0, 142.0) (112.0, 106.0)
        , closePath
        ]
        (Just (rgb 0.14 0.42 0.68 |> withAlpha 0.85))
        (Just (strokeSolid (rgb 0.08 0.22 0.38) 0.9))
      quadArch = path2dItem
        [ moveTo (112.0, 78.0)
        , quadTo (158.0, 112.0) (204.0, 78.0)
        ]
        Nothing
        (Just (strokeDashed (rgb 0.78 0.16 0.20) 1.4 4.0 2.4))
      svgCard = path2dItem
        (roundedRectCmds 112.0 22.0 96.0 46.0 7.0)
        (Just (rgb 0.96 0.97 0.98))
        (Just (strokeSolid (rgb 0.52 0.60 0.70) 0.8))
      circleOutline = path2dItem
        clipCircle
        Nothing
        (Just (strokeSolid (rgb 0.12 0.28 0.46) 1.25))

      leftScene = (
        overlay2d (clipBy2d clipCircle (Overlay2DLayer Nothing (clipBg : stripeItems) []))
        <> overlay2d
            (Overlay2DLayer
              Nothing
              [circleOutline, cubicRibbon, quadArch, svgCard]
              [ stampAsset2d 18.0 172.0 160.0 11.0 (Just (rgb 0.10 0.16 0.24)) titleL
              , stampAsset2d 28.0 34.0 68.0 8.5 (Just (rgb 0.12 0.28 0.46)) lblClip
              , stampAsset2d 124.0 144.0 68.0 8.5 (Just (rgb 0.14 0.36 0.56)) lblCub
              , stampAsset2d 122.0 54.0 60.0 8.5 (Just (rgb 0.22 0.26 0.34)) lblSvg
              , stampAsset2d 120.0 26.0 26.0 26.0 Nothing svgStar
              , stampAsset2d 154.0 31.0 18.0 16.0 Nothing stealthArrow
              , stampAsset2d 180.0 30.0 18.0 18.0 Nothing svgDiamond
              ])
        )
  pLeft <- renderWith defaultRender vp leftScene

  -- Panel 2: 3D Scene with custom Path2D/svgPath 2D markers, 3D ConeMarker3D, marker3d, and projectPoint callout
  let camR = CameraSpec (4.5, 4.0, 2.5) (0.0, 0.0, 0.0) 34.0 Nothing
      sph  = sphere (SphereSpec (0.0, 0.0, 0.0) 0.92 60 40)
      arcC = curve3d orbitArc (-0.4, 3.85) 140
      visSil = strokeSolid (rgb 0.14 0.19 0.26) 0.85
      hidSil = strokeDashed (rgb 0.20 0.28 0.38 |> withAlpha 0.65) 0.55 2.5 2.0
      sphMat = defaultMaterial
        { matBaseColor = rgb 0.72 0.83 0.94 |> withAlpha 0.60
        , matSpecular = 0.28
        , matTransparency = PerSheetGroup
        , matShading = Gouraud
        }
      calloutAnchor3D = evalCurveAtArc 0.28 arcC
      frontPt3D = (0.72, 0.58, 0.15)
      backPt3D  = (-0.75, -0.52, -0.15)

  mProj <- projectPoint camR vp calloutAnchor3D
  calloutTxt <- textLayout "projectPoint + overlay2d" 7.8
  titleR     <- textLayout "Custom 2D/3D Arrows + Callout" 9.5

  let titleOverlay = Overlay2DLayer Nothing []
        [stampAsset2d 18.0 172.0 165.0 11.0 (Just (rgb 0.10 0.16 0.24)) titleR]
      calloutLayer = case mProj of
        Nothing -> Overlay2DLayer Nothing [] []
        Just (px, py) ->
          let bx = 108.0
              by = 16.0
              bw = 102.0
              bh = 20.0
              leader = path2dItem
                [ moveTo (px, py)
                , lineTo (bx + 26.0, by + bh)
                ]
                Nothing
                (Just (strokeSolid (rgb 0.10 0.34 0.58) 0.85))
              box = path2dItem
                (roundedRectCmds bx by bw bh 4.0)
                (Just (rgb 0.97 0.98 1.0 |> withAlpha 0.96))
                (Just (strokeSolid (rgb 0.14 0.38 0.62) 0.80))
          in Overlay2DLayer Nothing [leader, box]
               [stampAsset2d (bx + 6.0) (by + 5.5) 90.0 8.5 (Just (rgb 0.10 0.24 0.42)) calloutTxt]

      rightScene = (
        (sph |> meshNode |> material sphMat |> silhouette visSil |> hiddenSilhouette hidSil)
        <> ( stroke3d
               (strokeSolid (rgb 0.78 0.14 0.18) 1.45)
               (Just (strokeDashed (rgb 0.78 0.14 0.18 |> withAlpha 0.55) 1.0 2.6 2.0))
               arcC
             |> startMarker (ScreenMarker svgDiamond 7.0 7.0 Nothing)
             |> midMarkers [(0.28, ScreenMarker stealthArrow 9.5 7.5 Nothing)]
             |> endMarker (ConeMarker3DAligned 0.095 0.28 (rgb 0.78 0.14 0.18) ConeAlignBaseTangent)
           )
        <> marker3d frontPt3D svgDot 7.0 7.0 (Just (rgb 0.06 0.54 0.40)) True
        <> marker3d backPt3D svgDot 7.0 7.0 (Just (rgb 0.06 0.54 0.40)) True
        <> overlay2d titleOverlay
        <> overlay2d calloutLayer
        ) |> lighting (LightingSpec (1.3, 1.3, 2.2) 0.36 0.64)
        |> camera camR
  pRight <- renderWith defaultRender vp rightScene

  let page = pLeft ||| strutX 12.0 ||| pRight
  outputPdf "review/phase39_path_arrow_demo.pdf" page
  outputSvg "review/phase39_path_arrow_demo.svg" page

renderPreview :: IO ()
renderPreview = do
  res <- runMathDrawDefault buildDemo
  case res of
    Right () -> putStrLn "Rendered review/phase39_path_arrow_demo.pdf and .svg"
    Left err -> do
      putStrLn ("Phase39PathArrowDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
