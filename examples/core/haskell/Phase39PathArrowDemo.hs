module Main (main, renderPreview) where

import Control.Monad (void)
import Data.Maybe (fromMaybe)
import MathDraw.Core
import MathDraw.Core.Dual (Dual, constD, evalWithDeriv)
import System.Directory (createDirectoryIfMissing)
import System.Environment (lookupEnv)
import System.Exit (exitFailure)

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

strokeSolid :: Color -> Double -> StrokeStyle
strokeSolid c w = StrokeStyle c w [] JoinRound CapRound 4

strokeDashed :: Color -> Double -> Double -> Double -> StrokeStyle
strokeDashed c w d g = StrokeStyle c w [d, g] JoinRound CapRound 4

defaultFlatten :: AssetFlattenSpec
defaultFlatten = AssetFlattenSpec 8

defaultTextLayout :: TextSpec
defaultTextLayout = TextSpec (FontSpec BundledFont 0 []) (ShapingSpec [] Nothing Nothing Nothing) 10

defaultRenderSpec :: RenderSpec
defaultRenderSpec = RenderSpec HiddenLine OpaqueOnly Nothing Nothing

defaultLightingSpec :: LightingSpec
defaultLightingSpec = LightingSpec (1.2, 1.4, 2.2) 0.36 0.64

defaultCamSpec :: CameraSpec
defaultCamSpec = CameraSpec (4.5, 4.0, 2.5) (0.0, 0.0, 0.0) 34.0 Nothing Nothing Nothing

-- Smooth 3D helical arc winding around a translucent sphere.
orbitArc :: Dual -> (Dual, Dual, Dual)
orbitArc t =
  let r = constD 1.28
  in (r * cos t, r * sin t, constD 0.42 * sin (constD 2.0 * t))

sampleCurve :: (Dual -> (Dual, Dual, Dual)) -> (Double, Double) -> Int -> Curve3D
sampleCurve f (t0, t1) n =
  let pairs =
        [ evalWithDeriv f (t0 + (t1 - t0) * fromIntegral i / fromIntegral n)
        | i <- [0 .. n]
        ]
  in Curve3D (map fst pairs) (map snd pairs)

dist3 :: Pt3 -> Pt3 -> Double
dist3 (x0, y0, z0) (x1, y1, z1) =
  let dx = x1 - x0
      dy = y1 - y0
      dz = z1 - z0
  in sqrt (dx * dx + dy * dy + dz * dz)

evalCurveAtArc :: Double -> Curve3D -> Pt3
evalCurveAtArc frac c =
  case curvePoints c of
    [] -> (0.0, 0.0, 0.0)
    [p] -> p
    pts ->
      let segLens = zipWith dist3 pts (tail pts)
          cumLens = scanl (+) 0.0 segLens
          total = last cumLens
          target = max 0.0 (min 1.0 frac) * total
          walk ((p0, l0) : (p1, l1) : rest)
            | target <= l1 || null rest =
                let spanLen = l1 - l0
                    u = if spanLen <= 1.0e-12 then 0.0 else (target - l0) / spanLen
                    (x0, y0, z0) = p0
                    (x1, y1, z1) = p1
                in (x0 + u * (x1 - x0), y0 + u * (y1 - y0), z0 + u * (z1 - z0))
            | otherwise = walk ((p1, l1) : rest)
          walk [(p0, _)] = p0
          walk [] = (0.0, 0.0, 0.0)
      in walk (zip pts cumLens)

-- Build a crisp rounded rectangle using raw PDF PathCmds.
roundedRectCmds :: Double -> Double -> Double -> Double -> Double -> [PathCmd]
roundedRectCmds x y w h r =
  [ MoveTo (x + r, y)
  , LineTo (x + w - r, y)
  , ArcTo r r 0.0 False True (x + w, y + r)
  , LineTo (x + w, y + h - r)
  , ArcTo r r 0.0 False True (x + w - r, y + h)
  , LineTo (x + r, y + h)
  , ArcTo r r 0.0 False True (x, y + h - r)
  , LineTo (x, y + r)
  , ArcTo r r 0.0 False True (x + r, y)
  , ClosePath
  ]

