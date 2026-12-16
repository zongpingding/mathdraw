module Main (main) where

import MathDraw.Plain
import System.Directory (createDirectoryIfMissing)
import System.Exit (die)

cobalt :: Color
cobalt = rgb 0.18 0.42 0.72

textLayout :: TextLayoutSpec
textLayout = defaultTextSpec { textFlatten = AssetFlattenSpec 8 0.15 }

demoLighting :: LightingSpec
demoLighting = LightingSpec (1.2, 1.4, 2.2) 0.36 0.64

title :: String -> Draw Overlay2DLayer
title txt = do
  let titleInk = rgb 0.10 0.16 0.24
  a <- assetText textLayout txt 9.0 titleInk
  let (aw, ah) = assetSizePt a
      w = 9.0 * aw / ah
      label = StampedAsset2D ((200.0 - w) / 2.0) 153.0 w 9.0 a (Just titleInk)
  pure (Overlay2DLayer Nothing [] [label])

panel :: String -> Mesh3D -> Bool -> Double -> Draw Box2D
panel label obj grid zoom = do
  heading <- title label
  let edgeInk = rgb 0.08 0.17 0.30
      edges = if grid then Just (strokeSolid edgeInk 0.3) else Nothing
      mat = (defaultMaterial { matCreaseAngleDeg = 5.0 })
        |> withBaseColor cobalt
        |> withSpecular 0.20
        |> withMeshEdge (fmap TriangleEdges edges)
        |> withTransparency PerFacet
        |> withShading Gouraud
      sil = silSolid (strokeSolid edgeInk 1.0)
      z = if zoom < 1.0 then 1.8 else 1.07
      cam = defaultCamera { camEye = (4.0, -5.0, z + 1.1), camTarget = (0.0, 0.0, z) } |> withOrtho zoom
      scene = meshNode obj mat sil <> overlayNode heading
      view = defaultView |> withCamera cam |> withLighting demoLighting
  renderScene view (Viewport 200.0 170.0) scene

row :: Int -> Draw Box2D
row n = do
  solid <- meshCone (defaultCone { coneUSegs = n, coneVSegs = 3, coneApexEpsRatio = 1.0e-4 })
  wall <- meshRevolve defaultRevolve [(1.0, 0.0), (0.0, 2.0)] (-pi, pi) n
  let suffix = "  /  " ++ show n
  a <- panel ("Cone" ++ suffix) solid False 1.5
  b <- panel ("Revolve" ++ suffix) wall False 1.5
  c <- panel "Apex detail" wall False 0.39
  d <- panel "Explicit mesh" solid True 1.5
  pure (hcat [a, b, c, d])

construction :: Draw Box2D
construction = do
  let n = 8 :: Int
      ring = sampleCurve (\t -> (cos t, sin t, constD 0.0)) (0.0, 2.0 * pi) n
      square = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
  spun <- meshRevolve defaultRevolve [(1.0, 0.0), (0.0, 2.0)] (0.0, 2.0 * pi) n
  lofted <- meshLoft (defaultLoft { loftUSegs = n, loftSmoothV = False }) [curvePoints ring, [(0.0, 0.0, 2.0)]]
  swept <- meshSweep defaultSweep (OpenProfile [(-1.0, -2.0), (0.0, 0.0)]) ring
  sqReg <- regionFromRings FillNonZero [square]
  prism <- meshRegion (Just (defaultExtrude { extrudeHeight = 2.0 })) sqReg
  a <- panel "Revolve" spun False 1.5
  b <- panel "Loft to point" lofted False 1.5
  c <- panel "Circular sweep" swept False 1.5
  d <- panel "Extrude / prism" prism False 2.0
  pure (hcat [a, b, c, d])

example :: Draw ()
example = do
  low <- row 8
  high <- row 48
  methods <- construction
  let page = vcat [low, high, methods]
  shipoutPdf "review/revolution_edges.pdf" Nothing page
  shipoutSvg "review/revolution_edges.svg" page

main :: IO ()
main = do
  createDirectoryIfMissing True "review"
  runMathDrawDefault example >>= either (die . show) pure
