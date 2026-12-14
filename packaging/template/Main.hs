module Main (main) where

import MathDraw.Core
import System.Exit (die)

example :: Draw ()
example = do
  let ball = sphere defaultSphere { sphRadius = 1, sphUSegs = 24, sphVSegs = 12 }
      scene = meshNode ball |> shading Gouraud
  page <- renderWith defaultRenderOptions (viewport 144 144) scene
  outputPdf "sphere.pdf" page
  outputSvg "sphere.svg" page
  outputGlb "sphere.glb" scene

main :: IO ()
main = runMathDrawDefault example >>= either (die . show) pure
