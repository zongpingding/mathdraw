module Main (main) where

import qualified MathDraw.Core as M
import qualified Data.ByteString as BS
import Data.List (nub,sort)
import MathDraw.Std.Color
import MathDraw.Std.Hyperbolic
import MathDraw.Std.Plot
import MathDraw.Std.Spherical
import MathDraw.Std.Surfaces
import MathDraw.Wire.MsgPack (MpVal (..), encodeMp, decodeMp)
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

solidCheck :: (Platonic, Int, Int, Int) -> IO ()
solidCheck (solid,v,e,f) = do
  let (points,faces) = platonicFaces solid 2
      edges is = zipWith (\i j -> sort [i,j]) is (tail is ++ take 1 is)
      outward (i:j:k:_) =
        let (a,b,c) = points !! i
            (x,y,z) = points !! j
            (u,w,t) = points !! k
        in a*(y*t-z*w)+b*(z*u-x*t)+c*(x*w-y*u) > 0
      outward _ = False
  assertTrue (show solid) (length points == v && length faces == f &&
    length (nub (concatMap edges faces)) == e && all outward faces)
  mapM_ (\(x,y,z) -> assertNear "radius" (x*x+y*y+z*z) 4 1e-12) points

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

  let (_, tangent) = evalWithDeriv (\t -> (t*t, t*t*t, 0)) 0
      (_, pole) = evalSurfaceWithNormal (\u v -> (sin v * cos u, sin v * sin u, cos v)) 0 0
  assertTrue "stationary tangent" (tangent == (0,0,0))
  assertTrue "degenerate polar cross product" (pole == (0,0,0))

  let num = M.curve3dNum (\t -> (t, t*t, -t)) (0,1) 10
      ts = M.curveDataTangents num
      (_, slope, _) = ts !! 5
      dup = M.curve3dFromPts [(0,0,0),(0,0,0),(0,2,0)]
      scene = M.meshNode (M.sphere M.defaultSphere)
      label = MpStr "\20013\25991\945\128512.pdf"
  assertTrue "numeric sample count" (length ts == 11)
  assertNear "central difference" slope 1 1e-12
  assertTrue "zero length segment" (M.evalCurveAtArc 1 dup == (0,2,0))
  assertTrue "scene identity" (scene <> mempty == scene && mempty <> scene == scene)
  assertTrue "UTF-8 round trip" (decodeMp (encodeMp label) == Right label)
  mapM_ solidCheck [(Cube,8,12,6),(Tetrahedron,4,6,4),(Octahedron,6,12,8),
                    (Dodecahedron,20,30,12),(Icosahedron,12,30,20)]
  let binary = MpBin (BS.pack [0..255])
      line = polyline3d [(0,0,0),(1,0,0),(1,0,0),(4,0,0)]
      (u,v,w) = hyperboloidPoint 1 2
      (x,y) = poincareDisk 1 2
  assertNear "hyperboloid" (w*w-u*u-v*v) 1 1e-12
  assertNear "disk" (x*x+y*y) ((w-1)/(w+1)) 1e-12
  assertTrue "equator" (spherePoint 1 0 0 == (1,0,0))
  assertTrue "arc length" (colorsByArc (M.evalColormapHs M.Turbo) line ==
                           map (M.evalColormapHs M.Turbo) [0,0.25,1])
  assertTrue "binary round trip" (decodeMp (encodeMp binary) == Right binary)
  putStrLn "All MathDraw Haskell2010 tests passed."
