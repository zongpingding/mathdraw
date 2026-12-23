-- Internal 2D curve sampling, discontinuity splitting, clipping, and tick helpers.
module MathDraw.Lab.Internal.Plot2D
  ( PlotBounds (..)
  , PlotRect (..)
  , SampleConfig (..)
  , defaultSampleConfig
  , isFiniteDouble
  , splitDomainByBreaks
  , sampleFunctionSegments
  , inferYRange
  , niceTicks
  , formatTick
  , dataToScreen
  , clipPolylineToRect
  , polylineToPathCmds
  ) where

import Data.List (sort)
import qualified MathDraw.Core as C
import Text.Printf (printf)

data PlotBounds = PlotBounds
  { pbXMin :: Double
  , pbXMax :: Double
  , pbYMin :: Double
  , pbYMax :: Double
  } deriving (Show, Eq)

data PlotRect = PlotRect
  { prX0 :: Double
  , prY0 :: Double
  , prW  :: Double
  , prH  :: Double
  } deriving (Show, Eq)

data SampleConfig = SampleConfig
  { scBaseSamples   :: Int
  , scJumpLimitFrac :: Double
  , scBreakMargin   :: Double
  } deriving (Show, Eq)

defaultSampleConfig :: SampleConfig
defaultSampleConfig = SampleConfig
  { scBaseSamples   = 240
  , scJumpLimitFrac = 0.45
  , scBreakMargin   = 1.0e-4
  }

isFiniteDouble :: Double -> Bool
isFiniteDouble x = not (isNaN x || isInfinite x)

-- Split [xMin, xMax] around explicit discontinuity points with a small margin.
splitDomainByBreaks :: (Double, Double) -> [Double] -> Double -> [(Double, Double)]
splitDomainByBreaks (xMin, xMax) breaks margin
  | not (isFiniteDouble xMin && isFiniteDouble xMax) || xMin >= xMax = []
  | otherwise =
      let inner = sort [b | b <- breaks, isFiniteDouble b, b > xMin + margin, b < xMax - margin]
          go cur [] = [(cur, xMax) | xMax > cur + margin]
          go cur (b : bs) =
            let leftEnd = b - margin
                seg = [(cur, leftEnd) | leftEnd > cur + margin]
            in seg ++ go (b + margin) bs
      in go xMin inner

-- Sample a function into continuous polylines, splitting on non-finite values or pole jumps.
sampleFunctionSegments
  :: SampleConfig
  -> (Double -> Double)
  -> (Double, Double)
  -> [Double]
  -> Maybe (Double, Double)
  -> [[C.Pt2]]
sampleFunctionSegments cfg f dom breaks mYRange =
  let subDomains = splitDomainByBreaks dom breaks (scBreakMargin cfg)
      totalLen = max 1.0e-12 (sum [b - a | (a, b) <- subDomains])
      nTotal = max 16 (scBaseSamples cfg)
      ySpan = case mYRange of
        Just (y0, y1) -> max 1.0e-9 (y1 - y0)
        Nothing       -> 10.0
      maxJump = max 1.0e-6 (scJumpLimitFrac cfg * ySpan)
      sampleSub (a, b) =
        let n = max 8 (round (fromIntegral nTotal * ((b - a) / totalLen)) :: Int)
            step = (b - a) / fromIntegral n
            pts = [let x = a + fromIntegral i * step in (x, f x) | i <- [0 .. n]]
        in splitOnJumps maxJump mYRange pts
  in concatMap sampleSub subDomains

splitOnJumps :: Double -> Maybe (Double, Double) -> [C.Pt2] -> [[C.Pt2]]
splitOnJumps maxJump mYRange = finish . foldl step ([], [])
  where
    inCap y = case mYRange of
      Nothing       -> abs y <= 1.0e6
      Just (y0, y1) -> let spanY = max 1.0 (y1 - y0) in y >= y0 - 4.0 * spanY && y <= y1 + 4.0 * spanY
    validPt (x, y) = isFiniteDouble x && isFiniteDouble y && inCap y
    step (acc, cur) pt@(x1, y1)
      | not (validPt pt) = (flush cur acc, [])
      | otherwise = case cur of
          [] -> (acc, [pt])
          ((_, y0) : _) ->
            let bigJump = abs (y1 - y0) > maxJump && isOppositeJump y0 y1
                extremeJump = abs (y1 - y0) > 2.5 * maxJump
            in if bigJump || extremeJump
                 then (flush cur acc, [(x1, y1)])
                 else (acc, pt : cur)
    isOppositeJump y0 y1 = (y0 * y1 < 0.0) && (abs y0 > 0.25 * maxJump || abs y1 > 0.25 * maxJump)
    flush cur acc = if length cur >= 2 then reverse cur : acc else acc
    finish (acc, cur) = reverse (flush cur acc)

