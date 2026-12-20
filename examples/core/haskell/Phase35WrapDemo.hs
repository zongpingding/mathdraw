module Main (main, renderPreview) where

import Control.Monad (void)
import Data.Maybe (fromMaybe)
import MathDraw.Core
import MathDraw.Core.Dual (Dual, constD, evalSurfaceWithNormal, evalWithDeriv)
import System.Directory (createDirectoryIfMissing)
import System.Environment (lookupEnv)
import System.Exit (exitFailure)

idMat4 :: Mat4
idMat4 =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , 0.0, 0.0, 0.0, 1.0
  ]

matRotateX :: Double -> Mat4
matRotateX a =
  let c = cos a
      s = sin a
  in [ 1.0, 0.0, 0.0, 0.0
     , 0.0, c,   s,   0.0
     , 0.0, -s,  c,   0.0
     , 0.0, 0.0, 0.0, 1.0
     ]

matTranslate :: (Double, Double, Double) -> Mat4
matTranslate (tx, ty, tz) =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , tx,  ty,  tz,  1.0
  ]

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

withAlpha :: Double -> Color -> Color
withAlpha a (Color r g b _) = Color r g b a

crimson :: Color
crimson = rgb 0.80 0.10 0.22

strokeSolid :: Color -> Double -> StrokeStyle
strokeSolid col w = StrokeStyle col w [] JoinRound CapRound 4

strokeDashed :: Color -> Double -> Double -> Double -> StrokeStyle
strokeDashed col w onPt offPt = StrokeStyle col w [onPt, offPt] JoinRound CapRound 4

defaultTextSpec :: TextSpec
defaultTextSpec = TextSpec (FontSpec BundledFont 0 []) (ShapingSpec [] Nothing Nothing Nothing) 10

defaultWrapStyle :: WrapStyle
defaultWrapStyle = WrapStyle 1.0 Nothing HideBack

defaultRender :: RenderSpec
defaultRender = RenderSpec HiddenLine OpaqueOnly Nothing Nothing

sampleParamSurface
  :: (Dual -> Dual -> (Dual, Dual, Dual))
  -> (Double, Double)
  -> (Double, Double)
  -> (Int, Int)
  -> (Bool, Bool)
  -> Draw Mesh3D
sampleParamSurface f (u0, u1) (v0, v1) (nu, nv) (up, vp) =
  let uCount = nu + 1
      vCount = nv + 1
      samples =
        [ evalSurfaceWithNormal f u v
        | iv <- [0 .. vCount - 1]
        , let v = v0 + (v1 - v0) * fromIntegral iv / fromIntegral nv
        , iu <- [0 .. uCount - 1]
        , let u = u0 + (u1 - u0) * fromIntegral iu / fromIntegral nu
        ]
  in meshParamSurface ParamGridSpec
       { paramUCount    = uCount
       , paramVCount    = vCount
       , paramURange    = (u0, u1)
       , paramVRange    = (v0, v1)
       , paramPoints    = map fst samples
       , paramNormals   = map snd samples
       , paramUPeriodic = up
       , paramVPeriodic = vp
       }

sampleCurve :: (Dual -> (Dual, Dual, Dual)) -> (Double, Double) -> Int -> Curve3D
sampleCurve f (t0, t1) n =
  let samples =
        [ evalWithDeriv f (t0 + (t1 - t0) * fromIntegral i / fromIntegral n)
        | i <- [0 .. n]
        ]
  in Curve3D (map fst samples) (map snd samples)

arc2d :: Double -> Double -> Double -> Int -> Profile2D
arc2d r a0 a1 n =
  OpenProfile
    [ let a = a0 + (a1 - a0) * fromIntegral i / fromIntegral n
      in (r * cos a, r * sin a)
    | i <- [0 .. n]
    ]

mkTextLabel3d :: Pt3 -> String -> Double -> Color -> Draw Scene3D
mkTextLabel3d anchor txt heightPt col = do
  a <- shapeText (defaultTextSpec { textSizePt = heightPt }) txt >>= assetGlyphRun col
  let (aw, ah) = assetSizePt a
      w = heightPt * aw / max 1.0e-6 ah
  pure (mempty { sceneLabels = [Label3D anchor (0.0, 0.0) a w heightPt (Just col)] })

