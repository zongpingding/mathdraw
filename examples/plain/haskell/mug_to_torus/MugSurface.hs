-- Shared Catmull-Clark cage for all frames. Only the vertex coordinates change.
module MugSurface (geometry, indexedGeometry) where

import Data.Array (Array, (!), accumArray, array, bounds, elems, indices, listArray)
import Data.List (foldl')
import qualified Data.Map.Strict as M
import MathDraw.Core (Pt3)

type Field = Array Int Pt3
type Faces = [[Int]]
type Grid = [(Bool, [Int])]
data Cage = Cage Faces Grid [Field]

n, steps, top, low :: Int
n = 24
steps = 12
top = 10
low = 5

profile :: [(Double,Double,Double,Double)]
profile =
  [ (0.24,-0.94,0.24,-0.94), (0.67,-0.94,0.67,-0.94), (0.81,-0.94,0.81,-0.94)
  , (0.87,-0.88,0.87,-0.88), (0.87,-0.70,0.87,-0.70), (0.87,-0.49,0.87,-0.49)
  , (0.87,-0.28,0.87,-0.28), (0.87,-0.09,0.87,-0.09), (0.87,0.09,0.87,0.09)
  , (0.87,0.28,0.87,0.28), (0.87,0.49,0.87,0.49), (0.87,0.70,0.87,0.70)
  , (0.87,0.90,0.86,0.81), (0.855,0.97,0.83,0.87), (0.75,0.97,0.77,0.91)
  , (0.735,0.90,0.70,0.93), (0.735,0.55,0.61,0.94), (0.735,0.18,0.53,0.95)
  , (0.735,-0.18,0.45,0.96), (0.735,-0.58,0.37,0.97), (0.70,-0.74,0.30,0.98)
  , (0.58,-0.78,0.23,0.99), (0.24,-0.78,0.14,1.00) ]

bodyCount :: Int
bodyCount = length profile * n

ring :: Int -> [Int]
ring j
  | j == 0 = socket top 1
  | j == steps = socket low (-1)
  | otherwise = [bodyCount + 8*(j-1) + i | i <- [0..7]]
  where socket row sign = [(row+sign*k)*n + i `mod` n |
          (i,k) <- [(0,1),(1,1),(1,0),(1,-1),(0,-1),(-1,-1),(-1,0),(-1,1)]]

wrap :: [a] -> [a]
wrap xs = tail xs ++ [head xs]

sides :: [a] -> [(a,a)]
sides xs = zip xs (wrap xs)

faces :: Faces
faces = body ++ [reverse [0..n-1], [bodyCount-n..bodyCount-1]] ++ handle
  where
    hole j i = j `elem` [low-1,low,top-1,top] && (i == 0 || i == n-1)
    body = [[a,b,b+n,a+n] | j <- [0..length profile-2], i <- [0..n-1], not (hole j i),
             let a = j*n+i, let b = j*n+(i+1) `mod` n]
    handle = [[a,c,d,b] | j <- [0..steps-1], ((a,b),(c,d)) <- zip (sides (ring j)) (sides (ring (j+1)))]

field :: [Pt3] -> Field
field xs = listArray (0,length xs-1) xs

cup :: Bool -> Field
cup filled = field (body ++ handle)
  where
    body = [(-0.34+r*cos a,r*sin a,z) | (r0,z0,r1,z1) <- profile, i <- [0..n-1],
             let (r,z) = if filled then (r1,z1) else (r0,z0), let a = 2*pi*fromIntegral i/fromIntegral n]
    handle = [(0.53+(0.69+r*cos v)*sin a,r*sin v,(0.49+r*cos v)*cos a) |
               j <- [1..steps-1], i <- [0..7::Int], let a = pi*fromIntegral j/fromIntegral steps,
               let r = if j == 1 || j == steps-1 then 0.175 else 0.154, let v = pi*fromIntegral i/4]

add :: Pt3 -> Pt3 -> Pt3
add (x,y,z) (u,v,w) = (x+u,y+v,z+w)

scale :: Double -> Pt3 -> Pt3
scale s (x,y,z) = (s*x,s*y,s*z)

mean :: [Pt3] -> Pt3
mean xs = scale (1/fromIntegral (length xs)) (foldl' add (0,0,0) xs)

-- Solve on the two halves of the cup. Store both angles on unit circles
-- before subdivision, so the longitude cut cannot introduce a crease.
coordinates :: Field -> [Field]
coordinates base = [field [(cos u,sin u,cos v) | (u,v) <- uv],field [(sin v,0,0) | (_,v) <- uv]]
  where
    pins = M.fromList [(i,(if a<0 then a+2*pi else a, pi*fromIntegral (min k (8-k))/4))
          | j <- [0..steps], let a = 1.30*(1-2*fromIntegral j/fromIntegral steps),
            (k,i) <- zip [0::Int ..] (ring j)]
    adj = accumArray (flip (:)) [] (bounds base) (concatMap sides faces)
    fixV i v
      | col == 0 && row > low && row < top = pi
      | col == 0 || col == n `div` 2 = 0
      | otherwise = v
      where (row,col) = i `divMod` n
    relax prev = let next = array (bounds base) [(i,update prev i) | i <- indices base]
                 in foldl' (\() (u,v) -> u `seq` v `seq` ()) () (elems next) `seq` next
    update prev i = case M.lookup i pins of
      Just pin -> pin
      Nothing -> let ns = adj ! i
                     avg f = sum [f (prev ! j) | j <- ns] / fromIntegral (max 1 (length ns))
                 in (avg fst, fixV i (avg snd))
    start = listArray (bounds base) (repeat (pi,pi/2))
    solved = iterate relax start !! 1800
    uv = [(u,if y < 0 then -v else v) | i <- indices base, let (u,v) = solved ! i, let (_,y,_) = base ! i]

refine :: Cage -> Cage
refine (Cage fs grid fields) = Cage quads linesUV (map smooth fields)
  where
    limits = bounds (head fields)
    first = snd limits + 1
    numbered = zip [first..] fs
    around = accumArray (flip (:)) [] limits [(a,(b,k)) | (k,f) <- numbered, (a,b) <- sides f]
    directed = M.fromList [((a,b),k) | (k,f) <- numbered, (a,b) <- sides f]
    edges = [(a,b) | (a,b) <- M.keys directed, a < b]
    labels = M.fromAscList (zip edges [first+length fs..])
    mid a b = labels M.! (min a b,max a b)
    quads = [[a,mid a b,k,mid a prev] | (k,f) <- numbered,
             (prev,a,b) <- zip3 (last f:init f) f (wrap f)]
    split xs = concat [[a,mid a b] | (a,b) <- zip xs (tail xs)] ++ [last xs]
    linesUV = [(dir,split xs) | (dir,xs) <- grid]
    smooth ps = field (map vertex (indices ps) ++ elems centres ++ map edge edges)
      where
        centres = array (first,first+length fs-1) [(k,mean (map (ps !) f)) | (k,f) <- numbered]
        edge (a,b) = mean [ps ! a, ps ! b, centres ! (directed M.! (a,b)), centres ! (directed M.! (b,a))]
        vertex i
          | null ns = ps ! i
          | otherwise = add (ps ! i) (scale (1/fromIntegral (length ns)) (mean deltas))
          where ns = around ! i
                deltas = [add (add (ps ! j) (centres ! k)) (scale (-2) (ps ! i)) | (j,k) <- ns]

-- Keep the cage, connectivity and target poses shared across an animation.
indexedGeometry :: Int -> Double -> Double -> (Field, Faces, Grid)
indexedGeometry levels = pose
  where
    base = cup False
    paths = [(even k,[a,b]) | f <- faces, (k,(a,b)) <- zip [0::Int ..] (sides f), a < b]
    cage = Cage faces paths ([base,cup True] ++ coordinates base)
    Cage fs grid poses = iterate refine cage !! levels
    (mug,filled,uv,vw) = case poses of
      [p,q,r,s] -> (p,q,r,s)
      _ -> error "missing subdivision fields"
    target = [(r*cos u,0.435*sin v,r*sin u) | ((x,y,c),(s,_,_)) <- zip (elems uv) (elems vw),
               let u = atan2 y x, let v = atan2 s c, let r = 0.98+0.435*cos v]
    points = zip3 (elems mug) (elems filled) target
    blend t p q = add (scale (1-t) p) (scale t q)
    pose a b = (field [blend b (blend a p q) r | (p,q,r) <- points], fs, grid)

geometry :: Double -> Double -> ([Pt3],Faces,[(Bool,[Pt3])])
geometry = sample (indexedGeometry 2)
  where
    sample make a b = (elems ps, fs, [(dir,map (ps !) line) | (dir,line) <- grid])
      where (ps,fs,grid) = make a b
