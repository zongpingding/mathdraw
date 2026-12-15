module Main (main) where

import MathDraw.Core
import System.Exit (die)

title :: String -> Draw Scene3D
title txt = do
  a <- textLayout txt 9
  let w = 9 * assetWidthPt a / assetHeightPt a
      label = stampAsset2d ((200 - w) / 2) 153 w 9 (Just (rgb 0.10 0.16 0.24)) a
  pure (overlay2d (Overlay2DLayer Nothing [] [label]))

panel :: String -> Geometry3D -> Bool -> Double -> Draw Diagram2D
panel label obj grid zoom = do
  heading <- title label
  let ink = rgb 0.08 0.17 0.30
      edges = if grid then Just (stroke ink |> strokeWidthPt 0.3) else Nothing
      mat = defaultMaterial { matBaseColor = cobalt, matMeshEdge = fmap TriangleEdges edges
                       , matCreaseAngleDeg = 5, matShading = Gouraud }
      body = meshNode obj |> material mat |> silhouette (stroke ink |> strokeWidthPt 1.0)
      z = if zoom < 1 then 1.8 else 1.07
  (body <> heading) |> camera (orthoCamera (4,-5,z+1.1) (0,0,z) zoom)
                    |> renderWith defaultRender (viewport 200 170)

row :: Int -> Draw Diagram2D
row n = do
  solid <- cone defaultCone { coneCenter = (0,0,0), coneBottomRadius = 1, coneTopRadius = 0, coneHeight = 2, coneUSegs = n, coneVSegs = 3 }
  wall <- revolve [(1,0),(0,2)] (-pi,pi) n
  let suffix = "  /  " ++ show n
  a <- panel ("Cone" ++ suffix) solid False 1.5
  b <- panel ("Revolve" ++ suffix) wall False 1.5
  c <- panel "Apex detail" wall False 0.39
  d <- panel "Explicit mesh" solid True 1.5
  pure (a ||| b ||| c ||| d)

construction :: Draw Diagram2D
construction = do
  let n = 8
      ring = curve3d (\t -> (cos t, sin t, 0)) (0,2*pi) n
      square = [(-1,-1),(1,-1),(1,1),(-1,1)]
  spun <- revolve [(1,0),(0,2)] (0,2*pi) n
  lofted <- loft defaultLoft { loftUSegs = n } [curveDataPts ring, [(0,0,2)]]
  swept <- sweep (OpenProfile [(-1,-2),(0,0)]) defaultSweep ring
  prism <- extrude defaultExtrude { extrudeHeight = 2, extrudeVSegs = 1 } (simpleRegion square)
  a <- panel "Revolve" spun False 1.5
  b <- panel "Loft to point" lofted False 1.5
  c <- panel "Circular sweep" swept False 1.5
  d <- panel "Extrude / prism" prism False 2.0
  pure (a ||| b ||| c ||| d)

example :: Draw ()
example = do
  low <- row 8
  high <- row 48
  methods <- construction
  let page = low === high === methods
  outputPdf "review/revolution_edges.pdf" page
  outputSvg "review/revolution_edges.svg" page

main :: IO ()
main = runMathDrawDefault example >>= either (die . show) pure