-- Infer a safe y-range from sampled segments, adding padding for flat curves.
inferYRange :: [[C.Pt2]] -> (Double, Double)
inferYRange segs =
  let ys = [y | seg <- segs, (_, y) <- seg, isFiniteDouble y]
  in case ys of
       [] -> (-1.0, 1.0)
       _  ->
         let lo = minimum ys
             hi = maximum ys
             spanY = hi - lo
         in if spanY < 1.0e-9
              then (lo - 1.0, hi + 1.0)
              else (lo - 0.08 * spanY, hi + 0.08 * spanY)

-- Compute clean human-readable tick positions within [lo, hi].
niceTicks :: (Double, Double) -> Int -> [Double]
niceTicks (lo, hi) maxTicks
  | not (isFiniteDouble lo && isFiniteDouble hi) || hi <= lo || maxTicks < 2 = []
  | otherwise =
      let rawStep = (hi - lo) / fromIntegral (maxTicks - 1)
          mag = 10.0 ** fromIntegral (floor (logBase 10 rawStep) :: Int)
          norm = rawStep / mag
          step = mag * pickNice norm
          startIdx = ceiling ((lo - 1.0e-9 * step) / step) :: Int
          endIdx = floor ((hi + 1.0e-9 * step) / step) :: Int
          ticks = [cleanZero (fromIntegral k * step) | k <- [startIdx .. endIdx]]
      in filter (\v -> v >= lo - 1.0e-9 * step && v <= hi + 1.0e-9 * step) ticks
  where
    pickNice n
      | n <= 1.0  = 1.0
      | n <= 2.0  = 2.0
      | n <= 2.5  = 2.5
      | n <= 5.0  = 5.0
      | otherwise = 10.0
    cleanZero v = if abs v < 1.0e-12 then 0.0 else v

formatTick :: Double -> String
formatTick v
  | abs v < 1.0e-12 = "0"
  | abs (v - fromIntegral (round v :: Int)) < 1.0e-6 = show (round v :: Int)
  | abs v >= 100.0 || abs v < 0.01 = printf "%.2g" v
  | otherwise = stripZeros (printf "%.2f" v)
  where
    stripZeros s =
      let r = dropWhile (== '0') (reverse s)
      in reverse (case r of ('.' : rest) -> rest; _ -> r)

-- Map data coordinates to top-left screen coordinates (pt).
dataToScreen :: PlotBounds -> PlotRect -> C.Pt2 -> C.Pt2
dataToScreen b r (x, y) =
  let tx = (x - pbXMin b) / max 1.0e-12 (pbXMax b - pbXMin b)
      ty = (y - pbYMin b) / max 1.0e-12 (pbYMax b - pbYMin b)
  in (prX0 r + tx * prW r, prY0 r + ty * prH r)

-- Clip a polyline in data coordinates to PlotBounds using Liang-Barsky per segment.
clipPolylineToRect :: PlotBounds -> [C.Pt2] -> [[C.Pt2]]
clipPolylineToRect b pts =
  let segs = zip pts (drop 1 pts)
      step (acc, cur) (p0, p1) =
        case clipSegment b p0 p1 of
          Nothing -> (flush cur acc, [])
          Just (q0, q1) ->
            case cur of
              [] -> (acc, [q1, q0])
              (lastPt : _)
                | distSq lastPt q0 < 1.0e-12 -> (acc, q1 : cur)
                | otherwise                  -> (flush cur acc, [q1, q0])
      flush cur acc = if length cur >= 2 then reverse cur : acc else acc
      (done, tailSeg) = foldl step ([], []) segs
  in reverse (flush tailSeg done)

distSq :: C.Pt2 -> C.Pt2 -> Double
distSq (x0, y0) (x1, y1) = (x1 - x0) * (x1 - x0) + (y1 - y0) * (y1 - y0)

clipSegment :: PlotBounds -> C.Pt2 -> C.Pt2 -> Maybe (C.Pt2, C.Pt2)
clipSegment b (x0, y0) (x1, y1) =
  let dx = x1 - x0
      dy = y1 - y0
      checks =
        [ (-dx, x0 - pbXMin b)
        , ( dx, pbXMax b - x0)
        , (-dy, y0 - pbYMin b)
        , ( dy, pbYMax b - y0)
        ]
  in case foldl clipEdge (Just (0.0, 1.0)) checks of
       Nothing -> Nothing
       Just (t0, t1) -> Just ((x0 + t0 * dx, y0 + t0 * dy), (x0 + t1 * dx, y0 + t1 * dy))

clipEdge :: Maybe (Double, Double) -> (Double, Double) -> Maybe (Double, Double)
clipEdge Nothing _ = Nothing
clipEdge (Just (t0, t1)) (p, q)
  | abs p < 1.0e-14 = if q < 0.0 then Nothing else Just (t0, t1)
  | p < 0.0 =
      let r = q / p
      in if r > t1 then Nothing else Just (max t0 r, t1)
  | otherwise =
      let r = q / p
      in if r < t0 then Nothing else Just (t0, min t1 r)

polylineToPathCmds :: [C.Pt2] -> [C.PathCmd]
polylineToPathCmds [] = []
polylineToPathCmds (p : ps) = C.MoveTo p : map C.LineTo ps