mkMaterial :: Color -> TransparencyMode -> MaterialSpec
mkMaterial col tr = MaterialSpec
  { matBaseColor      = col
  , matBackColor      = Nothing
  , matSpecular       = 0.20
  , matShininess      = 24.0
  , matCreaseAngleDeg = 30.0
  , matCelBands       = Nothing
  , matMeshEdge       = Nothing
  , matTransparency   = tr
  , matShading        = Gouraud
  }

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
  let vp = Viewport 195.0 175.0
      hidSil = strokeDashed (withAlpha 0.65 (rgb 0.22 0.28 0.36)) 0.55 2.5 2.0
      visSil = strokeSolid (rgb 0.14 0.18 0.24) 0.90
      bothSil = SilhouetteSpec (Just visSil) (Just hidSil)

  -- 1. Pure-Rust external asset imports (SVG, multi-page PDF, raster PNG)
  svgBadge <- assetImport AssetAuto "assets/p35_samples/badge_multicolor.svg"
  pdfDoc   <- pdfDocOpen "assets/p35_samples/atlas_multipage.pdf"
  pdfP1    <- pdfDocPage 1 pdfDoc
  pdfP2    <- pdfDocPage 2 pdfDoc
  pngGrid  <- assetImport AssetAuto "assets/p35_samples/earth_grid.png"

  -- Panel 1: Torus paramSurface + multi-color SVG + braided harmonic curves
  torus <- sampleParamSurface (torusSurface 1.55 0.58) (-pi, pi) (-pi, pi) (60, 36) (True, True)
  wrappedSvg <- wrapOnto
    torus
    (UVRect (-0.60) 0.70 (-0.65) 0.75)
    (WrapSpec 0.025 0.05)
    defaultWrapStyle
    (WrapAsset svgBadge)
  let waveA = sampleCurve (torusWaveA 1.55 0.58) (-pi, pi) 240
      waveB = sampleCurve (torusWaveB 1.55 0.58) (-pi, pi) 220
      meridians =
        [ sampleCurve (\v -> torusSurface 1.55 0.595 (constD u0) v) (-pi, pi) 72
        | u0 <- [-pi / 2.0, 0.0, pi / 2.0]
        ]
      parallels =
        [ sampleCurve (\u -> torusSurface 1.55 0.595 u (constD v0)) (-pi, pi) 96
        | v0 <- [-pi / 2.0, 0.0, pi / 2.0]
        ]
      waveAVis = strokeSolid (withAlpha 0.96 crimson) 1.40
      waveAHid = strokeDashed (withAlpha 0.48 crimson) 0.85 2.5 2.0
      waveBVis = strokeSolid (withAlpha 0.95 (rgb 0.07 0.52 0.46)) 1.30
      waveBHid = strokeDashed (withAlpha 0.45 (rgb 0.07 0.52 0.46)) 0.80 2.5 2.0
      gridStroke = strokeSolid (withAlpha 0.42 (rgb 0.48 0.58 0.70)) 0.55
      axisStroke = strokeSolid (withAlpha 0.65 (rgb 0.30 0.42 0.58)) 0.75
  lblP1 <- mkTextLabel3d (-0.55, 0.0, 1.05) "Torus + SVG" 9.0 (rgb 0.10 0.16 0.24)
  let torusMat = mkMaterial (withAlpha 0.72 (rgb 0.78 0.85 0.93)) PerSheetGroup
      torusScene = mempty
        { sceneMeshes  = [MeshNode torus idMat4 torusMat bothSil]
        , sceneWrapped = [wrappedSvg]
        , sceneCurves  =
            [ CurveNode waveA waveAVis (Just waveAHid) False Nothing []
            , CurveNode waveB waveBVis (Just waveBHid) False Nothing []
            ]
        }
        <> lblP1
      torusView = ViewSpec
        (CameraSpec (4.8, 3.6, 3.1) (0.0, 0.0, 0.0) 34.0 Nothing Nothing Nothing)
        (LightingSpec (1.2, 1.4, 2.2) 0.36 0.64)
        defaultRender
        Nothing
  p1 <- renderScene torusView vp torusScene

  -- Panel 2: Rich UV unwrap of torus braided curves + UV grid + multi-color SVG
  let gridCurves =
        [ CurveNode c (if i == (1 :: Int) then axisStroke else gridStroke) Nothing False Nothing []
        | (i, c) <- zip [0 ..] meridians
        ]
        ++ [ CurveNode c (if i == (1 :: Int) then axisStroke else gridStroke) Nothing False Nothing []
           | (i, c) <- zip [0 ..] parallels
           ]
  p2 <- unwrapUV
    torus
    vp
    Nothing
    (UVDecal wrappedSvg : map UVCurve (gridCurves
      ++ [ CurveNode waveB waveBVis Nothing False Nothing []
         , CurveNode waveA waveAVis Nothing False Nothing []
         ]
    ))

  -- Panel 3: Sphere (PDF page 1) + Front-facing S-wave Swept Open Ribbon (PDF page 2)
  sph <- meshSphere (SphereSpec (-1.20, 0.0, 0.0) 1.02 56 36)
  wrappedP1 <- wrapOnto
    sph
    (UVRect 0.85 2.25 0.85 2.05)
    (WrapSpec 0.02 0.05)
    defaultWrapStyle
    (WrapAsset pdfP1)
  let spine = sampleCurve ribbonSpine (-1.0, 1.0) 44
      -- Open shallow arc profile; rotateX (-2.45) turns the wrapped +normal face toward the +Y camera
      arcProf = arc2d 0.92 (-0.68) 0.68 18
  ribbonRaw <- meshSweep (SweepSpec False Nothing 1.0e-4) arcProf spine
  ribbonRot <- meshTransform (matRotateX (-2.45)) ribbonRaw
  ribbon    <- meshTransform (matTranslate (1.30, 0.15, 0.0)) ribbonRot
  wrappedP2 <- wrapOnto
    ribbon
    (UVRect 0.08 0.92 0.08 0.92)
    (WrapSpec 0.02 0.05)
    defaultWrapStyle
    (WrapAsset pdfP2)
  lblP3a <- mkTextLabel3d (-0.65, 0.0, 1.24) "PDF p.1" 8.5 (rgb 0.10 0.22 0.45)
  lblP3b <- mkTextLabel3d (1.45, 0.0, 1.24) "PDF p.2 (Sweep)" 8.5 (rgb 0.10 0.38 0.30)
  let sphMat = mkMaterial (withAlpha 0.84 (rgb 0.86 0.89 0.94)) PerSheetGroup
      ribMat = mkMaterial (withAlpha 0.92 (rgb 0.92 0.88 0.81)) PerFacet
      pdfScene = mempty
        { sceneMeshes =
            [ MeshNode sph    idMat4 sphMat bothSil
            , MeshNode ribbon idMat4 ribMat bothSil
            ]
        , sceneWrapped = [wrappedP1, wrappedP2]
        }
        <> lblP3a
        <> lblP3b
      pdfView = ViewSpec
        (CameraSpec (0.1, 7.6, 2.6) (0.1, 0.0, 0.0) 34.0 Nothing Nothing Nothing)
        (LightingSpec (1.4, 1.6, 2.1) 0.38 0.62)
        defaultRender
        Nothing
  p3 <- renderScene pdfView vp pdfScene

  -- Panel 4: Saddle paramSurface + Raster PNG image (inverse-UV + vector clip)
  saddle <- sampleParamSurface saddleSurface (-1.4, 1.4) (-1.4, 1.4) (36, 36) (False, False)
  wrappedPng <- wrapOnto
    saddle
    (UVRect (-1.15) 1.15 (-1.15) 1.15)
    (WrapSpec 0.02 0.05)
    defaultWrapStyle
    (WrapAsset pngGrid)
  lblP4 <- mkTextLabel3d (0.0, 0.0, 1.05) "Saddle + PNG" 9.0 (rgb 0.12 0.20 0.32)
  let sadMat = mkMaterial (withAlpha 0.85 (rgb 0.84 0.87 0.90)) PerFacet
      sadScene = mempty
        { sceneMeshes  = [MeshNode saddle idMat4 sadMat bothSil]
        , sceneWrapped = [wrappedPng]
        }
        <> lblP4
      sadView = ViewSpec
        (CameraSpec (4.2, 3.8, 3.1) (0.0, 0.0, 0.0) 34.0 Nothing Nothing Nothing)
        (LightingSpec (1.2, 1.1, 2.2) 0.36 0.64)
        defaultRender
        Nothing
  p4 <- renderScene sadView vp sadScene

  let page = vcat
        [ hcat [p1, strutX 10.0, p2]
        , strutY 10.0
        , hcat [p3, strutX 10.0, p4]
        ]
  void (shipoutPdf "review/phase35_wrap_demo.pdf" (PdfSpec PdfOutlines Nothing) page)
  shipoutSvg "review/phase35_wrap_demo.svg" page

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  res <- runMathDraw sock buildDemo
  case res of
    Right () -> putStrLn "Rendered review/phase35_wrap_demo.pdf and .svg"
    Left err -> do
      putStrLn ("Phase35WrapDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
