module Main (main) where

import Control.Monad (void)
import Data.Maybe (fromMaybe)
import MathDraw.Core
import System.Directory (createDirectoryIfMissing)
import System.Environment (lookupEnv)
import System.Exit (die)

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

defaultTextLayout :: TextSpec
defaultTextLayout = TextSpec (FontSpec BundledFont 0 []) (ShapingSpec [] Nothing Nothing Nothing) 10

defaultLightingSpec :: LightingSpec
defaultLightingSpec = LightingSpec (1.2, 1.4, 2.2) 0.36 0.64

defaultRenderSpec :: RenderSpec
defaultRenderSpec = RenderSpec HiddenLine OpaqueOnly Nothing Nothing

title :: String -> Draw Overlay2DLayer
title txt = do
  let ink = rgb 0.10 0.16 0.24
  a <- shapeText (defaultTextLayout { textSizePt = 9.0 }) txt >>= assetGlyphRun ink
  let (aw, ah) = assetSizePt a
      w = 9.0 * aw / ah
      label = StampedAsset2D ((200.0 - w) / 2.0) 153.0 w 9.0 a (Just ink)
  pure (Overlay2DLayer Nothing FillNonZero 1.0 [OverlayStamp (label)])

row :: Mesh3D -> Wrapped3D -> Double -> Draw Box2D
row host ink shift = do
  let vp = Viewport 200.0 170.0
      p d z = (-1.4, shift + d + 0.3 * z, z)
      noSil = SilhouetteSpec Nothing Nothing
      surfMat = MaterialSpec
        { matBaseColor      = withAlpha 0.5 cobalt
        , matBackColor      = Nothing
        , matSpecular       = 0.20
        , matShininess      = 24.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerFacet
        , matShading        = Gouraud
        }
      barMat = MaterialSpec
        { matBaseColor      = coral
        , matBackColor      = Nothing
        , matSpecular       = 0.20
        , matShininess      = 24.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerFacet
        , matShading        = Faceted
        }
  bar <- meshPolyhedron [p 0.0 (-0.98), p 0.0 0.98, p 0.22 0.98, p 0.22 (-0.98)] [[0, 1, 2, 3]]
  heading <- title "Camera"
  let cam = CameraSpec (-6.0, 0.0, 0.6) (0.0, 0.0, 0.08) 35.0 (Just 1.32) Nothing Nothing
      viewSpec = ViewSpec cam defaultLightingSpec defaultRenderSpec Nothing
      scene = mempty
        { sceneMeshes =
            [ MeshNode host identityMat4 surfMat noSil
            , MeshNode bar  identityMat4 barMat  noSil
            ]
        , sceneWrapped    = [ink]
        , sceneOverlays2d = [heading]
        }
      items = [UVDecal ink]
      uvView = UVView viewSpec vp scene
  cameraPanel <- renderScene viewSpec vp scene
  flat <- unwrapUV host vp Nothing items
  seen <- unwrapUV host vp (Just uvView) items
  pure (hcat [cameraPanel, flat, seen])

caption :: String -> Draw Box2D
caption txt = do
  let ink = rgb 0.1 0.16 0.24
  asset <- shapeText (defaultTextLayout { textSizePt = 10.0 }) txt >>= assetGlyphRun ink
  let (aw, ah) = assetSizePt asset
      w = 10.0 * aw / ah
      stamp = StampedAsset2D ((200.0 - w) / 2.0) 6.0 w 10.0 asset (Just ink)
  renderOverlay (Viewport 200.0 22.0) (Overlay2DLayer Nothing FillNonZero 1.0 [OverlayStamp (stamp)])

example :: Draw ()
example = do
  source <- assetImport AssetSvg "assets/p35_samples/badge_multicolor.svg"
  host <- meshCylinder (CylinderSpec (0.0, 0.0, 0.0) 1.0 (-0.94) 0.94 80 12 True)
  let rect = UVRect (pi - 1.32) (pi + 1.32) (-0.61) 0.61
  ink <- wrapOnto host rect (WrapSpec 0.015 0.05) (WrapStyle 1.0 Nothing HideBack) (WrapAsset source)
  a <- caption "Moving occluder"
  b <- caption "Full UV"
  c <- caption "Visible UV"
  upper <- row host ink (-0.55)
  lower <- row host ink 0.38
  let page = vcat [hcat [a, b, c], upper, lower]
  void (shipoutPdf "review/unwrap_visibility.pdf" (PdfSpec PdfOutlines Nothing) page)
  shipoutSvg "review/unwrap_visibility.svg" page

main :: IO ()
main = do
  createDirectoryIfMissing True "review"
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  runMathDraw sock example >>= either (die . show) pure
