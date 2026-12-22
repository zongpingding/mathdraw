module Main (main) where

import Control.Monad (void)
import Data.Maybe (fromMaybe)
import MathDraw.Core
import System.Directory (createDirectoryIfMissing)
import System.Environment (lookupEnv)
import System.Exit (die)

idMat4 :: Mat4
idMat4 =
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
cobalt = rgb 0.16 0.36 0.72

coral :: Color
coral = rgb 0.88 0.34 0.28

noSil :: SilhouetteSpec
noSil = SilhouetteSpec Nothing Nothing

baseMaterial :: Color -> Double -> ShadingMode -> MaterialSpec
baseMaterial col spec sh = MaterialSpec
  { matBaseColor      = col
  , matBackColor      = Nothing
  , matSpecular       = spec
  , matShininess      = 24.0
  , matCreaseAngleDeg = 30.0
  , matCelBands       = Nothing
  , matMeshEdge       = Nothing
  , matTransparency   = PerSheetGroup
  , matShading        = sh
  }

defaultTextSpec :: TextSpec
defaultTextSpec = TextSpec (FontSpec BundledFont 0 []) (ShapingSpec [] Nothing Nothing Nothing) 10

defaultWrapSpec :: WrapSpec
defaultWrapSpec = WrapSpec 0.015 0.05

defaultWrapStyle :: WrapStyle
defaultWrapStyle = WrapStyle 1.0 Nothing HideBack

defaultLighting :: LightingSpec
defaultLighting = LightingSpec (1.0, 1.0, 2.0) 0.35 0.65

defaultRender :: RenderSpec
defaultRender = RenderSpec HiddenLine OpaqueOnly Nothing Nothing

title :: String -> Draw Scene3D
title txt = do
  let inkCol = rgb 0.10 0.16 0.24
  a <- shapeText (defaultTextSpec { textSizePt = 9.0 }) txt >>= assetGlyphRun inkCol
  let (aw, ah) = assetSizePt a
      w = 9.0 * aw / max 1.0e-6 ah
      label = StampedAsset2D ((200.0 - w) / 2.0) 153.0 w 9.0 a (Just inkCol)
  pure (mempty { sceneOverlays2d = [Overlay2DLayer Nothing FillNonZero 1.0 [OverlayStamp (label)]] })

strip :: Double -> Double -> Double -> Color -> Draw Scene3D
strip x y width col = do
  let p d z = (x, y + d + 0.27 * z, z)
  patch <- meshPolyhedron [p 0.0 (-0.94), p width (-0.94), p width 0.94, p 0.0 0.94] [[0, 1, 2, 3]]
  pure (mempty { sceneMeshes = [MeshNode patch idMat4 (baseMaterial col 0.0 Faceted) noSil] })

panel :: Asset2D -> String -> WrapStyle -> Bool -> Scene3D -> Draw Box2D
panel source label style back walls = do
  heading <- title label
  host <- meshCylinder (CylinderSpec (0.0, 0.0, 0.0) 1.0 (-0.84) 0.84 80 10 True)
  let mat = baseMaterial (withAlpha 0.35 cobalt) 0.20 Gouraud
      body = mempty { sceneMeshes = [MeshNode host idMat4 mat noSil] }
      u = if back then pi else 0.0
      rect = UVRect (u - 1.13) (u + 1.13) (-0.56) 0.56
  ink <- wrapOnto host rect defaultWrapSpec style (WrapAsset source)
  let scene = body <> mempty { sceneWrapped = [ink] } <> walls <> heading
      cam = CameraSpec (6.0, 0.0, 0.55) (0.0, 0.0, 0.1) 35.0 (Just 1.26) Nothing Nothing
      view = ViewSpec cam defaultLighting defaultRender Nothing
  renderScene view (Viewport 200.0 170.0) scene

row :: Asset2D -> String -> Scene3D -> Draw Box2D
row source tag walls = do
  a <- panel source (tag ++ "  /  full") defaultWrapStyle False walls
  b <- panel source (tag ++ "  /  40%") (defaultWrapStyle { wrapOpacity = 0.4 }) False walls
  c <- panel source (tag ++ "  /  reverse") (defaultWrapStyle { wrapBack = FadeBack 0.65 }) True walls
  pure (hcat [a, b, c])

example :: Draw ()
example = do
  svg <- assetImport AssetSvg "assets/p35_samples/badge_multicolor.svg"
  png <- assetImport AssetImage "assets/p35_samples/badge_multicolor.png"
  red <- strip 1.1 (-0.61) 0.14 coral
  glass <- strip 1.2 (-0.18) 0.54 (withAlpha 0.40 cobalt)
  amber <- strip 1.3 0.15 0.54 (withAlpha 0.45 (rgb 1.0 0.68 0.15))
  let walls = red <> glass <> amber
  upper <- row svg "SVG" walls
  lower <- row png "PNG" walls
  let page = vcat [upper, lower]
  void (shipoutPdf "review/decal_visibility.pdf" (PdfSpec PdfOutlines Nothing) page)
  shipoutSvg "review/decal_visibility.svg" page

main :: IO ()
main = do
  createDirectoryIfMissing True "review"
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  runMathDraw sock example >>= either (die . show) pure
