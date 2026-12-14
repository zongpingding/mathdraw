module Main (main) where

import MathDraw.Core
import System.Exit (die)

title :: String -> Draw Scene3D
title txt = do
  a <- textLayout txt 9
  let w = 9 * assetWidthPt a / assetHeightPt a
      label = stampAsset2d ((200 - w) / 2) 153 w 9 (Just (rgb 0.10 0.16 0.24)) a
  pure (overlay2d (Overlay2DLayer Nothing [] [label]))

row :: Geometry3D -> Wrapped3D -> Double -> Draw Diagram2D
row host ink shift = do
  let vp = viewport 200 170
      p d z = (-1.4,shift+d+0.3*z,z)
      surface = meshNode host |> material defaultMat { matBaseColor = withAlpha 0.5 cobalt, matShading = Gouraud }
  bar <- polyhedron [p 0 (-0.98),p 0 0.98,p 0.22 0.98,p 0.22 (-0.98)] [[0,1,2,3]]
  heading <- title "Camera"
  let red = meshNode bar |> material defaultMat { matBaseColor = coral }
      scene = (surface <> wrappedNode ink <> red <> heading)
                |> camera (orthoCamera (-6,0,0.6) (0,0,0.08) 1.32)
      items = [UVDecal ink]
      view = UVView defaultRenderOptions vp scene
  cameraPanel <- renderWith defaultRenderOptions vp scene
  flat <- unwrapUVItems host vp items
  seen <- unwrapVisibleUV host vp view items
  pure (cameraPanel ||| flat ||| seen)

caption :: String -> Draw Diagram2D
caption txt = do
  asset <- textLayout txt 10
  let w = 10 * assetWidthPt asset / assetHeightPt asset
      stamp = stampAsset2d ((200-w)/2) 6 w 10 (Just (rgb 0.1 0.16 0.24)) asset
  render2dOverlay (viewport 200 22) (Overlay2DLayer Nothing [] [stamp])

example :: Draw ()
example = do
  source <- inputSvg "assets/p35_samples/badge_multicolor.svg"
  let host = cylinder (CylinderSpec (0,0,0) 1 (-0.94) 0.94 80 12 True)
      rect = uvRect (pi-1.32,pi+1.32) (-0.61,0.61)
  ink <- wrapWith host rect defaultWrap defaultWrapStyle (WrapAsset source)
  a <- caption "Moving occluder"
  b <- caption "Full UV"
  c <- caption "Visible UV"
  upper <- row host ink (-0.55)
  lower <- row host ink 0.38
  let page = (a ||| b ||| c) === upper === lower
  outputPdf "review/unwrap_visibility.pdf" page
  outputSvg "review/unwrap_visibility.svg" page

main :: IO ()
main = runMathDrawDefault example >>= either (die . show) pure
