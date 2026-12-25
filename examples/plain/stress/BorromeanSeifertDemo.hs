-- BorromeanSeifertDemo.hs
-- Self-contained pure Haskell2010 MathDraw.Plain showcase:
--   * Exact genus-1 orientable Seifert surface of the Borromean rings via
--     van Oosterom-Strackee solid-angle harmonic map + open Marching Tetrahedra
--     + analytical boundary snapping + volume-preserving Taubin smoothing.
--   * Dual-tone chartreuse / emerald-lime / warm honey-gold / deep olive-bronze
--     Seifert surface vertex shading paired with cool-to-warm depth-cued
--     Borromean boundary tubes.
--   * Unified HLR-occluded iso-depth contour bands (continuous across both
--     surface and tubes) plus smooth C^infty iso-radius & symmetry UV curves.
--
-- Compile & run (zero Python / zero external data files):
--   ghc -O2 -Wall -Werror -package mathdraw -package array -package containers \
--       BorromeanSeifertDemo.hs -o borromean_seifert
--   ./borromean_seifert [output.pdf]
module BorromeanSeifertDemo (buildScene) where

import Control.Monad (forM_)
import Control.Monad.ST (ST, runST)
import Data.Array (Array, (!), accumArray, array, bounds, listArray)
import Data.Array.ST (STUArray, newArray, readArray, writeArray)
import Data.Array.Unboxed (UArray)
import qualified Data.Array.Unboxed as UA
import Data.List (foldl')
import qualified Data.IntMap.Strict as IM
import qualified Data.IntSet as IS
import MathDraw.Plain

--------------------------------------------------------------------------------
-- 1. Scene & Geometry Constants
--------------------------------------------------------------------------------

ringA :: Double
ringA = 1.65

ringB :: Double
ringB = 0.88

tubeRadius :: Double
tubeRadius = 0.105

gridN :: Int
gridN = 68

gridLim :: Double
gridLim = 1.92

camEyePos :: Pt3
camEyePos = (3.55, 4.35, 3.15)

viewDir :: Vec3
viewDir = vUnit camEyePos

-- Orthonormal camera-plane basis (camRight, camUpVec) perpendicular to viewDir
camRight :: Vec3
camRight = vUnit (vCross (0.0, 0.0, 1.0) viewDir)

camUpVec :: Vec3
camUpVec = vUnit (vCross viewDir camRight)

clamp01 :: Double -> Double
clamp01 x
  | x < 0.0   = 0.0
  | x > 1.0   = 1.0
  | otherwise = x

lerpRgb :: (Double, Double, Double) -> (Double, Double, Double) -> Double -> (Double, Double, Double)
lerpRgb (r0, g0, b0) (r1, g1, b1) t =
  (r0 + (r1 - r0) * t, g0 + (g1 - g0) * t, b0 + (b1 - b0) * t)

--------------------------------------------------------------------------------
-- 2. Borromean Rings Parametric Geometry & Analytical Projection
--------------------------------------------------------------------------------

ringPoint :: Int -> Double -> Pt3
ringPoint k t =
  let ca = ringA * cos t
      sb = ringB * sin t
  in case k of
       0 -> (ca, sb, 0.0)
       1 -> (0.0, ca, sb)
       _ -> (sb, 0.0, ca)

ringTangent :: Int -> Double -> Vec3
ringTangent k t =
  let dca = -ringA * sin t
      dsb =  ringB * cos t
  in vUnit $ case k of
       0 -> (dca, dsb, 0.0)
       1 -> (0.0, dca, dsb)
       _ -> (dsb, 0.0, dca)

ringPlaneNormal :: Int -> Vec3
ringPlaneNormal k = case k of
  0 -> (0.0, 0.0, 1.0)
  1 -> (1.0, 0.0, 0.0)
  _ -> (0.0, 1.0, 0.0)

-- Analytical nearest point on the 2D ellipse (a cos t, b sin t) via Newton iteration
nearestEllipse2D :: Double -> Double -> Double -> Double -> (Double, Double)
nearestEllipse2D a b px py =
  let t0 = atan2 (py * a) (px * b)
      step t =
        let ct = cos t
            st = sin t
            ex = a * ct
            ey = b * st
            dx = ex - px
            dy = ey - py
            -- f(t) = 0.5 * ((ex - px)^2 + (ey - py)^2)
            f1 = -a * st * dx + b * ct * dy
            f2 = a * a * st * st + b * b * ct * ct - a * ct * dx - b * st * dy
        in if abs f2 > 1e-10 then t - f1 / f2 else t
      tFinal = step (step (step (step t0)))
  in (a * cos tFinal, b * sin tFinal)

-- Nearest point and squared distance from p to the union of the 3 Borromean rings
nearestOnBorromean :: Pt3 -> (Pt3, Double)
nearestOnBorromean p@(x, y, z) =
  let (x0, y0) = nearestEllipse2D ringA ringB x y
      q0 = (x0, y0, 0.0)
      (y1, z1) = nearestEllipse2D ringA ringB y z
      q1 = (0.0, y1, z1)
      (z2, x2) = nearestEllipse2D ringA ringB z x
      q2 = (x2, 0.0, z2)
      d0 = vNormSq (vSub p q0)
      d1 = vNormSq (vSub p q1)
      d2 = vNormSq (vSub p q2)
  in if d0 <= d1 && d0 <= d2
       then (q0, d0)
       else if d1 <= d2
         then (q1, d1)
         else (q2, d2)

--------------------------------------------------------------------------------
-- 3. Exact van Oosterom-Strackee Solid Angle Harmonic Field on N^3 Grid
--------------------------------------------------------------------------------

-- Precomputed polygon edges for one Borromean ring
data RingPoly = RingPoly
  { rpX0 :: !(UArray Int Double)
  , rpY0 :: !(UArray Int Double)
  , rpZ0 :: !(UArray Int Double)
  , rpX1 :: !(UArray Int Double)
  , rpY1 :: !(UArray Int Double)
  , rpZ1 :: !(UArray Int Double)
  , rpM  :: !Int
  }

buildRingPoly :: Int -> Int -> RingPoly
buildRingPoly k m =
  let pts = [ ringPoint k (2.0 * pi * fromIntegral i / fromIntegral m) | i <- [0 .. m - 1] ]
      ptsNext = drop 1 pts ++ take 1 pts
      mkArr f = UA.listArray (0, m - 1) (map f pts)
      mkArrN f = UA.listArray (0, m - 1) (map f ptsNext)
  in RingPoly
       (mkArr (\(x, _, _) -> x))
       (mkArr (\(_, y, _) -> y))
       (mkArr (\(_, _, z) -> z))
       (mkArrN (\(x, _, _) -> x))
       (mkArrN (\(_, y, _) -> y))
       (mkArrN (\(_, _, z) -> z))
       m

-- Exact signed solid angle of closed planar loop around origin seen from (px, py, pz)
solidAngleLoopAt :: RingPoly -> Double -> Double -> Double -> Double
solidAngleLoopAt rp px py pz =
  let ax = -px
      ay = -py
      az = -pz
      na = sqrt (ax * ax + ay * ay + az * az)
      m  = rpM rp
      x0s = rpX0 rp; y0s = rpY0 rp; z0s = rpZ0 rp
      x1s = rpX1 rp; y1s = rpY1 rp; z1s = rpZ1 rp
      go j acc
        | j >= m    = acc
        | otherwise = j `seq` acc `seq`
            let bx = x0s UA.! j - px
                by = y0s UA.! j - py
                bz = z0s UA.! j - pz
                cx = x1s UA.! j - px
                cy = y1s UA.! j - py
                cz = z1s UA.! j - pz
                nb = sqrt (bx * bx + by * by + bz * bz)
                nc = sqrt (cx * cx + cy * cy + cz * cz)
                bxcx = by * cz - bz * cy
                bxcy = bz * cx - bx * cz
                bxcz = bx * cy - by * cx
                num  = ax * bxcx + ay * bxcy + az * bxcz
                ab   = ax * bx + ay * by + az * bz
                bc   = bx * cx + by * cy + bz * cz
                ca   = cx * ax + cy * ay + cz * az
                den  = na * nb * nc + ab * nc + bc * na + ca * nb
            in go (j + 1) (acc + 2.0 * atan2 num den)
  in go 0 0.0

gridCoord :: Int -> Double
gridCoord i = -gridLim + (2.0 * gridLim) * fromIntegral i / fromIntegral (gridN - 1)

gridIdx :: Int -> Int -> Int -> Int
gridIdx ix iy iz = (ix * gridN + iy) * gridN + iz

computeHarmonicGrid :: (UArray Int Double, UArray Int Double)
computeHarmonicGrid =
  let r0 = buildRingPoly 0 64
      r1 = buildRingPoly 1 64
      r2 = buildRingPoly 2 64
      nTot = gridN * gridN * gridN
  in runST $ do
       sinArr <- newArray (0, nTot - 1) 0.0 :: ST s (STUArray s Int Double)
       cosArr <- newArray (0, nTot - 1) 0.0 :: ST s (STUArray s Int Double)
       forM_ [0 .. gridN - 1] $ \ix -> do
         let x = gridCoord ix
         forM_ [0 .. gridN - 1] $ \iy -> do
           let y = gridCoord iy
           forM_ [0 .. gridN - 1] $ \iz -> do
             let z = gridCoord iz
                 omega = solidAngleLoopAt r0 x y z
                       + solidAngleLoopAt r1 x y z
                       + solidAngleLoopAt r2 x y z
                 th = 0.5 * omega
                 idx = gridIdx ix iy iz
             writeArray sinArr idx (sin th)
             writeArray cosArr idx (cos th)
       sFrozen <- freezeU sinArr
       cFrozen <- freezeU cosArr
       pure (sFrozen, cFrozen)
  where
    freezeU :: STUArray s Int Double -> ST s (UArray Int Double)
    freezeU arr = do
      let nTot = gridN * gridN * gridN
      vals <- mapM (readArray arr) [0 .. nTot - 1]
      pure (UA.listArray (0, nTot - 1) vals)

--------------------------------------------------------------------------------
-- 4. Open Marching Tetrahedra (sin(theta) == 0 inside cos(theta) < -0.12)
--------------------------------------------------------------------------------

cubeCorner :: Int -> (Int, Int, Int)
cubeCorner 0 = (0, 0, 0)
cubeCorner 1 = (1, 0, 0)
cubeCorner 2 = (1, 1, 0)
cubeCorner 3 = (0, 1, 0)
cubeCorner 4 = (0, 0, 1)
cubeCorner 5 = (1, 0, 1)
cubeCorner 6 = (1, 1, 1)
cubeCorner _ = (0, 1, 1)

kuhnTets :: [(Int, Int, Int, Int)]
kuhnTets =
  [ (0, 5, 1, 6), (0, 1, 2, 6), (0, 2, 3, 6)
  , (0, 3, 7, 6), (0, 7, 4, 6), (0, 4, 5, 6)
  ]

data RawMesh = RawMesh !(Array Int Pt3) ![(Int, Int, Int)]

extractOpenSeifert :: UArray Int Double -> UArray Int Double -> RawMesh
extractOpenSeifert sinA cosA =
  let nTot = gridN * gridN * gridN
      edgeKey u v = if u < v then u * nTot + v else v * nTot + u
      ptOf (ix, iy, iz) = (gridCoord ix, gridCoord iy, gridCoord iz)

      getEdgeVert (emap, vlist, nv) p0 p1 s0 s1 =
        let u = gridIdxOf p0
            v = gridIdxOf p1
            k = edgeKey u v
        in case IM.lookup k emap of
             Just idx -> (idx, (emap, vlist, nv))
             Nothing ->
               let denom = s0 - s1
                   t = clamp01 (if abs denom < 1e-12 then 0.5 else s0 / denom)
                   q = vLerp t (ptOf p0) (ptOf p1)
               in (nv, (IM.insert k nv emap, q : vlist, nv + 1))

      gridIdxOf (ix, iy, iz) = gridIdx ix iy iz

      processTet (st, tris) (p0, p1, p2, p3) =
        let ps = [p0, p1, p2, p3]
            svs = map (\p -> sinA UA.! gridIdxOf p) ps
            cvs = map (\p -> cosA UA.! gridIdxOf p) ps
        in if maximum cvs > 0.15
             then (st, tris)
             else
               let tagged = zip ps svs
                   pos = filter (\(_, s) -> s > 0.0) tagged
                   neg = filter (\(_, s) -> s <= 0.0) tagged
               in case (pos, neg) of
                    ([(pa, sa)], [(na, sna), (nb, snb), (nc, snc)]) ->
                      let (v0, st1) = getEdgeVert st  pa na sa sna
                          (v1, st2) = getEdgeVert st1 pa nb sa snb
                          (v2, st3) = getEdgeVert st2 pa nc sa snc
                      in (st3, (v0, v1, v2) : tris)
                    ([(pa, sa), (pb, sb), (pc, sc)], [(na, sna)]) ->
                      let (v0, st1) = getEdgeVert st  na pa sna sa
                          (v1, st2) = getEdgeVert st1 na pb sna sb
                          (v2, st3) = getEdgeVert st2 na pc sna sc
                      in (st3, (v0, v2, v1) : tris)
                    ([(pa, sa), (pb, sb)], [(na, sna), (nb, snb)]) ->
                      let (v00, st1) = getEdgeVert st  pa na sa sna
                          (v01, st2) = getEdgeVert st1 pa nb sa snb
                          (v10, st3) = getEdgeVert st2 pb na sb sna
                          (v11, st4) = getEdgeVert st3 pb nb sb snb
                      in (st4, (v00, v01, v11) : (v00, v11, v10) : tris)
                    _ -> (st, tris)

      cells =
        [ (ix, iy, iz)
        | ix <- [0 .. gridN - 2]
        , iy <- [0 .. gridN - 2]
        , iz <- [0 .. gridN - 2]
        , let cs = [ gridIdx (ix + dx) (iy + dy) (iz + dz)
                   | c <- [0 .. 7]
                   , let (dx, dy, dz) = cubeCorner c
                   ]
              sVals = map (sinA UA.!) cs
              cVals = map (cosA UA.!) cs
        , any (< (-0.12)) cVals && any (> 0.0) sVals && any (<= 0.0) sVals
        ]

      stepCell acc (ix, iy, iz) =
        let cPt c = let (dx, dy, dz) = cubeCorner c in (ix + dx, iy + dy, iz + dz)
        in foldl' (\a (c0, c1, c2, c3) -> processTet a (cPt c0, cPt c1, cPt c2, cPt c3)) acc kuhnTets

      ((_, vRev, nvFinal), rawTris) = foldl' stepCell ((IM.empty, [], 0), []) cells
      vArr = listArray (0, nvFinal - 1) (reverse vRev)
      goodTris = filter (\(a, b, c) -> a /= b && b /= c && c /= a) rawTris
  in RawMesh vArr goodTris

--------------------------------------------------------------------------------
-- 5. Orientation, Boundary Snapping & Volume-Preserving Taubin Smoothing
--------------------------------------------------------------------------------

sampleGradSin :: UArray Int Double -> Pt3 -> Vec3
sampleGradSin sinA (x, y, z) =
  let clampI i = max 1 (min (gridN - 2) i)
      toI c = clampI (round ((c + gridLim) / (2.0 * gridLim) * fromIntegral (gridN - 1)))
      ix = toI x; iy = toI y; iz = toI z
      gx = sinA UA.! gridIdx (ix + 1) iy iz - sinA UA.! gridIdx (ix - 1) iy iz
      gy = sinA UA.! gridIdx ix (iy + 1) iz - sinA UA.! gridIdx ix (iy - 1) iz
      gz = sinA UA.! gridIdx ix iy (iz + 1) - sinA UA.! gridIdx ix iy (iz - 1)
  in (gx, gy, gz)

orientAndSmoothSeifert :: UArray Int Double -> RawMesh -> (Array Int Pt3, [(Int, Int, Int)])
orientAndSmoothSeifert sinA (RawMesh vArr0 tris0) =
  let (lo, hi) = bounds vArr0
      nv = hi - lo + 1
      -- 1. Orient triangles consistently with grad(sin(theta))
      orientTri (a, b, c) =
        let pa = vArr0 ! a; pb = vArr0 ! b; pc = vArr0 ! c
            fn = vCross (vSub pb pa) (vSub pc pa)
            gt = vAdd (sampleGradSin sinA pa) (vAdd (sampleGradSin sinA pb) (sampleGradSin sinA pc))
        in if vDot fn gt < 0.0 then (a, c, b) else (a, b, c)
      trisOriented = map orientTri tris0

      -- 2. Find boundary vertices (incident to edges with count == 1)
      ek u v = if u < v then u * nv + v else v * nv + u
      addEdge m (u, v) = IM.insertWith (+) (ek u v) (1 :: Int) m
      edgeCounts = foldl' (\m (a, b, c) -> addEdge (addEdge (addEdge m (a, b)) (b, c)) (c, a)) IM.empty trisOriented
      bVerts = IM.foldlWithKey' (\s k cnt ->
        if cnt == 1 then IS.insert (k `div` nv) (IS.insert (k `mod` nv) s) else s) IS.empty edgeCounts

      -- 3. Snap boundary & near-ring vertices analytically onto the 3 Borromean rings
      snapInfo =
        [ let p = vArr0 ! i
              (q, d2) = nearestOnBorromean p
              isFixed = IS.member i bVerts || d2 < (0.050 * 0.050)
          in (i, (if isFixed then q else p, isFixed))
        | i <- [lo .. hi]
        ]
      vSnapped = array (lo, hi) [ (i, fst info) | (i, info) <- snapInfo ]
      fixedArr = UA.array (lo, hi) [ (i, snd info) | (i, info) <- snapInfo ] :: UArray Int Bool

      -- 4. Build vertex adjacency lists
      adjRaw = accumArray (\xs x -> x : xs) [] (lo, hi)
        [ pair
        | (a, b, c) <- trisOriented
        , pair <- [(a, b), (a, c), (b, a), (b, c), (c, a), (c, b)]
        ]
      adjArr = array (lo, hi) [ (i, IS.toList (IS.fromList (adjRaw ! i))) | i <- [lo .. hi] ]

      -- 5. Volume-preserving Taubin smoothing (10 iterations)
      smoothStep :: Double -> Array Int Pt3 -> Array Int Pt3
      smoothStep factor pts =
        array (lo, hi)
          [ (i, if fixedArr UA.! i || null nbs
                  then pts ! i
                  else
                    let (sx, sy, sz) = foldl' (\(ax, ay, az) j ->
                          let (px, py, pz) = pts ! j in (ax + px, ay + py, az + pz)) (0.0, 0.0, 0.0) nbs
                        invN = 1.0 / fromIntegral (length nbs)
                        avg = (sx * invN, sy * invN, sz * invN)
                        p = pts ! i
                    in vAdd p (vScale factor (vSub avg p)))
          | i <- [lo .. hi]
          , let nbs = adjArr ! i
          ]

      vSmooth = foldl' (\pts _ -> smoothStep (-0.48) (smoothStep 0.45 pts)) vSnapped ([1 .. 10] :: [Int])

      -- 6. Filter out degenerate triangles produced by boundary snapping
      validTri (a, b, c) =
        let pa = vSmooth ! a; pb = vSmooth ! b; pc = vSmooth ! c
        in vNorm (vCross (vSub pb pa) (vSub pc pa)) > 2e-6
      trisClean = filter validTri trisOriented
  in (vSmooth, trisClean)

