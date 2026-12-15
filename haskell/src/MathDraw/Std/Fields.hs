module MathDraw.Std.Fields (heatmap2d) where

import qualified Data.ByteString as BS
import MathDraw.Core

-- Sample at normalized pixel centers, positive Y upwards.
heatmap2d :: RasterSpec -> (Pt2 -> Color) -> Draw Diagram2D
heatmap2d spec sample
  | w <= 0 || h <= 0 || toInteger w * toInteger h * channels > 128 * 1024 * 1024 =
      drawError (DrawError "INVALID_RASTER" "Check heatmap dimensions")
  | otherwise = rasterImage2d spec (fst (BS.unfoldrN count next (0,[])))
  where
    w = rasterWidth spec
    h = rasterHeight spec
    channels = if rasterFormat spec == RGB8 then 3 else 4
    center i n = (fromIntegral i + 0.5) / fromIntegral n
    count = w * h * fromInteger channels
    next (i,c:cs) = Just (round (255 * max 0 (min 1 c)), (i,cs))
    next (i,[]) =
      let (row,x) = i `divMod` w
          Color r g b a = sample (center x w, center (h-1-row) h)
      in next (i+1,take (fromInteger channels) [r,g,b,a])
