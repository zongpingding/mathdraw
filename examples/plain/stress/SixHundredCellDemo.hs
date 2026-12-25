-- SixHundredCellDemo.hs
-- Self-contained pure Haskell2010 MathDraw.Plain showcase:
--   * Exact 4D regular 600-cell (hexacosichoron: 120 vertices, 720 edges on S^3)
--     in vertex-first Schlegel / central perspective projection from (0,0,0,d4)
--     (removing the north-pole vertex -> 119 vertices, 708 tapered struts,
--     outermost shell = regular icosahedron).
--   * Studio metallic reflection-vector (MatCap) shading baked into per-vertex
--     colors + Gouraud interpolation:
--       - Cool chrome-steel struts with crisp specular highlight streaks &
--         deep gunmetal reflection bands
--       - Polished 24k gold vertex spheres with warm bronze-to-lemon-gold sheen
--
-- Compile & run:
--   cabal exec -- ghc -O2 -Wall -Werror -package mathdraw \
--       SixHundredCellDemo.hs -o six_hundred_cell
--   ./six_hundred_cell [output.pdf]
module SixHundredCellDemo (buildScene) where

import Data.List (foldl')
import MathDraw.Plain

--------------------------------------------------------------------------------
-- 1. 4D Algebra & Exact 600-Cell Construction (120 Vertices, 720 Edges)
--------------------------------------------------------------------------------

type Pt4 = (Double, Double, Double, Double)

phi :: Double
phi = 0.5 * (1.0 + sqrt 5.0)

dot4 :: Pt4 -> Pt4 -> Double
dot4 (a1, b1, c1, d1) (a2, b2, c2, d2) =
  a1 * a2 + b1 * b2 + c1 * c2 + d1 * d2

-- 12 even permutations of (a, b, c, d)
evenPerms4 :: (a, a, a, a) -> [(a, a, a, a)]
evenPerms4 (a, b, c, d) =
  [ (a, b, c, d), (a, c, d, b), (a, d, b, c)
  , (b, a, d, c), (b, c, a, d), (b, d, c, a)
  , (c, a, b, d), (c, b, d, a), (c, d, a, b)
  , (d, a, c, b), (d, b, a, c), (d, c, b, a)
  ]

-- Exact 120 vertices of the unit 600-cell on S^3
vertices600Cell :: [Pt4]
vertices600Cell =
  let -- 8 axis vertices
      axes =
        [ ( s, 0, 0, 0) | s <- [-1.0, 1.0] ] ++
        [ ( 0, s, 0, 0) | s <- [-1.0, 1.0] ] ++
        [ ( 0, 0, s, 0) | s <- [-1.0, 1.0] ] ++
        [ ( 0, 0, 0, s) | s <- [-1.0, 1.0] ]
      -- 16 half-integer vertices
      halves =
        [ (a, b, c, d)
        | a <- [-0.5, 0.5], b <- [-0.5, 0.5]
        , c <- [-0.5, 0.5], d <- [-0.5, 0.5]
        ]
      -- 96 even-permutation golden vertices
      p1 = 0.5 * phi
      p2 = 0.5
      p3 = 0.5 / phi
      golden =
        [ perm
        | s1 <- [-1.0, 1.0], s2 <- [-1.0, 1.0], s3 <- [-1.0, 1.0]
        , perm <- evenPerms4 (s1 * p1, s2 * p2, s3 * p3, 0.0)
        ]
  in axes ++ halves ++ golden

-- Vertex-first central projection from (0,0,0,d4) with north pole (0,0,0,1) omitted
projD4 :: Double
projD4 = 1.06

project4to3 :: Pt4 -> (Pt3, Double)
project4to3 (x, y, z, w) =
  let scale = 1.0 / (projD4 - w)
  in ((x * scale, y * scale, z * scale), scale)

--------------------------------------------------------------------------------
-- 2. Camera & Studio Metallic Environment Shading (Chrome Steel + 24k Gold)
--------------------------------------------------------------------------------

camEyePos :: Pt3
camEyePos = (4.10, -8.90, 2.75)

clamp01 :: Double -> Double
clamp01 x
  | x < 0.0   = 0.0
  | x > 1.0   = 1.0
  | otherwise = x

lerpRgb :: (Double, Double, Double) -> (Double, Double, Double) -> Double -> (Double, Double, Double)
lerpRgb (r0, g0, b0) (r1, g1, b1) t =
  (r0 + (r1 - r0) * t, g0 + (g1 - g0) * t, b0 + (b1 - b0) * t)

-- Reflection vector R = 2(N.V)N - V at surface point p with outward unit normal n
reflectDir :: Pt3 -> Vec3 -> Vec3
reflectDir p n =
  let v = vUnit (vSub camEyePos p)
      ndv = vDot n v
  in vUnit (vSub (vScale (2.0 * ndv) n) v)

-- High-contrast studio chrome-steel reflection map (matching 1000051134.jpg's
-- razor-sharp white highlight streaks, cool silver-lavender midtones & gunmetal bands)
chromeSteelRgb :: Pt3 -> Vec3 -> (Double, Double, Double)
chromeSteelRgb p n =
  let r = reflectDir p n
      v = vUnit (vSub camEyePos p)
      -- Primary overhead-front studio softbox + secondary fill strip
      lKey  = vUnit (0.48, -0.58, 0.66)
      lFill = vUnit (-0.65, -0.35, -0.67)
      lRim  = vUnit (0.20,  0.80,  0.56)

      kDot = max 0.0 (vDot r lKey)
      fDot = max 0.0 (vDot r lFill)
      rDot = max 0.0 (vDot r lRim)

      -- Studio horizon band contrast (classic chrome light-dark-light banding)
      (_, _, rz) = r
      band = 0.5 + 0.5 * sin (3.2 * rz + 0.45)

      -- Base cool steel-lavender metallic tone with dark gunmetal troughs
      cGunmetal = (0.09, 0.09, 0.13)
      cSteelMid = (0.56, 0.57, 0.65)
      cBright   = (0.98, 0.99, 1.00)

      envBase = lerpRgb cGunmetal cSteelMid (clamp01 (0.22 + 0.68 * band + 0.25 * fDot))
      -- Sharp primary chrome streak + crisp secondary rim sheen
      spec1 = kDot ** 7.0
      spec2 = 0.55 * (rDot ** 5.0)
      spec3 = 0.28 * (fDot ** 4.0)
      -- Subtle Fresnel edge darkening/brightening for metallic depth
      fresnel = (1.0 - max 0.0 (vDot n v)) ** 2.2
      col1 = lerpRgb envBase cBright (clamp01 (0.92 * spec1 + spec2 + spec3))
      -- Gentle depth darkening for inner nested 4D shells so outer icosahedron pops
      rad = vNorm p
      depthAtten = clamp01 (0.72 + 0.30 * (rad / 2.35))
      (cr, cg, cb) = lerpRgb col1 (0.20, 0.20, 0.25) (0.22 * fresnel)
  in (clamp01 (cr * depthAtten), clamp01 (cg * depthAtten), clamp01 (cb * depthAtten))

-- Polished 24k gold sphere reflection map (deep bronze shadow -> rich gold -> bright lemon-white)
polishedGoldRgb :: Pt3 -> Vec3 -> (Double, Double, Double)
polishedGoldRgb p n =
  let r = reflectDir p n
      v = vUnit (vSub camEyePos p)
      lKey  = vUnit (0.45, -0.55, 0.70)
      lFill = vUnit (-0.60, -0.45, -0.66)

      ndL   = max 0.0 (vDot n lKey)
      kSpec = max 0.0 (vDot r lKey)
      fSpec = max 0.0 (vDot r lFill)
      fres  = (1.0 - max 0.0 (vDot n v)) ** 2.0

      cBronze   = (0.28, 0.19, 0.01)
      cRichGold = (0.88, 0.70, 0.06)
      cHotGold  = (1.00, 0.98, 0.62)

      base = lerpRgb cBronze cRichGold (clamp01 (0.18 + 0.82 * (ndL ** 0.75) + 0.28 * fSpec))
      withSpec = lerpRgb base cHotGold (clamp01 (0.95 * (kSpec ** 9.0) + 0.30 * (kSpec ** 3.0)))
      -- Darken grazing rim slightly like real metallic gold in a white studio
  in lerpRgb withSpec (0.22, 0.15, 0.01) (0.38 * fres)

--------------------------------------------------------------------------------
-- 3. Mesh Builders: Batched Tapered Chrome Struts & Polished Gold Spheres
--------------------------------------------------------------------------------

-- Chunked accumulator so vertex indices stay strictly 0..N-1 in O(N) time
data ChunkAcc = ChunkAcc ![[Pt3]] ![[(Double, Double, Double)]] ![[[Int]]] !Int

emptyChunk :: ChunkAcc
emptyChunk = ChunkAcc [] [] [] 0

addChunk :: [Pt3] -> [(Double, Double, Double)] -> [[Int]] -> ChunkAcc -> ChunkAcc
addChunk vs cs fs (ChunkAcc vss css fss n) =
  ChunkAcc (vs : vss) (cs : css) (fs : fss) (n + length vs)

-- Compact balanced binary tree for O(log N) vertex-color lookup (zero extra deps)
data IdxTree a = Leaf a | Node Int (IdxTree a) (IdxTree a)

buildTree :: [a] -> IdxTree a
buildTree xs = go (length xs) xs
  where
    go _ [x] = Leaf x
    go n ys  =
      let mid = n `div` 2
          (ls, rs) = splitAt mid ys
      in Node mid (go mid ls) (go (n - mid) rs)

lookupTree :: IdxTree a -> Int -> a
lookupTree (Leaf x) _ = x
lookupTree (Node mid l r) i
  | i < mid   = lookupTree l i
  | otherwise = lookupTree r (i - mid)

finalizeChunks :: ChunkAcc -> Draw Mesh3D
finalizeChunks (ChunkAcc vss css fss _) = do
  let verts = concat (reverse vss)
      cols  = concat (reverse css)
      faces = concat (reverse fss)
      colTree = buildTree cols
      cornerCols = [ lookupTree colTree i | tri <- faces, i <- tri ]
  mRaw <- meshPolyhedron verts faces
  meshSetVertexColors cornerCols mRaw

--------------------------------------------------------------------------------
-- 4. Scene Assembly & Rendering
--------------------------------------------------------------------------------

-- Choose an orthonormal frame (e1, e2) perpendicular to unit vector d
orthoFrame :: Vec3 -> (Vec3, Vec3)
orthoFrame d@(_, _, dz) =
  let ref = if abs dz < 0.85 then (0.0, 0.0, 1.0) else (1.0, 0.0, 0.0)
      e1 = vUnit (vCross d ref)
      e2 = vUnit (vCross d e1)
  in (e1, e2)

addStrutChunk :: Int -> Pt3 -> Double -> Double -> Pt3 -> Double -> Double -> ChunkAcc -> ChunkAcc
addStrutChunk nSegs p0 rRod0 rSph0 p1 rRod1 rSph1 acc@(ChunkAcc _ _ _ baseIdx) =
  let diff = vSub p1 p0
      len  = vNorm diff
  in if len <= 1e-6
       then acc
       else
         let d = vScale (1.0 / len) diff
             trim0 = min (0.42 * len) (1.03 * rSph0)
             trim1 = min (0.42 * len) (1.03 * rSph1)
             q0 = vAdd p0 (vScale trim0 d)
             q1 = vAdd p1 (vScale (-trim1) d)
             (e1, e2) = orthoFrame d
             ringPts q r =
               [ let a = 2.0 * pi * fromIntegral i / fromIntegral nSegs
                     nOut = vAdd (vScale (cos a) e1) (vScale (sin a) e2)
                     pos  = vAdd q (vScale r nOut)
                 in (pos, chromeSteelRgb pos nOut)
               | i <- [0 .. nSegs - 1]
               ]
             r0Pts = ringPts q0 rRod0
             r1Pts = ringPts q1 rRod1
             newVerts = map fst r0Pts ++ map fst r1Pts
             newCols  = map snd r0Pts ++ map snd r1Pts
             newFaces =
               [ tri
               | i <- [0 .. nSegs - 1]
               , let iNext = (i + 1) `mod` nSegs
                     a = baseIdx + i
                     b = baseIdx + iNext
                     c = baseIdx + nSegs + iNext
                     e = baseIdx + nSegs + i
               , tri <- [[a, b, c], [a, c, e]]
               ]
         in addChunk newVerts newCols newFaces acc

addSphereChunk :: Int -> Int -> Pt3 -> Double -> ChunkAcc -> ChunkAcc
addSphereChunk nu nv c r acc@(ChunkAcc _ _ _ baseIdx) =
  let northPt  = vAdd c (0.0, 0.0, r)
      southPt  = vAdd c (0.0, 0.0, -r)
      northCol = polishedGoldRgb northPt (0.0, 0.0, 1.0)
      southCol = polishedGoldRgb southPt (0.0, 0.0, -1.0)
      ringVerts =
        [ let theta = pi * fromIntegral iv / fromIntegral nv
              st = sin theta
              ct = cos theta
              phiA = 2.0 * pi * fromIntegral iu / fromIntegral nu
              nOut = (st * cos phiA, st * sin phiA, ct)
              pos  = vAdd c (vScale r nOut)
          in (pos, polishedGoldRgb pos nOut)
        | iv <- [1 .. nv - 1]
        , iu <- [0 .. nu - 1]
        ]
      nRings = nv - 1
      iNorth = baseIdx
      iSouth = baseIdx + 1 + nRings * nu
      ringIdx ir iu = baseIdx + 1 + ir * nu + (iu `mod` nu)

      topCaps = [ [iNorth, ringIdx 0 iu, ringIdx 0 (iu + 1)] | iu <- [0 .. nu - 1] ]
      botCaps = [ [iSouth, ringIdx (nRings - 1) (iu + 1), ringIdx (nRings - 1) iu] | iu <- [0 .. nu - 1] ]
      midQuads =
        [ tri
        | ir <- [0 .. nRings - 2]
        , iu <- [0 .. nu - 1]
        , let a = ringIdx ir iu
              b = ringIdx (ir + 1) iu
              d = ringIdx (ir + 1) (iu + 1)
              e = ringIdx ir (iu + 1)
        , tri <- [[a, b, d], [a, d, e]]
        ]
      newVerts = northPt : map fst ringVerts ++ [southPt]
      newCols  = northCol : map snd ringVerts ++ [southCol]
      newFaces = topCaps ++ midQuads ++ botCaps
  in addChunk newVerts newCols newFaces acc

buildScene :: Draw Box2D
buildScene = do
  -- 1. Filter out north pole (0,0,0,1) -> 119 vertices in vertex-first Schlegel projection
  let verts4 = filter (\(_, _, _, w) -> w < 0.999) vertices600Cell
      indexed4 = zip ([0 ..] :: [Int]) verts4
      projList = map (\(i, v) -> (i, v, project4to3 v)) indexed4
      -- Edge condition in 600-cell: dot4 u v == phi/2 (~0.809017)
      edgeDotTarget = 0.5 * phi
      edges =
        [ (p0, s0, p1, s1)
        | (i, u, (p0, s0)) <- projList
        , (j, v, (p1, s1)) <- projList
        , j > i
        , abs (dot4 u v - edgeDotTarget) < 1e-3
        ]

      -- Perspective-scaled radii matching 1000051134.jpg proportions
      rodRadius s = 0.0138 * s
      ballRadius s = 0.0315 * s

      -- 2. Batch all 708 tapered chrome struts into 1 single Mesh3D
      strutChunks = foldl' (\acc (p0, s0, p1, s1) ->
        let nSegs = if max s0 s1 > 2.2 then 14 else 8
        in addStrutChunk nSegs p0 (rodRadius s0) (ballRadius s0) p1 (rodRadius s1) (ballRadius s1) acc
        ) emptyChunk edges

      -- 3. Batch all 119 polished gold vertex spheres into 1 single Mesh3D
      sphereChunks = foldl' (\acc (_, _, (p, s)) ->
        let (nu, nv) = if s > 2.2 then (20, 14) else (10, 7)
        in addSphereChunk nu nv p (ballRadius s) acc
        ) emptyChunk projList

  rodsMesh    <- finalizeChunks strutChunks
  spheresMesh <- finalizeChunks sphereChunks

  -- High ambient + subtle specular so our reflection-vector metallic MatCap colors
  -- shine through with crisp highlights and deep gunmetal/bronze reflections.
  let chromeMat = defaultMaterial
        { matBaseColor      = rgb 1.0 1.0 1.0
        , matBackColor      = Nothing
        , matSpecular       = 0.30
        , matShininess      = 36.0
        , matCreaseAngleDeg = 180.0
        , matShading        = Gouraud
        }
      goldMat = defaultMaterial
        { matBaseColor      = rgb 1.0 1.0 1.0
        , matBackColor      = Nothing
        , matSpecular       = 0.35
        , matShininess      = 42.0
        , matCreaseAngleDeg = 180.0
        , matShading        = Gouraud
        }
      cam = defaultCamera
        { camEye    = camEyePos
        , camTarget = (0.0, 0.0, 0.0)
        , camFovDeg = 28.0
        }
      lit = LightingSpec (0.48, -0.58, 0.66) 0.86 0.14
      ren = defaultRender { bgColor = Just (rgb 1.0 1.0 1.0) }
      vw  = defaultView { viewCamera = cam, viewLighting = lit, viewRender = ren }
      scene = mconcat
        [ meshNode rodsMesh    chromeMat noSilhouette
        , meshNode spheresMesh goldMat   noSilhouette
        ]

  renderScene vw (Viewport 440.0 440.0) scene