computeVertexNormals :: Array Int Pt3 -> [(Int, Int, Int)] -> Array Int Vec3
computeVertexNormals vArr tris =
  let (lo, hi) = bounds vArr
      fnContribs =
        [ (idx, fn)
        | (a, b, c) <- tris
        , let fn = vCross (vSub (vArr ! b) (vArr ! a)) (vSub (vArr ! c) (vArr ! a))
        , idx <- [a, b, c]
        ]
      acc = accumArray vAdd (0.0, 0.0, 0.0) (lo, hi) fnContribs
  in array (lo, hi)
       [ (i, let n = acc ! i in if vNorm n > 1e-12 then vUnit n else viewDir)
       | i <- [lo .. hi]
       ]

--------------------------------------------------------------------------------
-- 6. Color Palettes (1000051140.jpg: Rich Surface Hue + Coolwarm Tubes)
--------------------------------------------------------------------------------

-- Coolwarm diverging palette for the 3 Borromean boundary tubes:
-- deep cobalt blue (far) -> ice blue -> creamy white -> coral peach -> deep crimson (near)
coolWarmRgb :: Double -> (Double, Double, Double)
coolWarmRgb tRaw =
  let t = clamp01 tRaw
      c0 = (0.20, 0.36, 0.84)
      c1 = (0.63, 0.82, 0.96)
      c2 = (0.96, 0.95, 0.91)
      c3 = (0.91, 0.53, 0.40)
      c4 = (0.74, 0.09, 0.14)
  in if t < 0.25
       then lerpRgb c0 c1 (t / 0.25)
       else if t < 0.50
         then lerpRgb c1 c2 ((t - 0.25) / 0.25)
         else if t < 0.75
           then lerpRgb c2 c3 ((t - 0.50) / 0.25)
           else lerpRgb c3 c4 ((t - 0.75) / 0.25)

