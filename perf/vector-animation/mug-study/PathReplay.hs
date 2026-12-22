-- Re-emit already projected paths through the public Haskell API.
module Main (main) where

import Control.Monad (replicateM)
import Data.Binary.Get (Get, getWord8, getWord32le, getInt32le, getFloatle,
                        getLazyByteString, runGet)
import qualified Data.ByteString.Lazy as BL
import MathDraw.Plain
import MathDraw.Lab.Runner (defaultMdvaSpec, runAnimHtml)

many :: Get a -> Get [a]
many parser = do
  n <- getWord32le
  replicateM (fromIntegral n) parser

command :: Get PathCmd
command = do
  let coord = (/64) . fromIntegral <$> getInt32le
      point = (,) <$> coord <*> coord
  tag <- getWord8
  case tag of
    0 -> MoveTo <$> point
    1 -> LineTo <$> point
    3 -> pure ClosePath
    _ -> fail "unexpected path command"

item :: Get Path2DItem
item = do
  let channel = (/255) . fromIntegral <$> getWord8
  color <- Color <$> channel <*> channel <*> channel <*> channel
  w <- realToFrac <$> getFloatle
  path <- many command
  pure $ if w == 0
         then Path2DItem path (Just color) Nothing
         else Path2DItem path Nothing (Just (strokeSolid color w))

frame :: BL.ByteString -> Draw Box2D
frame paths = renderScene view (Viewport 960 720) (overlayNode layer)
  where
    view = defaultView { viewTuning = Just defaultTuning {tunPanelBorderWidthPt=0} }
    layer = Overlay2DLayer Nothing (runGet (many item) paths) []

main :: IO ()
main = do
  bytes <- BL.readFile "paths.bin"
  let sources = runGet (many (getWord32le >>= getLazyByteString . fromIntegral)) bytes
      spec = (defaultMdvaSpec 60) {mdvaCoordScale=64, mdvaBackground=rgb 0.975 0.966 0.935}
  report <- runAnimHtml "replay.html" (Just "Mug ↔ Torus") spec (length sources) (frame . (sources !!))
  print report
