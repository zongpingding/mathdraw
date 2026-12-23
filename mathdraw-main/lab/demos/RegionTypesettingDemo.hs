-- From clipping and boolean cuts to intact type around counters.
module RegionTypesettingDemo (figure) where

import qualified MathDraw.Core as C
import MathDraw.Lab.Base (Figure)
import qualified TextInRegion
import qualified GlyphPacking
import qualified Parshape

figure :: Figure
figure = do
  samples <- TextInRegion.figure
  paragraph <- Parshape.figure
  packed <- GlyphPacking.figure
  pure (C.vcat [samples,C.strutY 12,C.hcat [paragraph,C.strutX 10,packed]])
