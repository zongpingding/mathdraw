module Main (main) where

import MathDraw.Core
import System.Exit (die)

title :: String -> Draw Scene3D
title txt = do
  a <- textLayout txt 9
  let w = 9 * assetWidthPt a / assetHeightPt a
      label = stampAsset2d ((200 - w) / 2) 153 w 9 (Just (rgb 0.10 0.16 0.24)) a
  pure (overlay2d (Overlay2DLayer Nothing [] [label]))

strip :: Double -> Double -> Double -> Color -> Draw Scene3D
strip x y width color = do
  let p d z = (x,y+d+0.27*z,z)
  patch <- polyhedron [p 0 (-0.94), p width (-0.94), p width 0.94, p 0 0.94] [[0,1,2,3]]
  pure (meshNode patch |> material defaultMaterial { matBaseColor = color, matSpecular = 0 })

panel :: Asset2D -> String -> WrapStyle -> Bool -> Scene3D -> Draw Diagram2D
panel source label style back walls = do
  heading <- title label
  let host = cylinder (CylinderSpec (0,0,0) 1 (-0.84) 0.84 80 10 True)
      mat = defaultMaterial { matBaseColor = withAlpha 0.35 cobalt, matShading = Gouraud }
      body = meshNode host |> material mat
      u = if back then pi else 0
      rect = uvRect (u-1.13,u+1.13) (-0.56,0.56)
  ink <- wrapWith host rect defaultWrap style (WrapAsset source)
  (body <> wrappedNode ink <> walls <> heading)
    |> camera (orthoCamera (6,0,0.55) (0,0,0.1) 1.26)
    |> renderWith defaultRender (viewport 200 170)

row :: Asset2D -> String -> Scene3D -> Draw Diagram2D
row source tag walls = do
  a <- panel source (tag ++ "  /  full") defaultWrapStyle False walls
  b <- panel source (tag ++ "  /  40%") (defaultWrapStyle { wrapOpacity = 0.4 }) False walls
  c <- panel source (tag ++ "  /  reverse") (defaultWrapStyle { wrapBack = FadeBack 0.65 }) True walls
  pure (a ||| b ||| c)

example :: Draw ()
example = do
  svg <- inputSvg "assets/p35_samples/badge_multicolor.svg"
  png <- inputImage "assets/p35_samples/badge_multicolor.png"
  red <- strip 1.1 (-0.61) 0.14 coral
  glass <- strip 1.2 (-0.18) 0.54 (withAlpha 0.40 cobalt)
  amber <- strip 1.3 0.15 0.54 (withAlpha 0.45 (rgb 1 0.68 0.15))
  let walls = red <> glass <> amber
  upper <- row svg "SVG" walls
  lower <- row png "PNG" walls
  let page = upper === lower
  outputPdf "review/decal_visibility.pdf" page
  outputSvg "review/decal_visibility.svg" page

main :: IO ()
main = runMathDrawDefault example >>= either (die . show) pure
