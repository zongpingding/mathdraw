module Main (main) where

import MathDraw.Core.Dual
  ( Dual (..)
  , constD
  , dualDeriv
  , evalSurfaceWithNormal
  , evalWithDeriv
  )
import System.Exit (exitFailure)

assertNear :: String -> Double -> Double -> Double -> IO ()
assertNear label actual expected tol =
  if abs (actual - expected) <= tol
    then pure ()
    else do
      putStrLn ("FAIL [" ++ label ++ "]: got " ++ show actual ++ ", expected " ++ show expected)
      exitFailure

assertTrue :: String -> Bool -> IO ()
assertTrue label cond =
  if cond
    then pure ()
    else do
      putStrLn ("FAIL [" ++ label ++ "]")
      exitFailure

main :: IO ()
main = do
  -- 1. Eq and Ord compare real parts only (never derivative mismatch).
  assertTrue "Dual Eq ignores derivative" (Dual pi 1.0 == Dual pi 0.0)
  assertTrue "Dual Ord compares real part" (compare (Dual 2.0 9.0) (Dual 2.0 (-3.0)) == EQ)
  assertTrue "Dual Ord ordering" (Dual 1.0 10.0 < Dual 2.0 0.0)

  -- 2. Pole zero-protection produces finite 0.0 derivatives instead of NaN/Infinity.
  let dSqrt = dualDeriv (sqrt (Dual 0.0 1.0))
      dAsin = dualDeriv (asin (Dual 1.0 1.0))
      dAcos = dualDeriv (acos (Dual (-1.0) 1.0))
  assertTrue "sqrt(0) finite" (not (isNaN dSqrt) && not (isInfinite dSqrt) && dSqrt == 0.0)
  assertTrue "asin(1) finite" (not (isNaN dAsin) && not (isInfinite dAsin) && dAsin == 0.0)
  assertTrue "acos(-1) finite" (not (isNaN dAcos) && not (isInfinite dAcos) && dAcos == 0.0)

  -- 3. Analytic curve derivative with constD.
  let pitch = 0.35 :: Double
      ((_, _, _), (dx, dy, dz)) =
        evalWithDeriv (\t -> (cos t, sin t, constD pitch * t)) (pi / 4.0)
  assertNear "helix dx" dx (-sin (pi / 4.0)) 1e-12
  assertNear "helix dy" dy (cos (pi / 4.0)) 1e-12
  assertNear "helix dz" dz pitch 1e-12

  -- 4. Analytic surface normal on unit sphere at equator (u = 0, v = pi/2).
  let ((px, py, pz), (nx, ny, nz)) =
        evalSurfaceWithNormal
          (\u v -> (sin v * cos u, sin v * sin u, cos v))
          0.0
          (pi / 2.0)
  assertNear "sphere x" px 1.0 1e-12
  assertNear "sphere y" py 0.0 1e-12
  assertNear "sphere z" pz 0.0 1e-12
  assertNear "sphere |nx|" (abs nx) 1.0 1e-12
  assertNear "sphere ny" ny 0.0 1e-12
  assertNear "sphere nz" nz 0.0 1e-12

  putStrLn "All MathDraw.Core.Dual Haskell2010 tests passed."
