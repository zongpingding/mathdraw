module Parshape (study,figure) where

import qualified MathDraw.Core as C
import MathDraw.Lab.Base (Figure)
import TextCommon
import TextBands

study :: Study
study = do
  let blocks = rect (8,8,255,192) ++ rect (266,8,410,192)
      hole = polygon [(130+52*cos t,100+52*sin t) | n <- [0..95::Int], let t = fromIntegral n*pi/48]
      source = unwords (concat (replicate 4 (words "office ffi q\x0301 AV To office V A To ffi q\x0301 office To ffi")))
  a <- region blocks
  b <- region hole
  c <- C.regionBool C.RegionDifference a b
  outlines <- rings <$> C.regionComponents c
  check (length (intervals outlines (95,105))==3) "Expected three intervals"
  let style = (spec 12) {C.textFont=face "Latin" []}
  (ss,used,left) <- typeset c outlines [176,159..13] style source
  check (null left && length ss>3) "Unplaced words"
  page <- panel 418 200 [layer [fill mist (concatMap polygon outlines)] (reverse ss)]
  pure (page,show (length ss,unwords used))

figure :: Figure
figure = fst <$> study