-- Rich Seifert surface palette matching 1000051140.jpg:
--   * Warm golden-apricot / honey-sand on warm lobes
--   * Luminous lemon-yellow / bright chartreuse in sunlit center
--   * Fresh emerald-lime green on cool/blue-adjacent slopes
--   * Deep mossy olive-bronze inside concave recessed bowls & saddles
seifertSurfaceRgb :: Double -> Double -> Pt3 -> Vec3 -> (Double, Double, Double)
seifertSurfaceRgb dMin dMax p vn =
  let depth  = vDot p viewDir
      depthN = clamp01 ((depth - dMin) / max 1e-6 (dMax - dMin))
      uProj  = vDot p camRight
      vProj  = vDot p camUpVec
      rNorm  = clamp01 (vNorm p / 1.75)

      -- Singularity-free C^infty hue field driven by 3D surface curvature (normal) + spatial depth:
      --   0.0 = warm honey-apricot/sand, 0.5 = luminous lemon-chartreuse, 1.0 = fresh emerald-lime green
      nCoolAxis = vUnit (vAdd (vScale 0.65 camRight) (vScale 0.76 camUpVec))
      nTilt     = 0.5 + 0.5 * vDot vn nCoolAxis
      posWave   = 0.5 + 0.42 * (uProj / 1.45) + 0.36 * (vProj / 1.45)
      rawHue    = 0.46 * nTilt + 0.38 * posWave + 0.16 * (1.0 - depthN)
      hueT      = clamp01 ((rawHue - 0.26) / 0.48)

      cWarmApricot = (0.96, 0.72, 0.36) -- warm golden-apricot / honey-sand
      cBrightLemon = (0.95, 0.96, 0.24) -- luminous lemon-chartreuse highlight
      cFreshGreen  = (0.24, 0.68, 0.22) -- vivid emerald-leaf green

      baseCol =
        if hueT < 0.48
          then lerpRgb cWarmApricot cBrightLemon (hueT / 0.48)
          else lerpRgb cBrightLemon cFreshGreen ((hueT - 0.48) / 0.52)

      -- Concavity & depth ambient-occlusion shading (deep mossy olive-bronze in bowls & saddles)
      facing    = abs (vDot vn viewDir)
      litFactor = clamp01 (0.46 * depthN + 0.34 * facing + 0.20 * rNorm)
      cShadow   = (0.24, 0.29, 0.10)
      shadeT    = clamp01 (0.16 + 0.90 * (litFactor ** 0.88))
  in lerpRgb cShadow baseCol shadeT

