-- Orthographic projection and hidden-line clipping for this closed, consistently oriented cage.
module Projection (P(..), Tri, Edge, Shape, View(..), topology, project, visible, vertex, lerp) where

import Data.Array (Array, (!), accumArray)
import qualified Data.Array.Unboxed as U
import qualified Data.Map.Strict as M
import Data.List (sort, sortOn)
import MathDraw.Core (Pt2, Pt3, PathCmd(..))

data P = P !Double !Double !Double
type Edge = (Int,Int)
type Tri = (Int,Int,Int)
type Mesh = Array Int P
data Shape = Shape [Tri] [(Int,Int,Int,Int)] [(Bool,Edge)]
data View = View { points :: Mesh, front :: [Tri], rim :: [Edge]
                 , grid :: [(Bool,Edge)], bins :: Array Int [Tri] }

vertex :: P -> Pt2
vertex (P x y _) = (x,y)

minus :: P -> P -> P
minus (P x y z) (P a b c) = P (x-a) (y-b) (z-c)

cross :: P -> P -> P
cross (P x y z) (P a b c) = P (y*c-z*b) (z*a-x*c) (x*b-y*a)

dot :: P -> P -> Double
dot (P x y z) (P a b c) = x*a+y*b+z*c

side :: P -> P -> Double
side (P x y _) (P a b _) = x*b-y*a

lerp :: P -> P -> Double -> P
lerp (P x y z) (P a b c) u = P (x+(a-x)*u) (y+(b-y)*u) (z+(c-z)*u)

-- The cage adjacency never changes. Determine both owners of every edge once.
topology :: [[Int]] -> [(Bool,[Int])] -> Shape
topology faces curves = Shape tris shared linesUV
  where
    tris = concatMap split faces
    split [a,b,c,d] = [(a,b,c),(c,d,a)]
    split _ = error "subdivision must produce quads"
    owners = M.fromList [(e,i) | (i,(a,b,c)) <- zip [0..] tris, e <- [(a,b),(b,c),(c,a)]]
    shared = [(a,b,i,owners M.! (b,a)) | ((a,b),i) <- M.toList owners, a<b]
    linesUV = [(dir,e) | (dir,path) <- curves, e <- zip path (tail path)]

-- Screen-space tiles only accelerate the triangle query. All coordinates stay in pt.
tiles :: [P] -> [Int]
tiles ps = [64*y+x | y <- range ys, x <- range xs]
  where
    xs = [x | P x _ _ <- ps]
    ys = [y | P _ y _ <- ps]
    range values = [floor (minimum values/16)..floor (maximum values/16)]

project :: Shape -> Array Int Pt3 -> Double -> Double -> View
project (Shape tris shared gridUV) positions t b = View ps visibleFaces border gridUV buckets
  where
    oscillation = sin (2*pi*t)
    az = (-73+19*oscillation)*pi/180
    el = (29+10*oscillation-14*b)*pi/180
    right = P (-sin az) (cos az) 0
    eye = P (cos az*cos el) (sin az*cos el) (sin el)
    up = cross eye right
    scale = 219-18*b
    screen (x,y,z) = let p = P (x*scale) (y*scale) (z*scale)
                     in P (480+dot right p) (370+dot up p) (dot eye p)
    ps = fmap screen positions
    facing (i,j,k) = side (minus (ps!j) (ps!i)) (minus (ps!k) (ps!i)) > 0
    faces = U.listArray (0,length tris-1) (map facing tris) :: U.UArray Int Bool
    visibleFaces = [tri | (i,tri) <- zip [0..] tris, faces U.! i]
    border = sort [if faces U.! i then (p,q) else (q,p) |
                  (p,q,i,j) <- shared, faces U.! i /= faces U.! j]
    buckets = accumArray (flip (:)) [] (0,4095)
      [(bin,tri) | tri@(i,j,k) <- visibleFaces, bin <- tiles [ps!i,ps!j,ps!k]]

type Interval = (Double,Double)

trim :: Double -> Double -> Interval -> Maybe Interval
trim a b (lo,hi)
  | a < 0 && b < 0 = Nothing
  | left >= right = Nothing
  | otherwise = Just (left,right)
  where
    left = if a < 0 then max lo (a/(a-b)) else lo
    right = if b < 0 then min hi (a/(a-b)) else hi

occluded :: P -> P -> P -> P -> P -> Maybe Interval
occluded p q a b c = do
  depth <- trim (behind p) (behind q) (0,1)
  edge a b depth >>= edge b c >>= edge c a
  where
    n@(P _ _ nz) = cross (minus b a) (minus c a)
    behind pt = dot n (minus a pt) - 0.00001*nz
    edge u v = let delta = minus v u in trim (side delta (minus p u)) (side delta (minus q u))

visible :: View -> Edge -> [PathCmd]
visible view (i,j) = clip candidates []
  where
    ps = points view
    p = ps!i
    q = ps!j
    candidates = concatMap (bins view !) (tiles [p,q])
    clip [] spans = emit 0 (sortOn fst spans ++ [(1,1)])
    clip ((a,b,c):rest) spans
      | belongs i && belongs j = clip rest spans
      | otherwise = case occluded p q (ps!a) (ps!b) (ps!c) of
          Just (0,1) -> []
          Just hit -> clip rest (hit:spans)
          Nothing -> clip rest spans
      where belongs k = k==a || k==b || k==c
    emit _ [] = []
    emit start ((left,right):rest)
      | left-start > sqrt (encodeFloat 1 (-52)) = MoveTo (at start) : LineTo (at left) : next
      | otherwise = next
      where next = emit (max start right) rest
    at = vertex . lerp p q