buildDemo :: Draw ()
buildDemo = do
  let vp = Viewport 225.0 195.0
      inkDark = rgb 0.10 0.16 0.24

  -- 1. Hand-written PDF Path2D primitives
  stealthArrow <- assetPath
    [ Path2DItem
        [ MoveTo (0.0, 0.15)
        , LineTo (1.0, 0.50)
        , LineTo (0.0, 0.85)
        , CubicTo (0.28, 0.62) (0.28, 0.38) (0.0, 0.15)
        , ClosePath
        ]
        (Just (rgb 0.78 0.14 0.18))
        FillNonZero
        Nothing
    ]

  -- 2. SVG path `d` string primitives parsed via pure-Rust usvg
  svgStar <- assetSvgPath defaultFlatten
    "M50 5 L61 36 L95 36 L68 56 L78 88 L50 68 L22 88 L32 56 L5 36 L39 36 Z"
    (Just (rgb 0.92 0.66 0.10))
    (Just (strokeSolid (rgb 0.45 0.28 0.04) 2.5))

  svgDiamond <- assetSvgPath defaultFlatten
    "M10 0 L20 10 L10 20 L0 10 Z"
    (Just (rgb 0.10 0.45 0.72))
    Nothing

  svgDot <- assetSvgPath defaultFlatten
    "M10 2 A8 8 0 1 0 10 18 A8 8 0 1 0 10 2 Z"
    (Just (rgb 0.08 0.52 0.42))
    Nothing

  -- Panel 1: Pure 2D vector sheet demonstrating PDF PathCmds, clip, and svgPath stamps
  titleL  <- shapeText (defaultTextLayout { textSizePt = 9.5 }) "PDF Path2D + clipBy2d + svgPath" >>= assetGlyphRun inkDark
  lblCub  <- shapeText (defaultTextLayout { textSizePt = 7.8 }) "cubicTo / quadTo" >>= assetGlyphRun (rgb 0.14 0.36 0.56)
  lblClip <- shapeText (defaultTextLayout { textSizePt = 7.8 }) "clipBy2d (arcTo)" >>= assetGlyphRun (rgb 0.12 0.28 0.46)
  lblSvg  <- shapeText (defaultTextLayout { textSizePt = 7.8 }) "svgPath d=\"...\"" >>= assetGlyphRun (rgb 0.22 0.26 0.34)

  let clipCircle =
        [ MoveTo (62.0, 118.0)
        , ArcTo 34.0 34.0 0.0 True True (62.0, 50.0)
        , ArcTo 34.0 34.0 0.0 True True (62.0, 118.0)
        , ClosePath
        ]
      stripeItems =
        [ Path2DItem
            [ MoveTo (24.0 + d, 46.0)
            , LineTo (54.0 + d, 124.0)
            ]
            Nothing
            FillNonZero
            (Just (strokeSolid (withAlpha 0.45 (rgb 0.22 0.48 0.76)) 3.2))
        | d <- [0.0, 10.0 .. 70.0]
        ]
      clipBg = Path2DItem clipCircle (Just (rgb 0.92 0.96 0.99)) FillNonZero Nothing
      cubicRibbon = Path2DItem
        [ MoveTo (112.0, 122.0)
        , CubicTo (136.0, 158.0) (168.0, 88.0) (204.0, 134.0)
        , LineTo (204.0, 118.0)
        , CubicTo (168.0, 72.0) (136.0, 142.0) (112.0, 106.0)
        , ClosePath
        ]
        (Just (withAlpha 0.85 (rgb 0.14 0.42 0.68)))
        FillNonZero
        (Just (strokeSolid (rgb 0.08 0.22 0.38) 0.9))
      quadArch = Path2DItem
        [ MoveTo (112.0, 78.0)
        , QuadTo (158.0, 112.0) (204.0, 78.0)
        ]
        Nothing
        FillNonZero
        (Just (strokeDashed (rgb 0.78 0.16 0.20) 1.4 4.0 2.4))
      svgCard = Path2DItem
        (roundedRectCmds 112.0 22.0 96.0 46.0 7.0)
        (Just (rgb 0.96 0.97 0.98))
        FillNonZero
        (Just (strokeSolid (rgb 0.52 0.60 0.70) 0.8))
      circleOutline = Path2DItem
        clipCircle Nothing FillNonZero (Just (strokeSolid (rgb 0.12 0.28 0.46) 1.25))

      leftScene = mempty
        { sceneOverlays2d =
            [ Overlay2DLayer (Just clipCircle) FillEvenOdd 1.0 (map OverlayPath (clipBg : stripeItems))
            , Overlay2DLayer
                Nothing
                FillNonZero
                1.0
                (map OverlayPath [circleOutline, cubicRibbon, quadArch, svgCard] ++ map OverlayStamp
                [ StampedAsset2D 18.0 172.0 160.0 11.0 titleL (Just inkDark)
                , StampedAsset2D 28.0 34.0 68.0 8.5 lblClip (Just (rgb 0.12 0.28 0.46))
                , StampedAsset2D 124.0 144.0 68.0 8.5 lblCub (Just (rgb 0.14 0.36 0.56))
                , StampedAsset2D 122.0 54.0 60.0 8.5 lblSvg (Just (rgb 0.22 0.26 0.34))
                , StampedAsset2D 120.0 26.0 26.0 26.0 svgStar Nothing
                , StampedAsset2D 154.0 31.0 18.0 16.0 stealthArrow Nothing
                , StampedAsset2D 180.0 30.0 18.0 18.0 svgDiamond Nothing
                ])
            ]
        }
      leftView = ViewSpec defaultCamSpec defaultLightingSpec defaultRenderSpec Nothing
  pLeft <- renderScene leftView vp leftScene

  -- Panel 2: 3D Scene with custom Path2D/svgPath 2D markers, 3D ConeMarker3D, Marker3D, and projectPoint callout
  let camR = CameraSpec (4.5, 4.0, 2.5) (0.0, 0.0, 0.0) 34.0 Nothing Nothing Nothing
      arcC = sampleCurve orbitArc (-0.4, 3.85) 140
      visSil = strokeSolid (rgb 0.14 0.19 0.26) 0.85
      hidSil = strokeDashed (withAlpha 0.65 (rgb 0.20 0.28 0.38)) 0.55 2.5 2.0
      sphMat = MaterialSpec
        { matBaseColor      = withAlpha 0.60 (rgb 0.72 0.83 0.94)
        , matBackColor      = Nothing
        , matSpecular       = 0.28
        , matShininess      = 24.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      calloutAnchor3D = evalCurveAtArc 0.28 arcC
      frontPt3D = (0.72, 0.58, 0.15)
      backPt3D  = (-0.75, -0.52, -0.15)

  sph <- meshSphere (SphereSpec (0.0, 0.0, 0.0) 0.92 60 40)
  mProj <- projectPoint camR vp calloutAnchor3D
  calloutTxt <- shapeText (defaultTextLayout { textSizePt = 7.8 }) "projectPoint + overlay2d" >>= assetGlyphRun (rgb 0.10 0.24 0.42)
  titleR     <- shapeText (defaultTextLayout { textSizePt = 9.5 }) "Custom 2D/3D Arrows + Callout" >>= assetGlyphRun inkDark

  let titleOverlay = Overlay2DLayer Nothing FillNonZero 1.0
        [OverlayStamp (StampedAsset2D 18.0 172.0 165.0 11.0 titleR (Just inkDark))]
      calloutLayer = case mProj of
        Nothing -> Overlay2DLayer Nothing FillNonZero 1.0 []
        Just (px, py) ->
          let bx = 108.0
              by = 16.0
              bw = 102.0
              bh = 20.0
              leader = Path2DItem
                [ MoveTo (px, py)
                , LineTo (bx + 26.0, by + bh)
                ]
                Nothing
                FillNonZero
                (Just (strokeSolid (rgb 0.10 0.34 0.58) 0.85))
              box = Path2DItem
                (roundedRectCmds bx by bw bh 4.0)
                (Just (withAlpha 0.96 (rgb 0.97 0.98 1.0)))
                FillNonZero
                (Just (strokeSolid (rgb 0.14 0.38 0.62) 0.80))
          in Overlay2DLayer Nothing FillNonZero 1.0
               [OverlayPath leader, OverlayPath box, OverlayStamp (StampedAsset2D (bx + 6.0) (by + 5.5) 90.0 8.5 calloutTxt (Just (rgb 0.10 0.24 0.42)))]

      arcNode = CurveNode
        { curveGeometry    = arcC
        , curveVisible     = strokeSolid (rgb 0.78 0.14 0.18) 1.45
        , curveHidden      = Just (strokeDashed (withAlpha 0.55 (rgb 0.78 0.14 0.18)) 1.0 2.6 2.0)
        , curveEngineering = False
        , curveColors      = Nothing
        , curveMarkers     =
            [ CurveMarker 0.0 (ScreenMarker svgDiamond 7.0 7.0 Nothing)
            , CurveMarker 0.28 (ScreenMarker stealthArrow 9.5 7.5 Nothing)
            , CurveMarker 1.0 (ConeMarker3D 0.095 0.28 (rgb 0.78 0.14 0.18) ConeAlignBaseTangent)
            ]
        }
      rightScene = Scene3D
        { sceneMeshes     = [MeshNode sph identityMat4 sphMat (SilhouetteSpec (Just visSil) (Just hidSil))]
        , sceneCurves     = [arcNode]
        , sceneWrapped    = []
        , sceneLabels     = []
        , sceneMarkers3d  =
            [ Marker3D frontPt3D svgDot 7.0 7.0 (Just (rgb 0.06 0.54 0.40)) True
            , Marker3D backPt3D svgDot 7.0 7.0 (Just (rgb 0.06 0.54 0.40)) True
            ]
        , sceneOverlays2d = [titleOverlay, calloutLayer]
        }
      rightView = ViewSpec camR (LightingSpec (1.3, 1.3, 2.2) 0.36 0.64) defaultRenderSpec Nothing
  pRight <- renderScene rightView vp rightScene

  let page = hcat [pLeft, strutX 12.0, pRight]
  void (shipoutPdf "review/phase39_path_arrow_demo.pdf" (PdfSpec PdfOutlines Nothing) page)
  shipoutSvg "review/phase39_path_arrow_demo.svg" page

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  res <- runMathDraw sock buildDemo
  case res of
    Right () -> putStrLn "Rendered review/phase39_path_arrow_demo.pdf and .svg"
    Left err -> do
      putStrLn ("Phase39PathArrowDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
