-- One run can be typeset, transformed locally, or used as solid geometry.
module TypographyDemo (figure) where

import qualified MathDraw.Core as C
import MathDraw.Lab.Base (Figure)
import qualified TextOnPath
import qualified TypographyEffects
import qualified GlyphExtrusionAndWarp

figure :: Figure
figure = do
  wave <- TextOnPath.figure
  effects <- TypographyEffects.figure
  solid <- GlyphExtrusionAndWarp.figure
  pure (C.vcat [wave,C.strutY 12,effects,C.strutY 12,solid])
