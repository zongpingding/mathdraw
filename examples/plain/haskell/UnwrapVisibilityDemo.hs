module Main (main) where

import MathDraw.Plain
import System.Directory (createDirectoryIfMissing)
import System.Exit (die)

cobalt :: Color
cobalt = rgb 0.18 0.42 0.72

coral :: Color
coral = rgb 0.90 0.42 0.36

textLayout :: TextLayoutSpec
textLayout = defaultTextSpec { textFlatten = AssetFlattenSpec 8 0.15 }

demoLighting :: LightingSpec
demoLighting = LightingSpec (1.2, 1.4, 2.2) 0.36 0.64

title :: String -> Draw Overlay2DLayer
title txt = do
  let labelInk = rgb 0.10 0.16 0.24
  a <- assetText textLayout txt 9.0 labelInk
  let (aw, ah) = assetSizePt a
      w = 9.0 * aw / ah
      label = StampedAsset2D ((200.0 - w) / 2.0) 153.0 w 9.0 a (Just labelInk)
  pure (Overlay2DLayer Nothing [] [label])

row :: Mesh3D -> Wrapped3D -> Double -> Draw Box2D
row host decal shift = do
  let vp = Viewport 200.0 170.0
      p d z = (-1.4, shift + d + 0.3 * z, z)
      baseMat = (defaultMaterial { matCreaseAngleDeg = 35.0 })
        |> withSpecular 0.20
        |> withTransparency PerFacet
      surfMat = baseMat |> withBaseColor (withAlpha 0.5 cobalt) |> withShading Gouraud
      barMat  = baseMat |> withBaseColor coral
  bar <- meshPolyhedron [p 0.0 (-0.98), p 0.0 0.98, p 0.22 0.98, p 0.22 (-0.98)] [[0, 1, 2, 3]]
  heading <- title "Camera"
  let cam = defaultCamera { camEye = (-6.0, 0.0, 0.6), camTarget = (0.0, 0.0, 0.08) } |> withOrtho 1.32
      viewSpec = defaultView |> withCamera cam |> withLighting demoLighting
      scene = mconcat
        [ meshNode host surfMat noSilhouette
        , meshNode bar  barMat  noSilhouette
        , wrappedNode decal
        , overlayNode heading
        ]
      items = [UVDecal decal]
      uvView = UVView viewSpec vp scene
  cameraPanel <- renderScene viewSpec vp scene
  flat <- unwrapUV host vp Nothing items
  seen <- unwrapUV host vp (Just uvView) items
  pure (hcat [cameraPanel, flat, seen])

caption :: String -> Draw Box2D
caption txt = do
  let labelInk = rgb 0.1 0.16 0.24
  asset <- assetText textLayout txt 10.0 labelInk
  let (aw, ah) = assetSizePt asset
      w = 10.0 * aw / ah
      stamp = StampedAsset2D ((200.0 - w) / 2.0) 6.0 w 10.0 asset (Just labelInk)
  renderOverlay (Viewport 200.0 22.0) (Overlay2DLayer Nothing [] [stamp])

example :: Draw ()
example = do
  source <- assetImport AssetSvg "assets/p35_samples/badge_multicolor.svg"
  host <- meshCylinder (defaultCylinder { cylZMin = -0.94, cylZMax = 0.94, cylUSegs = 80 })
  let rect = UVRect (pi - 1.32) (pi + 1.32) (-0.61) 0.61
  decal <- wrapOnto host rect (defaultWrap { wrapSubdivMax = 0.05 }) defaultWrapStyle (WrapAsset source)
  a <- caption "Moving occluder"
  b <- caption "Full UV"
  c <- caption "Visible UV"
  upper <- row host decal (-0.55)
  lower <- row host decal 0.38
  let page = vcat [hcat [a, b, c], upper, lower]
  shipoutPdf "review/unwrap_visibility.pdf" Nothing page
  shipoutSvg "review/unwrap_visibility.svg" page

main :: IO ()
main = do
  createDirectoryIfMissing True "review"
  runMathDrawDefault example >>= either (die . show) pure
