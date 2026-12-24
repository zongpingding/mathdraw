-- Internal numerical engine for MathDraw.Lab.GeometricScene:
-- forward-mode dual numbers, Gaussian elimination with partial pivoting,
-- and multi-start Levenberg-Marquardt damped least squares.
module MathDraw.Lab.Internal.GeoSolver
  ( Dual (..)
  , dConst
  , dSqrt
  , dHypot
  , dHinge
  , dot
  , normInf
  , solveLinear
  , runLM
  , lcgStep
  , lcgUniforms
  , jitterVec
  ) where

import Data.List (maximumBy)
import Data.Ord (comparing)

-- ============================================================================
-- Forward-Mode Dual Numbers
-- ============================================================================

data Dual = Dual !Double !Double deriving (Show, Eq)

dConst :: Double -> Dual
dConst x = Dual x 0.0

instance Num Dual where
  Dual a da + Dual b db = Dual (a + b) (da + db)
  Dual a da - Dual b db = Dual (a - b) (da - db)
  Dual a da * Dual b db = Dual (a * b) (da * b + a * db)
  negate (Dual a da)    = Dual (-a) (-da)
  abs (Dual a da)       = Dual (abs a) (if a >= 0.0 then da else -da)
  signum (Dual a _)     = Dual (signum a) 0.0
  fromInteger n         = Dual (fromInteger n) 0.0

instance Fractional Dual where
  Dual a da / Dual b db = Dual (a / b) ((da * b - a * db) / (b * b))
  fromRational r        = Dual (fromRational r) 0.0

dSqrt :: Dual -> Dual
dSqrt (Dual a da)
  | a <= 1.0e-18 = Dual 1.0e-9 0.0
  | otherwise    = let s = sqrt a in Dual s (da / (2.0 * s))

dHypot :: Dual -> Dual -> Dual
dHypot x y = dSqrt (x * x + y * y)

-- Smooth hinge barrier: active only when v > 0 (penalizes violation).
dHinge :: Dual -> Dual
dHinge v@(Dual a _) = if a > 0.0 then v else Dual 0.0 0.0

-- ============================================================================
-- Vector Helpers & Dense Linear Solver (Partial Pivoting)
-- ============================================================================

dot :: [Double] -> [Double] -> Double
dot u v = sum (zipWith (*) u v)

normInf :: [Double] -> Double
normInf [] = 0.0
normInf xs = maximum (map abs xs)

costSq :: [Double] -> Double
costSq r = 0.5 * dot r r

solveLinear :: [[Double]] -> [Double] -> Maybe [Double]
solveLinear aMat bVec = backSub <$> forwardElim (zipWith (\row b -> row ++ [b]) aMat bVec)

forwardElim :: [[Double]] -> Maybe [[Double]]
forwardElim [] = Just []
forwardElim rows =
  let (pivIdx, pivRow) = maximumBy (comparing (abs . head . snd)) (zip [0 :: Int ..] rows)
      pivVal = head pivRow
  in if abs pivVal < 1.0e-15 || isNaN pivVal
       then Nothing
       else
         let rest = [r | (i, r) <- zip [0 :: Int ..] rows, i /= pivIdx]
             elim r =
               let f = head r / pivVal
               in zipWith (\rv pv -> rv - f * pv) (tail r) (tail pivRow)
         in (pivRow :) <$> forwardElim (map elim rest)

backSub :: [[Double]] -> [Double]
backSub = foldr step []
  where
    step row solved =
      let piv = head row
          coeffs = init (tail row)
          rhs = last row
          s = sum (zipWith (*) coeffs solved)
      in ((rhs - s) / piv) : solved

-- ============================================================================
-- Levenberg-Marquardt Damped Least Squares
-- ============================================================================

lmStep :: [Double] -> [[Double]] -> Double -> Maybe [Double]
lmStep r jCols lambda =
  let n = length jCols
      jtj = [[dot (jCols !! i) (jCols !! j) | j <- [0 .. n - 1]] | i <- [0 .. n - 1]]
      g   = [negate (dot col r) | col <- jCols]
      damped =
        [ [ if i == j then val + lambda * (max 1.0e-6 val + 1.0e-6) else val
          | (j, val) <- zip [0 :: Int ..] row ]
        | (i, row) <- zip [0 :: Int ..] jtj ]
  in solveLinear damped g

-- Run LM given a residual evaluator and a (residual, jacobian-columns) evaluator.
runLM
  :: ([Double] -> [Double])
  -> ([Double] -> ([Double], [[Double]]))
  -> Int
  -> Double
  -> [Double]
  -> ([Double], Double, Int)
runLM evalRes evalResJac maxIter tol xInit = go 0 1.0e-3 xInit
  where
    go iter lambda x
      | iter >= maxIter =
          let r = evalRes x
          in (x, normInf r, iter)
      | otherwise =
          let (r, jCols) = evalResJac x
              err = normInf r
          in if err <= tol
               then (x, err, iter)
               else case lmStep r jCols lambda of
                 Nothing -> go (iter + 1) (min 1.0e8 (lambda * 10.0)) x
                 Just dx ->
                   let xTry = zipWith (+) x dx
                       rTry = evalRes xTry
                   in if costSq rTry < costSq r
                        then go (iter + 1) (max 1.0e-12 (lambda * 0.3)) xTry
                        else go (iter + 1) (min 1.0e8 (lambda * 5.0)) x

-- ============================================================================
-- Deterministic PRNG (LCG) for Multi-Start & RandomInstance
-- ============================================================================

lcgStep :: Int -> Int
lcgStep s = (1103515245 * s + 12345) `mod` 2147483648

-- Generate n deterministic pseudo-random numbers in [0, 1].
lcgUniforms :: Int -> Int -> [Double]
lcgUniforms seed count = go (abs seed + 1) count
  where
    go _ k | k <= 0 = []
    go s k =
      let s' = lcgStep s
          u  = fromIntegral (s' `mod` 1000003) / 1000003.0
      in u : go s' (k - 1)

jitterVec :: Int -> Double -> [Double] -> [Double]
jitterVec 0 _ xs = xs
jitterVec seed scale xs =
  let us = lcgUniforms (seed * 97 + 13) (length xs)
  in zipWith (\v u -> v + scale * (2.0 * u - 1.0)) xs us
