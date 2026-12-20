module GlyphPacking (study,figure) where

import Control.Monad (foldM)
import qualified MathDraw.Core as C
import MathDraw.Lab.Base (Figure)
import TextCommon

type Entry = (Rect,C.Region2,C.StampedAsset2D,Double)

overlap :: Rect -> Rect -> Bool
overlap (a,b,c,d) (e,f,g,h) = c>e && g>a && d>f && h>b

area :: [C.Pt2] -> Double
area ps = abs (sum [x*v-u*y | ((x,y),(u,v)) <- zip ps (tail (cycle ps))])/2

net :: C.ProfileRegion -> Double
net (C.ProfileRegion p hs) = area p-sum (map area hs)

try :: C.Region2 -> [Entry] -> C.GlyphRun -> C.Color -> [C.Pt2] -> C.Draw (Int,Maybe Entry)
try _ _ _ _ [] = pure (0,Nothing)
try c entries r col (pt@(x,y):pts) = do
  (l,b,t,h) <- inkBox r
  let bounds = (x+l,y+b,x+t,y+h)
      nearby = [s | (bb,s,_,_) <- entries, overlap bb bounds]
  a <- paths pt r >>= region
  inside <- emptyBool C.RegionDifference a c
  clear <- if inside then and <$> mapM (emptyBool C.RegionIntersect a) nearby else pure False
  if clear then do
    ink <- stamp col pt r
    footprint <- sum . map net <$> C.regionComponents a
    pure (1,Just (bounds,a,ink,footprint))
  else do
    (n,candidate) <- try c entries r col pts
    pure (n+1,candidate)

study :: Study
study = do
  (c,ps) <- capital
  let randoms = tail (iterate (\n -> n*48271 `mod` 2147483647) (2026::Int))
      points = [(fromIntegral (x `mod` 142),fromIntegral (y `mod` 200)) |
                  (x,y) <- zip randoms (drop 1 randoms)]
      place (used,n,miss) (i,ch) = do
        r <- C.shapeText (spec (if i<18 then 22 else 14)) [ch]
        (count,entry) <- try c used r ([navy,teal,gold]!!(i `mod` 3)) (take 32 (drop (i*32) points))
        pure (maybe used (:used) entry,n+count,maybe (ch:miss) (const miss) entry)
  (entries,attempts,left) <- foldM place ([],0,"") (zip [0..] (take 42 (cycle "MATHB8")))
  let fraction = sum [a | (_,_,_,a) <- entries]/sum (map net ps)
  check (fraction>0 && fraction<=1) "Invalid occupied area"
  page <- panel 175 220 [layer [fill mist (concatMap polygon (rings ps))] [s | (_,_,s,_) <- entries]]
  pure (page,show (attempts,fraction,reverse left))

figure :: Figure
figure = fst <$> study
