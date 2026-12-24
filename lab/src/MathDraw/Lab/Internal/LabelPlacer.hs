{-# LANGUAGE BangPatterns #-}
-- Geometry-aware automatic label placement engine for dense 2D diagrams.
-- Uses exact screen-space (pt) box-vs-segment, box-vs-circle, and box-vs-point
-- distance kernels, 3-ring polar candidate slots, greedy initialization,
-- deterministic simulated annealing (1-move), and coordinate-descent polish.
module MathDraw.Lab.Internal.LabelPlacer
  ( Box (..)
  , Obstacle (..)
  , LabelReq (..)
  , PlacedLabel (..)
  , boxOverlapArea
  , boxSegmentDist
  , boxCircleDist
  , placeLabels
  ) where

import Data.List (minimumBy, sortBy)
import Data.Ord (comparing)
import qualified MathDraw.Core as C
import MathDraw.Lab.Internal.GeoSolver (lcgStep)

-- Axis-aligned screen-space bounding box (pt): (x0, y0, x1, y1).
data Box = Box !Double !Double !Double !Double deriving (Show, Eq)

data Obstacle
  = ObsSegment !C.Pt2 !C.Pt2
  | ObsCircle  !C.Pt2 !Double
  | ObsPoint   !C.Pt2 !Double
  | ObsBox     !Box
  deriving (Show, Eq)

data LabelReq = LabelReq
  { lrAnchor :: !C.Pt2
  , lrWidth  :: !Double
  , lrHeight :: !Double
  } deriving (Show, Eq)

data PlacedLabel = PlacedLabel
  { plBox    :: !Box
  , plRing   :: !Int
  , plLeader :: !(Maybe (C.Pt2, C.Pt2))
  } deriving (Show, Eq)

data Slot = Slot
  { slBox      :: !Box
  , slCenter   :: !C.Pt2
  , slRing     :: !Int
  , slPrefCost :: !Double
  } deriving (Show, Eq)

-- ============================================================================
-- Exact Screen-Space Geometry Kernels
-- ============================================================================

hypot2 :: Double -> Double -> Double
hypot2 dx dy = sqrt (dx * dx + dy * dy)

boxOverlapArea :: Box -> Box -> Double
boxOverlapArea (Box ax0 ay0 ax1 ay1) (Box bx0 by0 bx1 by1) =
  let ox = max 0.0 (min ax1 bx1 - max ax0 bx0)
      oy = max 0.0 (min ay1 by1 - max ay0 by0)
  in ox * oy

boxGap :: Box -> Box -> Double
boxGap (Box ax0 ay0 ax1 ay1) (Box bx0 by0 bx1 by1) =
  let dx = max 0.0 (max (ax0 - bx1) (bx0 - ax1))
      dy = max 0.0 (max (ay0 - by1) (by0 - ay1))
  in hypot2 dx dy

boxPointDist :: Box -> C.Pt2 -> Double
boxPointDist (Box x0 y0 x1 y1) (px, py) =
  let cx = max x0 (min x1 px)
      cy = max y0 (min y1 py)
  in hypot2 (px - cx) (py - cy)

pointSegmentDist :: C.Pt2 -> C.Pt2 -> C.Pt2 -> Double
pointSegmentDist (px, py) (ax, ay) (bx, by) =
  let dx = bx - ax
      dy = by - ay
      l2 = dx * dx + dy * dy
      t  = if l2 < 1.0e-12 then 0.0 else max 0.0 (min 1.0 (((px - ax) * dx + (py - ay) * dy) / l2))
  in hypot2 (px - (ax + t * dx)) (py - (ay + t * dy))

-- Exact Liang-Barsky segment-box intersection test.
segmentHitsBox :: Box -> C.Pt2 -> C.Pt2 -> Bool
segmentHitsBox (Box x0 y0 x1 y1) (ax, ay) (bx, by) =
  let dx = bx - ax
      dy = by - ay
      clip p q (t0, t1)
        | abs p < 1.0e-12 = if q < 0.0 then Nothing else Just (t0, t1)
        | p < 0.0         = let t = q / p in if t > t1 then Nothing else Just (max t0 t, t1)
        | otherwise       = let t = q / p in if t < t0 then Nothing else Just (t0, min t1 t)
      step1 = clip (-dx) (ax - x0) (0.0, 1.0)
      step2 = step1 >>= clip dx (x1 - ax)
      step3 = step2 >>= clip (-dy) (ay - y0)
      step4 = step3 >>= clip dy (y1 - ay)
  in case step4 of
       Just (t0, t1) -> t0 <= t1
       Nothing       -> False

boxSegmentDist :: Box -> C.Pt2 -> C.Pt2 -> Double
boxSegmentDist b@(Box x0 y0 x1 y1) a bPt
  | segmentHitsBox b a bPt = 0.0
  | otherwise =
      minimum
        [ boxPointDist b a
        , boxPointDist b bPt
        , pointSegmentDist (x0, y0) a bPt
        , pointSegmentDist (x1, y0) a bPt
        , pointSegmentDist (x1, y1) a bPt
        , pointSegmentDist (x0, y1) a bPt
        ]

-- Exact distance from filled box to circle perimeter (center, radius).
boxCircleDist :: Box -> C.Pt2 -> Double -> Double
boxCircleDist b@(Box x0 y0 x1 y1) c@(cx, cy) r =
  let dMin = boxPointDist b c
      dMax = maximum [hypot2 (x - cx) (y - cy) | x <- [x0, x1], y <- [y0, y1]]
  in if r >= dMin && r <= dMax
       then 0.0
       else min (abs (r - dMin)) (abs (r - dMax))

-- ============================================================================
-- Multi-Ring Polar Candidate Slots & Hierarchical Energy Function
-- ============================================================================

mkSlots :: LabelReq -> [Slot]
mkSlots (LabelReq (ax, ay) w h) =
  [ mkSlot ring rDist rPen k
  | (ring, rDist, rPen) <- [(0, 3.2, 0.0), (1, 8.2, 32.0), (2, 14.5, 110.0)]
  , k <- [0 .. 15 :: Int]
  ]
  where
    clamp1 v = max (-1.0) (min 1.0 v)
    mkSlot ring d rPen k =
      let ang = fromIntegral k * (pi / 8.0)
          ux  = cos ang
          uy  = sin ang
          tx  = clamp1 (ux * 1.41421356)
          ty  = clamp1 (uy * 1.41421356)
          cx  = ax + ux * d + 0.5 * w * tx
          cy  = ay + uy * d + 0.5 * h * ty
          box = Box (cx - 0.5 * w) (cy - 0.5 * h) (cx + 0.5 * w) (cy + 0.5 * h)
          dirPen
            | k `mod` 4 == 0 = 0.0
            | k `mod` 2 == 0 = 1.5
            | otherwise      = 3.0
      in Slot box (cx, cy) ring (rPen + dirPen)

unaryCost :: Double -> Double -> [Obstacle] -> [C.Pt2] -> Int -> Slot -> Double
unaryCost vw vh obs anchors myIdx (Slot b@(Box x0 y0 x1 y1) (cx, cy) _ pref) =
  let myAnc@(ax, ay) = anchors !! myIdx
      ownDist = hypot2 (cx - ax) (cy - ay)
      vpPen = if x0 < 2.0 || y0 < 2.0 || x1 > vw - 2.0 || y1 > vh - 2.0 then 16000.0 else 0.0
      obsPen = sum (map (obsPenalty b myAnc) obs)
      ambPen = sum
        [ if hypot2 (cx - ox) (cy - oy) < ownDist * 0.90 then 2800.0 else 0.0
        | (j, (ox, oy)) <- zip [0 :: Int ..] anchors, j /= myIdx ]
  in pref + vpPen + obsPen + ambPen

obsPenalty :: Box -> C.Pt2 -> Obstacle -> Double
obsPenalty b myAnc obs = case obs of
  ObsPoint p@(px, py) r ->
    if hypot2 (px - fst myAnc) (py - snd myAnc) < 0.8
      then 0.0
      else
        let d = boxPointDist b p
        in if d < r + 1.4
             then 9000.0
             else if d < r + 4.0
               then let u = 1.0 - (d - (r + 1.4)) / 2.6 in 160.0 * u * u
               else 0.0
  ObsSegment p1 p2 ->
    let d = boxSegmentDist b p1 p2
    in if d <= 0.01
         then 820.0
         else if d < 2.2
           then let u = 1.0 - d / 2.2 in 140.0 * u * u
           else 0.0
  ObsCircle c r ->
    let d = boxCircleDist b c r
    in if d <= 0.01
         then 820.0
         else if d < 2.2
           then let u = 1.0 - d / 2.2 in 140.0 * u * u
           else 0.0
  ObsBox ob ->
    let oa = boxOverlapArea b ob
    in if oa > 0.0 then 7000.0 + 250.0 * oa else 0.0

pairCost :: Box -> Box -> Double
pairCost b1 b2 =
  let oa = boxOverlapArea b1 b2
  in if oa > 0.0
       then 6500.0 + 260.0 * oa
       else
         let g = boxGap b1 b2
         in if g < 1.8
              then let u = 1.0 - g / 1.8 in 180.0 * u * u
              else 0.0

-- ============================================================================
-- Greedy Initialization + Deterministic Simulated Annealing + Polish
-- ============================================================================

placeLabels :: Double -> Double -> [Obstacle] -> [LabelReq] -> [PlacedLabel]
placeLabels _ _ _ [] = []
placeLabels vw vh obs reqs =
  let n       = length reqs
      anchors = map lrAnchor reqs
      allSlots = map mkSlots reqs
      uTable  = [[unaryCost vw vh obs anchors i sl | sl <- sls] | (i, sls) <- zip [0 .. n - 1] allSlots]
      initSt  = greedyInit n allSlots uTable
      saSt    = anneal n allSlots uTable initSt 4000
      finalSt = coordDescent n allSlots uTable (coordDescent n allSlots uTable saSt)
  in [ mkPlaced (lrAnchor req) (allSlots !! i !! (finalSt !! i))
     | (i, req) <- zip [0 .. n - 1] reqs ]

mkPlaced :: C.Pt2 -> Slot -> PlacedLabel
mkPlaced anc@(ax, ay) (Slot b@(Box x0 y0 x1 y1) _ ring _) =
  let leader = if ring >= 2
                 then
                   let cx = max x0 (min x1 ax)
                       cy = max y0 (min y1 ay)
                   in Just (anc, (cx, cy))
                 else Nothing
  in PlacedLabel b ring leader

greedyInit :: Int -> [[Slot]] -> [[Double]] -> [Int]
greedyInit n allSlots uTable =
  let order = sortBy (flip (comparing (\i -> minimum (uTable !! i)))) [0 .. n - 1]
      step placed i =
        let score k =
              let bk = slBox (allSlots !! i !! k)
                  bin = sum [pairCost bk (slBox (allSlots !! j !! sj)) | (j, sj) <- placed]
              in (uTable !! i !! k) + bin
            bestK = minimumBy (comparing score) [0 .. length (allSlots !! i) - 1]
        in (i, bestK) : placed
      assoc = foldl step [] order
  in [maybe 0 id (lookup i assoc) | i <- [0 .. n - 1]]

labelEnergy :: Int -> [[Slot]] -> [[Double]] -> [Int] -> Int -> Int -> Double
labelEnergy n allSlots uTable st i k =
  let bk = slBox (allSlots !! i !! k)
      bin = sum [pairCost bk (slBox (allSlots !! j !! (st !! j))) | j <- [0 .. n - 1], j /= i]
  in (uTable !! i !! k) + bin

totalEnergy :: Int -> [[Slot]] -> [[Double]] -> [Int] -> Double
totalEnergy n allSlots uTable st =
  let u = sum [uTable !! i !! (st !! i) | i <- [0 .. n - 1]]
      b = sum [pairCost (slBox (allSlots !! i !! (st !! i))) (slBox (allSlots !! j !! (st !! j)))
              | i <- [0 .. n - 1], j <- [i + 1 .. n - 1]]
  in u + b

replaceAt :: Int -> a -> [a] -> [a]
replaceAt idx val xs = take idx xs ++ [val] ++ drop (idx + 1) xs

anneal :: Int -> [[Slot]] -> [[Double]] -> [Int] -> Int -> [Int]
anneal n allSlots uTable st0 maxSteps =
  let e0 = totalEnergy n allSlots uTable st0
  in go 0 20261225 st0 e0 st0 e0
  where
    go step seed cur curE best bestE
      | step >= maxSteps = best
      | otherwise =
          let s1 = lcgStep seed
              s2 = lcgStep s1
              s3 = lcgStep s2
              i  = s1 `mod` n
              nSlots = length (allSlots !! i)
              kNew = s2 `mod` nSlots
              kOld = cur !! i
              dE = labelEnergy n allSlots uTable cur i kNew
                 - labelEnergy n allSlots uTable cur i kOld
              frac = fromIntegral step / fromIntegral (max 1 maxSteps)
              temp = 420.0 * (0.0012 ** frac)
              u    = fromIntegral (s3 `mod` 1000003) / 1000003.0
              accept = dE <= 0.0 || u < exp (negate dE / temp)
              cur'  = if accept then replaceAt i kNew cur else cur
              curE' = if accept then curE + dE else curE
              (best', bestE') = if curE' < bestE then (cur', curE') else (best, bestE)
          in go (step + 1) s3 cur' curE' best' bestE'

coordDescent :: Int -> [[Slot]] -> [[Double]] -> [Int] -> [Int]
coordDescent n allSlots uTable st0 = foldl improve st0 [0 .. n - 1]
  where
    improve st i =
      let bestK = minimumBy (comparing (labelEnergy n allSlots uTable st i))
                            [0 .. length (allSlots !! i) - 1]
      in replaceAt i bestK st
