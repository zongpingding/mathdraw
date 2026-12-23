module TextInRegion (study,figure) where

import qualified MathDraw.Core as C
import MathDraw.Lab.Base (Figure)
import TextCommon
import TextBands

study :: Study
study = do
  (container,ps) <- capital
  let outlines = rings ps
      border = concatMap polygon outlines
      bars = concat [polygon [(x,0),(x+6,0),(x+76,210),(x+70,210)] | x <- [-75,-63..165]]
      paper = layer [fill mist border] []
      render layers = panel 175 220 (paper:layers)
      source = unwords (concat (replicate 14 (words "a line of type can fit in a B and let its two eyes see")))
  clipped <- render [C.Overlay2DLayer (Just border) C.FillEvenOdd 1.0 [C.OverlayPath (fill teal bars)]]
  patternRegion <- region bars
  cut <- C.regionBool C.RegionIntersect patternRegion container >>= C.regionComponents
  real <- render [layer [fill gold (concatMap polygon (rings cut))] []]
  (ss,used,left) <- typeset container outlines [202,192..3] (spec 7) source
  check (length used>24 && not (null left)) "Unexpected line capacity"
  laid <- render [layer [] (reverse ss)]
  pure (C.hcat [clipped,C.strutX 10,real,C.strutX 10,laid],show (length used,unwords left))

figure :: Figure
figure = fst <$> study
