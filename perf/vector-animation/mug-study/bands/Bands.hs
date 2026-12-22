-- A separate illustration style: nested level sets of an affine screen-space field.
module Bands (draw) where

import Data.Array (Array, (!), accumArray, bounds, elems, rangeSize, listArray)
import qualified Data.Array.Unboxed as U
import qualified Data.IntMap.Strict as IM
import Data.List (foldl')
import MathDraw.Plain
import Projection

-- For a closed polygon, split at the most distant vertex and simplify each open arc.
simplify :: [Pt2] -> [PathCmd]
simplify ring = MoveTo (ps ! 0) : reduce 0 lastIndex [ClosePath]
  where
    lastIndex = length ring-1
    ps = listArray (0,lastIndex) ring
    reduce a b tailCmds
      | split /= a = reduce a split (reduce split b tailCmds)
      | b == lastIndex = tailCmds
      | otherwise = LineTo (ps ! b) : tailCmds
      where
        (x,y) = ps ! a
        (u,v) = ps ! b
        dx = u-x
        dy = v-y
        denom = max (encodeFloat 1 (-52)) (dx*dx+dy*dy)
        step (best,index) i = let (p,q) = ps ! i
                                  t = min 1 (max 0 (((p-x)*dx+(q-y)*dy)/denom))
                                  ex = p-x-t*dx
                                  ey = q-y-t*dy
                                  d = ex*ex+ey*ey
                              in if d>best then (d,i) else (best,index)
        (_,split) = foldl' step (0.08*0.08,a) [a+1..b-1]

rings :: (Int -> Pt2) -> [Edge] -> [PathCmd]
rings point edges = go (IM.fromListWith (++) [(a,[b]) | (a,b)<-edges]) edges
  where
    go _ [] = []
    go graph ((start,_):rest)
      | IM.notMember start graph = go graph rest
      | otherwise = let (path,next) = walk start start graph [point start]
                    in simplify (reverse path) ++ go next rest
    walk start i graph acc = case IM.lookup i graph of
      Just (j:js) ->
        let next = if null js then IM.delete i graph else IM.insert i js graph
            path = point j : acc
        in if j==start then (path,next) else walk start j next path
      _ -> error "open contour in projected closed surface"

-- Intersections on the same edge share a topological key, independent of traversal direction.
band :: View -> U.UArray Int Double -> Double -> [Tri] -> [PathCmd]
band view field level tris = rings coord (concatMap boundary (rim view) ++ map cutFace tris)
  where
    ps = points view
    size = rangeSize (bounds ps)
    cut i j = size + min i j*size + max i j
    sign i = field U.! i >= level
    coord k
      | k<size = vertex (ps!k)
      | otherwise = vertex (lerp (ps!a) (ps!b) ((field U.! a-level)/(field U.! a-field U.! b)))
      where (a,b) = (k-size) `divMod` size
    boundary (i,j) = case (sign i,sign j) of
      (True, True) -> [(i,j)]
      (True,False) -> [(i,cut i j)]
      (False,True) -> [(cut i j,j)]
      _ -> []
    cutFace (a,b,c) = case (sign a,sign b,sign c) of
      (True,False,False) -> (cut a b,cut c a)
      (False,True,False) -> (cut b c,cut a b)
      (False,False,True) -> (cut c a,cut b c)
      (False,True,True) -> (cut c a,cut a b)
      (True,False,True) -> (cut a b,cut b c)
      (True,True,False) -> (cut b c,cut c a)
      _ -> error "misclassified level-set triangle"

washes :: View -> [Path2DItem]
washes view = [Path2DItem path (Just (shade k)) Nothing | k <- [0..31],
               let path = band view field (level k) (crossings!k), not (null path)]
  where
    ps = points view
    field = U.listArray (bounds ps) [z+0.42*(y-360)-0.38*(x-480) | P x y z <- elems ps]
    level 0 = -900
    level k = -160+fromIntegral k*14
    shade k = let t = fromIntegral k/31 in rgb (0.11+0.87*t) (0.43+0.56*t) (0.58+0.37*t)
    -- A face contributes a contour only between its lowest and highest corner values.
    crossings = accumArray (flip (:)) [] (0,31)
      [(k,tri) | tri@(a,b,c) <- front view, let x = field U.! a, let y = field U.! b, let z = field U.! c,
        let lo = min x (min y z), let hi = max x (max y z), k <- [1..31], lo < level k, level k <= hi]
      :: Array Int [Tri]

shadow :: View -> [Path2DItem]
shadow view = [ellipse (210-11*fromIntegral j) | j<-[0..11::Int]]
  where
    y = minimum [v | P _ v _ <- elems (points view)] - 13
    ellipse r = Path2DItem path (Just (withAlpha 0.015 (rgb 0.08 0.25 0.31))) Nothing
      where
        path = [(if i==0 then MoveTo else LineTo) (480+r*cos a, y+0.12*r*sin a)
                | i<-[0..63::Int], let a=2*pi*fromIntegral i/64] ++ [ClosePath]

draw :: View -> [Path2DItem]
draw view = shadow view ++ washes view ++
  [ stroke (rgb 0.10 0.41 0.46) 1.20 (uv True)
  , stroke (rgb 0.055 0.26 0.36) 1.25 (uv False)
  , stroke (rgb 0.035 0.14 0.22) 2.1 (rim view) ]
  where
    uv dir = [edge | (flag,edge) <- grid view, flag == dir]
    stroke col w es = Path2DItem (concatMap (visible view) es) Nothing (Just (strokeSolid col w))