--------------------------------------------------------------------------------
-- 7. Iso-Contour Polyline Extraction on Seifert Surface (Pure Haskell)
--------------------------------------------------------------------------------

-- Extract connected iso-contour polylines of `scalar == lv` on the triangle mesh,
-- trimmed outside the boundary tubes and slightly lifted toward camera for clean HLR.
extractSurfaceIsoPolylines :: Array Int Pt3 -> [(Int, Int, Int)] -> UArray Int Double -> [Double] -> Double -> Double -> [[Pt3]]
extractSurfaceIsoPolylines vArr tris scalarArr levels rCut lift =
  let (_, hi) = bounds vArr
      nv = hi + 1
      ek a b = if a < b then a * nv + b else b * nv + a
      rCutSq = rCut * rCut

      extractLevel lv =
        let stepTri (ep, adj) (a, b, c) =
              let fa = scalarArr UA.! a - lv
                  fb = scalarArr UA.! b - lv
                  fc = scalarArr UA.! c - lv
              in if (fa > 0.0 && fb > 0.0 && fc > 0.0) || (fa <= 0.0 && fb <= 0.0 && fc <= 0.0)
                   then (ep, adj)
                   else
                     let checkEdge i j fi fj (ep', hits)
                           | (fi > 0.0 && fj <= 0.0) || (fi <= 0.0 && fj > 0.0) =
                               let k = ek i j
                                   ep'' = if IM.member k ep'
                                            then ep'
                                            else let denom = fi - fj
                                                     t = if abs denom < 1e-12 then 0.5 else fi / denom
                                                 in IM.insert k (vLerp t (vArr ! i) (vArr ! j)) ep'
                               in (ep'', k : hits)
                           | otherwise = (ep', hits)
                         (ep1, h1) = checkEdge a b fa fb (ep, [])
                         (ep2, h2) = checkEdge b c fb fc (ep1, h1)
                         (ep3, h3) = checkEdge c a fc fa (ep2, h2)
                     in case h3 of
                          [k0, k1] ->
                            let adj1 = IM.insertWith (++) k0 [k1] adj
                                adj2 = IM.insertWith (++) k1 [k0] adj1
                            in (ep3, adj2)
                          _ -> (ep3, adj)

            (edgePts, adjMap) = foldl' stepTri (IM.empty, IM.empty) tris
            endpoints = [ k | (k, nbs) <- IM.toList adjMap, length nbs == 1 ]
            allKeys = endpoints ++ IM.keys adjMap

            traceFrom start visited =
              let go cur vis acc =
                    let nbs = filter (\nb -> not (IS.member nb vis)) (IM.findWithDefault [] cur adjMap)
                    in case nbs of
                         (nxt : _) -> go nxt (IS.insert nxt vis) (nxt : acc)
                         [] ->
                           let chainRev = if length acc >= 3 && start `elem` IM.findWithDefault [] cur adjMap
                                            then start : acc
                                            else acc
                           in (reverse chainRev, vis)
              in go start (IS.insert start visited) [start]

            (_, rawChains) = foldl' (\(vis, acc) k ->
              if IS.member k vis
                then (vis, acc)
                else let (ch, vis') = traceFrom k vis
                     in (vis', if length ch >= 4 then ch : acc else acc)
              ) (IS.empty, []) allKeys

            -- Trim points inside boundary tube radius and lift slightly toward camera
            trimChain ks =
              let pts = [ edgePts IM.! k | k <- ks ]
                  splitOutside [] cur out = if length cur >= 3 then reverse cur : out else out
                  splitOutside (p : ps) cur out =
                    let (_, d2) = nearestOnBorromean p
                    in if d2 >= rCutSq
                         then splitOutside ps (vAdd p (vScale lift viewDir) : cur) out
                         else splitOutside ps [] (if length cur >= 3 then reverse cur : out else out)
              in splitOutside pts [] []
        in concatMap trimChain rawChains
  in concatMap extractLevel levels

--------------------------------------------------------------------------------
-- 8. High-Resolution Borromean Boundary Tubes + Matched Iso-Depth Rings
--------------------------------------------------------------------------------

buildRingTube :: Int -> Int -> Int -> Double -> ([Pt3], [[Int]])
buildRingTube k nu nv r =
  let nPlane = ringPlaneNormal k
      verts =
        [ let u = 2.0 * pi * fromIntegral iu / fromIntegral nu
              c = ringPoint k u
              tVec = ringTangent k u
              e1 = vUnit (vCross tVec nPlane)
              e2 = nPlane
              v = 2.0 * pi * fromIntegral iv / fromIntegral nv
              nOut = vAdd (vScale (cos v) e1) (vScale (sin v) e2)
          in vAdd c (vScale r nOut)
        | iu <- [0 .. nu - 1]
        , iv <- [0 .. nv - 1]
        ]
      idx iu iv = (iu `mod` nu) * nv + (iv `mod` nv)
      faces =
        [ tri
        | iu <- [0 .. nu - 1]
        , iv <- [0 .. nv - 1]
        , let a = idx iu iv
              b = idx (iu + 1) iv
              c = idx (iu + 1) (iv + 1)
              d = idx iu (iv + 1)
        , tri <- [[a, b, c], [a, c, d]]
        ]
  in (verts, faces)

extractTubeIsoSegments :: Int -> Int -> Double -> Double -> [Double] -> Int -> [(Pt3, Pt3)]
extractTubeIsoSegments nu nv r lift levels k =
  let nPlane = ringPlaneNormal k
      samplePt iu iv =
        let u = 2.0 * pi * fromIntegral (iu `mod` nu) / fromIntegral nu
            c = ringPoint k u
            tVec = ringTangent k u
            e1 = vUnit (vCross tVec nPlane)
            e2 = nPlane
            v = 2.0 * pi * fromIntegral (iv `mod` nv) / fromIntegral nv
            nOut = vAdd (vScale (cos v) e1) (vScale (sin v) e2)
            p = vAdd c (vScale r nOut)
            d = vDot p viewDir
        in (p, nOut, d)
      rows = [ [ samplePt iu iv | iv <- [0 .. nv] ] | iu <- [0 .. nu] ]
      quads =
        [ (a, b, c, d)
        | (row0, row1) <- zip rows (drop 1 rows)
        , ((a, d), (b, c)) <- zip (zip row0 (drop 1 row0)) (zip row1 (drop 1 row1))
        ]
      edgeHit (pa, na, da) (pb, nb, db) lv =
        let fa = da - lv
            fb = db - lv
        in if (fa > 0.0 && fb <= 0.0) || (fa <= 0.0 && fb > 0.0)
             then let denom = fa - fb
                      t = if abs denom < 1e-12 then 0.5 else fa / denom
                      p = vLerp t pa pb
                      n = vUnit (vLerp t na nb)
                  in [vAdd p (vScale lift n)]
             else []
      triSegs x y z lv =
        case edgeHit x y lv ++ edgeHit y z lv ++ edgeHit z x lv of
          [q0, q1] -> [(q0, q1)]
          _        -> []
  in [ seg
     | lv <- levels
     , (a, b, c, d) <- quads
     , seg <- triSegs a b c lv ++ triSegs a c d lv
     ]

--------------------------------------------------------------------------------
-- 9. Scene Assembly & Rendering in MathDraw.Plain
--------------------------------------------------------------------------------

buildScene :: Draw Box2D
buildScene = do
  -- 1. Compute exact Borromean Seifert surface purely in Haskell
  let (sinA, cosA) = computeHarmonicGrid
      rawMesh = extractOpenSeifert sinA cosA
      (vArr, tris) = orientAndSmoothSeifert sinA rawMesh
      (lo, hi) = bounds vArr
      vnArr = computeVertexNormals vArr tris

      -- Depth range across the Seifert surface
      depths = [ vDot (vArr ! i) viewDir | i <- [lo .. hi] ]
      dMinSurf = minimum depths
      dMaxSurf = maximum depths
      depthArr = UA.listArray (lo, hi) depths :: UArray Int Double
      radArr   = UA.listArray (lo, hi) [ vNorm (vArr ! i) | i <- [lo .. hi] ] :: UArray Int Double
      symXY    = UA.listArray (lo, hi) [ let (x, y, _) = vArr ! i in x - y | i <- [lo .. hi] ] :: UArray Int Double
      symYZ    = UA.listArray (lo, hi) [ let (_, y, z) = vArr ! i in y - z | i <- [lo .. hi] ] :: UArray Int Double
      symZX    = UA.listArray (lo, hi) [ let (x, _, z) = vArr ! i in z - x | i <- [lo .. hi] ] :: UArray Int Double

      -- Per-vertex rich Seifert surface colors (expanded to 3*T face corners)
      vColArr = array (lo, hi) [ (i, seifertSurfaceRgb dMinSurf dMaxSurf (vArr ! i) (vnArr ! i)) | i <- [lo .. hi] ]
      surfVertsList = [ vArr ! i | i <- [lo .. hi] ]
      surfFacesList = [ [a, b, c] | (a, b, c) <- tris ]
      surfCornerCols = [ vColArr ! idx | (a, b, c) <- tris, idx <- [a, b, c] ]

  surfRaw <- meshPolyhedron surfVertsList surfFacesList
  surfMesh <- meshSetVertexColors surfCornerCols surfRaw
  let surfMat = defaultMaterial
        { matBaseColor      = rgb 1.0 1.0 1.0
        , matBackColor      = Nothing
        , matSpecular       = 0.16
        , matShininess      = 18.0
        , matCreaseAngleDeg = 180.0
        , matShading        = Gouraud
        }
      surfSil = silSolid (strokeSolid (rgba 0.14 0.16 0.10 0.72) 0.38)

  -- 2. Shared iso-depth levels (24 levels across Seifert surface + cap levels on tubes)
  let nDepth = 24 :: Int
      depthLevels =
        [ (dMinSurf + 0.06) + ((dMaxSurf - 0.06) - (dMinSurf + 0.06))
            * (fromIntegral i / fromIntegral (nDepth - 1))
        | i <- [0 .. nDepth - 1]
        ]
      rLevels = [ 0.32 + 1.20 * (fromIntegral i / 6.0) | i <- [0 .. 6 :: Int] ]
      rCut = tubeRadius * 1.02

      depthCurves = extractSurfaceIsoPolylines vArr tris depthArr depthLevels rCut 0.0038
      radCurves   = extractSurfaceIsoPolylines vArr tris radArr rLevels rCut 0.0042
      symCurves   = concatMap (\sArr -> extractSurfaceIsoPolylines vArr tris sArr [0.0] rCut 0.0042)
                              [symXY, symYZ, symZX]

      depthCurveStroke = strokeSolid (rgba 0.11 0.13 0.09 0.88) 0.40
      uvCurveStroke    = strokeSolid (rgba 0.13 0.15 0.10 0.62) 0.28
      depthNodes = map (poly3d depthCurveStroke Nothing) depthCurves
      uvNodes    = map (poly3d uvCurveStroke Nothing) (radCurves ++ symCurves)

  -- 3. Three high-resolution Borromean boundary tubes + coolwarm depth colormap + iso-depth rings
  let nuTube = 192
      nvTube = 28
      dMinTube = dMinSurf - tubeRadius
      dMaxTube = dMaxSurf + tubeRadius
      dSpanTube = max 1e-6 (dMaxTube - dMinTube)
      tubeLevels = (dMinTube + 0.05) : depthLevels ++ [dMaxTube - 0.05]
      tubeMat = defaultMaterial
        { matBaseColor      = rgb 1.0 1.0 1.0
        , matBackColor      = Nothing
        , matSpecular       = 0.22
        , matShininess      = 24.0
        , matCreaseAngleDeg = 180.0
        , matShading        = Gouraud
        }
      tubeSil = silSolid (strokeSolid (rgb 0.10 0.10 0.12) 0.65)
      tubeIsoStroke = strokeSolid (rgba 0.10 0.10 0.12 0.84) 0.34

  tubeNodes <- mapM (\k -> do
    let (vs, fs) = buildRingTube k nuTube nvTube tubeRadius
        vColArrT = listArray (0, length vs - 1)
                     [ coolWarmRgb ((vDot p viewDir - dMinTube) / dSpanTube) | p <- vs ]
        cornerCols = [ vColArrT ! idx | tri <- fs, idx <- tri ]
        segs = extractTubeIsoSegments nuTube nvTube tubeRadius 0.0022 tubeLevels k
    mRaw <- meshPolyhedron vs fs
    mCol <- meshSetVertexColors cornerCols mRaw
    let isoNodes = map (\(p0, p1) -> seg3d tubeIsoStroke Nothing p0 p1) segs
    pure (mconcat (meshNode mCol tubeMat tubeSil : isoNodes))
    ) [0, 1, 2]

  -- 4. Camera, directional studio lighting & pure white background
  let cam = defaultCamera
        { camEye    = camEyePos
        , camTarget = (0.0, 0.0, 0.0)
        , camFovDeg = 31.5
        }
      lit = LightingSpec (0.45, 0.72, 0.52) 0.36 0.64
      ren = defaultRender { bgColor = Just (rgb 1.0 1.0 1.0) }
      vw  = defaultView { viewCamera = cam, viewLighting = lit, viewRender = ren }
      scene = foldl' mappend mempty
        ( [meshNode surfMesh surfMat surfSil]
          ++ tubeNodes
          ++ depthNodes
          ++ uvNodes
        )
  renderScene vw (Viewport 420.0 420.0) scene
