-- Generate every path from the shared cage. No imported MDVA or external geometry.
module Main (main) where

import Bands (draw)
import MathDraw.Lab.Runner (defaultMdvaSpec, runAnimHtml)
import MathDraw.Plain
import MugSurface (indexedGeometry)
import Projection (project, topology)
import System.Environment (getArgs)
import System.Exit (die)

ease :: Double -> Double -> Double -> Double
ease lo hi x = t*t*(3-2*t)
  where t = max 0 (min 1 ((x-lo)/(hi-lo)))

render :: Int -> Double -> Draw Box2D
render levels = frame
  where
    geometry = indexedGeometry levels
    (_,faces,linesUV) = geometry 0 0
    shape = topology faces linesUV
    view = defaultView {viewTuning = Just defaultTuning {tunPanelBorderWidthPt=0}}
    frame t = renderScene view (Viewport 960 720) (overlayNode layer)
      where
        m = ease 0.09 0.435 t - ease 0.55 0.895 t
        b = ease 0.30 1 m
        (points,_,_) = geometry (ease 0 0.48 m) b
        layer = Overlay2DLayer Nothing (draw (project shape points t b)) []

main :: IO ()
main = do
  args <- getArgs
  (fps,name) <- case args of
    ["sample"] -> pure (1,"sample")
    ["full"] -> pure (60,"full")
    _ -> die "usage: mug sample|full"
  let count = fps*20
      spec = (defaultMdvaSpec fps) {mdvaCoordScale=64, mdvaBackground=rgb 0.975 0.966 0.935}
      frame = render 3
  report <- runAnimHtml (name ++ ".html") (Just "Mug ↔ Torus") spec count
            (\k -> frame (fromIntegral k / fromIntegral count))
  print report
