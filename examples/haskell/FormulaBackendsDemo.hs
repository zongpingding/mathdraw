module Main (main) where

import MathDraw.Core
import System.Exit (die)

panel :: Color -> Asset2D -> Scene3D -> Draw Diagram2D
panel color formula title = do
  let host = cylinder defaultCylinder
        { cylCenter = (0,0,0), cylRadius = 1, cylZMin = -1.25, cylZMax = 0.75, cylUSegs = 96, cylVSegs = 10 }
      halfHeight = min 0.8 (assetHeightPt formula / assetWidthPt formula)
      rect = uvRect (-pi/2 - 1, -pi/2 + 1) (-0.25 - halfHeight, -0.25 + halfHeight)
      surface = meshNode host |> material defaultMaterial { matBaseColor = color } |> shading Gouraud
  ink <- wrapWith host rect (WrapSpec 0.018 0.04) (defaultWrapStyle { wrapTint = Just (rgb 1 1 1) }) (WrapAsset formula)
  (surface <> wrappedNode ink <> title)
    |> camera (orthoCamera (0,-7,0.55) (0,0,0) 1.95)
    |> renderWith defaultRender (viewport 205 240)

example :: Draw ()
example = do
  let anchor = (-0.35,0,1.28)
      latex = "\\frac{\\alpha^2+\\beta^2}{1+\\sqrt{x}}"
      typst = "frac(alpha^2 + beta^2, 1 + sqrt(x))"
  leftTitle <- texLabel3d anchor "\\mathrm{LaTeX}" 14 cobalt
  rightTitle <- typstLabel3d anchor "upright(\"Typst\")" 14 coral
  leftAsset <- texAsset latex
  rightAsset <- typstAsset typst
  left <- panel cobalt leftAsset leftTitle
  right <- panel coral rightAsset rightTitle
  let page = left ||| right
  outputPdf "review/formula_backends.pdf" page
  outputSvg "review/formula_backends.svg" page

main :: IO ()
main = runMathDrawDefault example >>= either (die . show) pure
