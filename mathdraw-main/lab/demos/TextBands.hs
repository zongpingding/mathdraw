module TextBands (intervals, typeset) where

import Control.Monad (foldM)
import Data.List (nub, sort, sortOn)
import qualified MathDraw.Core as C
import TextCommon

type Span = (Double,Double)
type Placed = ([C.StampedAsset2D],[String],[String])

-- Within a vertex-free slab every boundary is linear. Both ends must fit.
slab :: [[C.Pt2]] -> Span -> [Span]
slab outlines (lo,hi) = pairs (sortOn (uncurry (+)) cuts)
  where
    slices ps = zip ps (drop 1 (cycle ps))
    cuts = [(at lo,at hi) | ps <- outlines, ((x,y),(a,b)) <- slices ps,
             min y b < (lo+hi)/2, max y b > (lo+hi)/2,
             let at z = x+(z-y)*(a-x)/(b-y)]
    pairs ((a,b):(c,d):rest) = [(max a b,min c d) | max a b < min c d] ++ pairs rest
    pairs _ = []

intervals :: [[C.Pt2]] -> Span -> [Span]
intervals outlines (lo,hi) =
  let ys = sort (nub (lo:hi:[y | (_,y) <- concat outlines, lo<y,y<hi]))
      pieces = map (slab outlines) (zip ys (tail ys))
      common as bs = [(max a c,min b d) | (a,b) <- as,(c,d) <- bs,max a c < min b d]
  in foldl1 common pieces

typeset :: C.Region2 -> [[C.Pt2]] -> [Double] -> C.TextSpec -> String -> C.Draw Placed
typeset container contours rows style source = do
  let slots = [(a+1,b-1,y) | y <- rows, (a,b) <- intervals contours (y-0.3*size,y+size), b-a>2]
  (stamps,used,left) <- foldM place ([],[],words source) slots
  check (unwords (used++left)==source) "Reading order or whitespace"
  pure (stamps,used,left)
  where
    size = C.textSizePt style
    place prev@(_,_,[]) _ = pure prev
    place prev@(ss,used,ws) (a,b,y) = do
      n <- fit (b-a) ws 0
      let phrase = unwords (take n ws)
      if n==0 then pure prev else do
        final <- C.shapeText style phrase
        (l,_,_,_) <- inkBox final
        let origin = (a-min 0 l,y)
        candidate <- paths origin final >>= region
        ok <- emptyBool C.RegionDifference candidate container
        check ok ("Outside container: " ++ phrase)
        ink <- stamp navy origin final
        pure (ink:ss,used++take n ws,drop n ws)
    fit width ws n
      | n==length ws || n>=32 = pure n
      | otherwise = do
          r <- C.shapeText style (unwords (take (n+1) ws))
          (l,b,t,h) <- inkBox r
          if max (advance r) t-min 0 l<=width && b>=(-0.3)*size && h<=size
            then fit width ws (n+1) else pure n
