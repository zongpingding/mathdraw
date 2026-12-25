-- GothicRoseWindowDemo.hs
-- Self-contained pure Haskell2010 MathDraw.Plain showcase:
--   * 12-fold Gothic Rayonnant Rose Window inside a square architectural frame,
--     split cleanly along the vertical centerline (x = 0):
--       - Left half (x <= 0): 3D sculpted cream-limestone Gothic tracery with
--         3-tier chamfered stone moldings (primary mullions/frame, secondary
--         arches/medallions, tertiary cusps/foils) + subtle compass construction
--         circles.
--       - Right half (x >= 0): Pixel-aligned 2D classical architectural drafting
--         plate sharing the exact same orthographic coordinates:
--           * Top-right quadrant: Pure compass-and-straightedge geometric skeleton
--             with center '+' crosshairs & tangential construction lines.
--           * Bottom-right quadrant: Full multi-weight architectural ink tracery
--             with double-line molded rib profiles and complete foil detailing.
--
-- Compile & run:
--   cabal exec -- ghc -O2 -Wall -Werror -package mathdraw \
--       GothicRoseWindowDemo.hs -o gothic_rose_window
--   ./gothic_rose_window [output.pdf]
module GothicRoseWindowDemo (buildScene) where

import Data.List (foldl')
import MathDraw.Plain

--------------------------------------------------------------------------------
-- 1. Viewport, Orthographic Camera & Exact 2D-3D Coordinate Bridge
--------------------------------------------------------------------------------

vpSize :: Double
vpSize = 460.0

orthoHalf :: Double
orthoHalf = 1.055

-- World (x, z) in [-orthoHalf, orthoHalf]^2 -> Overlay 2D (px, py) in [0, vpSize]^2
toOverlay2D :: Pt2 -> Pt2
toOverlay2D (x, z) =
  let half = 0.5 * vpSize
      s    = half / orthoHalf
  in (half + x * s, half + z * s)

-- Rotate 2D point by angle rad
rot2 :: Double -> Pt2 -> Pt2
rot2 a (x, y) = (x * cos a - y * sin a, x * sin a + y * cos a)

add2 :: Pt2 -> Pt2 -> Pt2
add2 (x0, y0) (x1, y1) = (x0 + x1, y0 + y1)

sub2 :: Pt2 -> Pt2 -> Pt2
sub2 (x0, y0) (x1, y1) = (x0 - x1, y0 - y1)

scale2 :: Double -> Pt2 -> Pt2
scale2 k (x, y) = (k * x, k * y)

norm2 :: Pt2 -> Double
norm2 (x, y) = sqrt (x * x + y * y)

unit2 :: Pt2 -> Pt2
unit2 p = let n = norm2 p in if n > 1e-12 then scale2 (1.0 / n) p else (1.0, 0.0)

--------------------------------------------------------------------------------
-- 2. Gothic Tracery Primitive Curves (Arcs, Foils, Pointed Arches, Polygons)
--------------------------------------------------------------------------------

data RibTier = TierPrimary | TierSecondary | TierTertiary deriving (Show, Eq)

-- A 2D architectural rib curve (open or closed) with its stone molding tier
data RibCurve = RibCurve
  { rcTier   :: !RibTier
  , rcClosed :: !Bool
  , rcPts    :: ![Pt2]
  }

arcPts :: Pt2 -> Double -> Double -> Double -> Int -> [Pt2]
arcPts (cx, cy) r a0 a1 n =
  [ let t = fromIntegral i / fromIntegral n
        a = a0 + (a1 - a0) * t
    in (cx + r * cos a, cy + r * sin a)
  | i <- [0 .. n]
  ]

circlePts :: Pt2 -> Double -> Int -> [Pt2]
circlePts (cx, cy) r n =
  [ let a = 2.0 * pi * fromIntegral i / fromIntegral n
    in (cx + r * cos a, cy + r * sin a)
  | i <- [0 .. n - 1]
  ]

-- Regular k-lobed Gothic foil (trefoil k=3, quatrefoil k=4) inscribed in circle (c, rOuter).
-- Each lobe is a circular arc meeting its neighbors in crisp inward Gothic cusps.
foilLoop :: Int -> Pt2 -> Double -> Double -> Int -> [Pt2]
foilLoop k center rOuter phase segsPerLobe =
  let kf = fromIntegral k
      sinHalf = sin (pi / kf)
      -- Exact tangent-lobe radius: d_lobe + r_lobe = rOuter, r_lobe = d_lobe * sin(pi/k)
      -- Slight 1.08 cusp overlap creates authentic crisp Gothic cusp points!
      dLobe = rOuter / (1.0 + sinHalf)
      rLobe = dLobe * sinHalf * 1.08
      halfSpan = pi / 2.0 + pi / kf - 0.14
  in concat
       [ let baseA = phase + 2.0 * pi * fromIntegral j / kf
             lobeC = add2 center (dLobe * cos baseA, dLobe * sin baseA)
             pts   = arcPts lobeC rLobe (baseA - halfSpan) (baseA + halfSpan) segsPerLobe
         in init pts
       | j <- [0 .. k - 1]
       ]

-- Exact C1-tangent Gothic pointed lancet arch in local bay coordinates (u along bay, v across):
-- Starts tangent to the radial mullions v = +/- u * tan(halfAng) at u = uSpring,
-- and meets in a crisp Gothic point at (uApex, 0).
pointedLancetArc :: Double -> Double -> Double -> Int -> ([Pt2], [Pt2])
pointedLancetArc halfAng uSpring uApex n =
  let vs = uSpring * tan halfAng
      du = uApex - uSpring
      sa = sin halfAng
      ca = cos halfAng
      -- Center of upper arc along inward normal (sa, -ca) from (uSpring, vs)
      sRad = (du * du + vs * vs) / (2.0 * (du * sa + vs * ca))
      cu = uSpring + sRad * sa
      cv = vs - sRad * ca
      aStart = atan2 (vs - cv) (uSpring - cu)
      aEnd   = atan2 (0.0 - cv) (uApex - cu)
      upper  = arcPts (cu, cv) sRad aStart aEnd n
      lower  = map (\(u, v) -> (u, -v)) (reverse upper)
  in (upper, lower)

-- Outer Gothic heart/trilobe medallion frame centered at bay angle 0, between uBase and rOut:
-- Pointed arch base pointing inward at (uBase, 0), flowing smoothly into two symmetric
-- upper circular lobes nestled against the outer rose ring!
outerHeartMedallion :: Double -> Double -> Double -> [Pt2]
outerHeartMedallion uBase uLobe rLobe =
  let lobeOffset = rLobe * 0.76
      cTop = (uLobe,  lobeOffset)
      cBot = (uLobe, -lobeOffset)
      -- True Gothic heart profile: pointed inward tip -> two full outer lobes -> crisp outer heart cleft
      cleftPt = (uLobe + rLobe * 0.56, 0.0)
      topArc = arcPts cTop rLobe (-0.52) (pi * 0.84) 16
      botArc = arcPts cBot rLobe (-pi * 0.84) 0.52 16
  in [(uBase, 0.0)] ++ reverse topArc ++ [cleftPt] ++ reverse botArc

--------------------------------------------------------------------------------
-- 3. Complete 12-Fold Gothic Rose Window Geometry (Shared by 3D Left & 2D Right)
--------------------------------------------------------------------------------

rFrameOut :: Double
rFrameOut = 0.992

rFrameIn :: Double
rFrameIn = 0.945

rRoseOut :: Double
rRoseOut = 0.945


rHub :: Double
rHub = 0.128

-- Corner rosette exact tangency to square edge rFrameIn and rose circle rRoseOut
rCorner :: Double
rCorner = rRoseOut * (3.0 - 2.0 * sqrt 2.0)

dCorner :: Double
dCorner = rFrameIn - rCorner

-- Build all structural ribs (used for 3D left half AND detailed bottom-right 2D ink)
allTraceryRibs :: [RibCurve]
allTraceryRibs =
  let -- 1. Outer square frame (double molded border)
      sqLoop r = [(-r, -r), (r, -r), (r, r), (-r, r)]
      frameRibs =
        [ RibCurve TierPrimary   True (sqLoop rFrameOut)
        , RibCurve TierSecondary True (sqLoop rFrameIn)
        ]

      -- 2. Main concentric rose rings + central quatrefoil oculus
      ringRibs =
        [ RibCurve TierPrimary   True (circlePts (0, 0) rRoseOut 144)
        , RibCurve TierSecondary True (circlePts (0, 0) (rRoseOut - 0.022) 144)
        , RibCurve TierPrimary   True (circlePts (0, 0) rHub 48)
        , RibCurve TierSecondary True (foilLoop 4 (0, 0) (rHub - 0.016) (pi / 4.0) 12)
        ]

      -- 3. Twelve 30-degree radial bays (centerlines at 15, 45, ..., 345 deg)
      bayStep = pi / 6.0
      halfBay = pi / 12.0
      bayRibs = concat
        [ let theta = halfBay + fromIntegral k * bayStep
              phiRay = fromIntegral k * bayStep
              rotBay = map (rot2 theta)
              rotRay = map (rot2 phiRay)

              -- Primary radial mullion along phiRay from central hub to lancet springing
              mullion = RibCurve TierPrimary False
                (rotRay [(rHub, 0.0), (0.475 / cos halfBay, 0.0)])

              -- Primary pointed lancet arch (uSpring=0.475 -> uApex=0.722)
              (archU, archL) = pointedLancetArc halfBay 0.475 0.722 14
              lancetArch = RibCurve TierPrimary False (rotBay (archU ++ tail archL))

              -- Inner nested twin sub-lancet & lower trefoil head inside each bay
              subMullion = RibCurve TierTertiary False (rotBay [(rHub + 0.01, 0.0), (0.375, 0.0)])
              (subU, subL) = pointedLancetArc (halfBay * 0.72) 0.28 0.415 10
              subArch = RibCurve TierTertiary False (rotBay (subU ++ tail subL))

              -- Upper bay circular medallion + delicate 4-lobed quatrefoil inside it
              medCenter = rot2 theta (0.538, 0.0)
              medRing = RibCurve TierSecondary True (circlePts medCenter 0.096 32)
              medFoil = RibCurve TierTertiary  True (foilLoop 4 medCenter 0.086 theta 9)

              -- Lower bay trefoil rosette
              lowCenter = rot2 theta (0.345, 0.0)
              lowFoil = RibCurve TierTertiary True (foilLoop 3 lowCenter 0.056 theta 8)

              -- Inter-petal trefoil nestled between adjacent lancet tips along phiRay
              interCenter = rot2 phiRay (0.706, 0.0)
              interRing = RibCurve TierSecondary True (circlePts interCenter 0.067 28)
              interFoil = RibCurve TierTertiary  True (foilLoop 3 interCenter 0.058 (phiRay + pi) 8)

              -- Outer heart / trilobed medallion along theta between r=0.73 and r=0.92
              heartFrame = RibCurve TierSecondary True (rotBay (outerHeartMedallion 0.725 0.848 0.072))
              outerFoilCenter = rot2 theta (0.838, 0.0)
              outerFoil = RibCurve TierTertiary True (foilLoop 3 outerFoilCenter 0.072 (theta + pi) 9)

              -- Small trilobe eyelet tucked between outer heart medallions along phiRay
              eyeCenter = rot2 phiRay (0.852, 0.0)
              eyeRing = RibCurve TierSecondary True (circlePts eyeCenter 0.052 28)
              eyeFoil = RibCurve TierTertiary True (foilLoop 3 eyeCenter 0.044 phiRay 8)
          in [ mullion, lancetArch, subMullion, subArch
             , medRing, medFoil, lowFoil
             , interRing, interFoil
             , heartFrame, outerFoil, eyeRing, eyeFoil
             ]
        | k <- [0 .. 11 :: Int]
        ]

      -- 4. Four corner spandrels (exact tangent corner rosette + flanking trefoils)
      cornerRibs = concat
        [ let cPt = (sx * dCorner, sz * dCorner)
              angDiag = atan2 sz sx
              cOuter = RibCurve TierPrimary   True (circlePts cPt rCorner 48)
              cFoil  = RibCurve TierSecondary True (foilLoop 4 cPt (rCorner - 0.015) angDiag 10)
              -- Flanking spandrel trefoils tucked symmetrically along both square edges
              f1 = (sx * 0.545, sz * 0.864)
              f2 = (sx * 0.864, sz * 0.545)
              rFlank = 0.076
              flank1Ring = RibCurve TierSecondary True (circlePts f1 rFlank 32)
              flank1Foil = RibCurve TierTertiary  True (foilLoop 3 f1 (rFlank - 0.010) (atan2 (-sz) sx) 8)
              flank2Ring = RibCurve TierSecondary True (circlePts f2 rFlank 32)
              flank2Foil = RibCurve TierTertiary  True (foilLoop 3 f2 (rFlank - 0.010) (atan2 sz (-sx)) 8)
          in [cOuter, cFoil, flank1Ring, flank1Foil, flank2Ring, flank2Foil]
        | sx <- [-1.0, 1.0]
        , sz <- [-1.0, 1.0]
        ]
  in frameRibs ++ ringRibs ++ bayRibs ++ cornerRibs

--------------------------------------------------------------------------------
-- 4. Exact Half-Plane Clipping (x <= 0 for 3D Stone; x >= 0 for 2D Drafting)
--------------------------------------------------------------------------------

-- Clip an open or closed 2D polyline to the half-plane `keep x` (interpolating exact crossings at x = 0)
clipPolylineX :: (Double -> Bool) -> Bool -> [Pt2] -> [[Pt2]]
clipPolylineX keep closed pts0 =
  let pts = if closed && not (null pts0) then pts0 ++ [head pts0] else pts0
      crossPt (x0, y0) (x1, y1) =
        let denom = x1 - x0
            t = if abs denom < 1e-12 then 0.5 else (-x0) / denom
        in (0.0, y0 + t * (y1 - y0))
      step [] cur out = finish cur out
      step [_] cur out = finish cur out
      step (p0@(x0, _) : p1@(x1, _) : rest) cur out =
        case (keep x0, keep x1) of
          (True, True) ->
            let cur' = if null cur then [p1, p0] else p1 : cur
            in step (p1 : rest) cur' out
          (True, False) ->
            let pc = crossPt p0 p1
                cur' = if null cur then [pc, p0] else pc : cur
            in step (p1 : rest) [] (finish cur' out)
          (False, True) ->
            let pc = crossPt p0 p1
            in step (p1 : rest) [p1, pc] out
          (False, False) ->
            step (p1 : rest) [] out
      finish cur out = if length cur >= 2 then reverse cur : out else out
  in step pts [] []

--------------------------------------------------------------------------------
-- 5. 3D Sculpted Cream-Limestone Rib Sweeper (Left Half, x <= 0)
--------------------------------------------------------------------------------

-- Stone rib cross-section dimensions (half-width w, relief depth h) by Gothic tier
tierDims :: RibTier -> (Double, Double)
tierDims TierPrimary   = (0.0155, 0.068)
tierDims TierSecondary = (0.0105, 0.048)
tierDims TierTertiary  = (0.0068, 0.032)

-- Warm cream-limestone vertex color modulated by surface normal & relief depth
-- (creates rich architectural stone carving depth + recessed ambient occlusion)
limestoneRgb :: Double -> Vec3 -> (Double, Double, Double)
limestoneRgb depthFrac n =
  let lKey = vUnit (-0.56, -0.58, 0.59)
      lFill = vUnit (0.45, -0.68, -0.57)
      ndL = max 0.0 (vDot n lKey)
      ndF = max 0.0 (vDot n lFill)
      -- Recessed stone troughs darken gently (ambient occlusion)
      ao = 0.72 + 0.28 * depthFrac
      cShadow = (0.62, 0.56, 0.43) -- warm shadowed limestone taupe
      cCream  = (0.96, 0.93, 0.83) -- warm sunlit Gothic limestone cream
      cHigh   = (1.00, 0.99, 0.93) -- crisp ivory bevel highlight
      tLit = max 0.0 (min 1.0 (0.18 + 0.74 * ndL + 0.16 * ndF))
      base = lerpRgb cShadow cCream tLit
      (r, g, b) = lerpRgb base cHigh (0.35 * (ndL ** 3.5))
  in (r * ao, g * ao, b * ao)

lerpRgb :: (Double, Double, Double) -> (Double, Double, Double) -> Double -> (Double, Double, Double)
lerpRgb (r0, g0, b0) (r1, g1, b1) t =
  (r0 + (r1 - r0) * t, g0 + (g1 - g0) * t, b0 + (b1 - b0) * t)

-- Chunked mesh accumulator for fast O(N) single-mesh batching
data ChunkAcc = ChunkAcc ![[Pt3]] ![[(Double, Double, Double)]] ![[[Int]]] !Int

emptyChunk :: ChunkAcc
emptyChunk = ChunkAcc [] [] [] 0

addChunk :: [Pt3] -> [(Double, Double, Double)] -> [[Int]] -> ChunkAcc -> ChunkAcc
addChunk vs cs fs (ChunkAcc vss css fss n) =
  ChunkAcc (vs : vss) (cs : css) (fs : fss) (n + length vs)

-- Balanced binary tree for O(log N) vertex-color lookup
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

-- Sweep one 2D polyline (in XZ plane, protruding toward -Y) with a 5-point
-- Gothic chamfered stone molding profile:
--   (-w, 0) -> (-0.58*w, -0.68*h) -> (0, -h) -> (+0.58*w, -0.68*h) -> (+w, 0)
addStoneRibChunk :: RibTier -> [Pt2] -> ChunkAcc -> ChunkAcc
addStoneRibChunk tier pts acc@(ChunkAcc _ _ _ baseIdx)
  | length pts < 2 = acc
  | otherwise =
      let (w, h) = tierDims tier
          nPts = length pts
          -- Compute smooth 2D tangent at each vertex of the polyline
          tangents =
            [ let pPrev = if i == 0 then pts !! 0 else pts !! (i - 1)
                  pNext = if i == nPts - 1 then pts !! (nPts - 1) else pts !! (i + 1)
              in unit2 (sub2 pNext pPrev)
            | i <- [0 .. nPts - 1]
            ]
          -- 5-point profile: (lateral offset, y depth, outward 2D-normal (latN, yN), depthFrac)
          prof :: [(Double, Double, Double, Double, Double)]
          prof =
            [ (-w,        0.0,       -0.88, -0.47, 0.15)
            , (-0.58 * w, -0.68 * h, -0.62, -0.78, 0.72)
            , ( 0.0,      -h,         0.00, -1.00, 1.00)
            , ( 0.58 * w, -0.68 * h,  0.62, -0.78, 0.72)
            , ( w,        0.0,        0.88, -0.47, 0.15)
            ]
          nProf = 5 :: Int

          ringVerts =
            [ let (nx2, nz2) = (-tz, tx) -- 2D lateral normal in XZ plane
                  px = x + lat * nx2
                  pz = z + lat * nz2
                  py = yOff
                  n3 = vUnit (latN * nx2, yN, latN * nz2)
              in ((px, py, pz), limestoneRgb dFrac n3)
            | ((x, z), (tx, tz)) <- zip pts tangents
            , (lat, yOff, latN, yN, dFrac) <- prof
            ]

          idx i j = baseIdx + i * nProf + j
          sideFaces =
            [ tri
            | i <- [0 .. nPts - 2]
            , j <- [0 .. nProf - 2]
            , let a = idx i j
                  b = idx (i + 1) j
                  c = idx (i + 1) (j + 1)
                  d = idx i (j + 1)
            , tri <- [[a, b, c], [a, c, d]]
            ]
      in addChunk (map fst ringVerts) (map snd ringVerts) sideFaces acc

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
-- 6. 2D Architectural Overlay Builder (Left Construction + Right Drafting Plate)
--------------------------------------------------------------------------------

polyToCmds :: Bool -> [Pt2] -> [PathCmd]
polyToCmds _ [] = []
polyToCmds closed (p0 : ps) =
  MoveTo (toOverlay2D p0)
    : map (LineTo . toOverlay2D) ps
    ++ [ClosePath | closed]

strokePoly2D :: StrokeStyle -> Bool -> [Pt2] -> Path2DItem
strokePoly2D st closed pts = pathItem (polyToCmds closed pts) Nothing (Just st)

-- Offset a 2D polyline laterally by +/- d (for architectural double-line rib drawings)
offsetPolyline2D :: Double -> [Pt2] -> [Pt2]
offsetPolyline2D d pts
  | length pts < 2 = pts
  | otherwise =
      let n = length pts
      in [ let pPrev = if i == 0 then pts !! 0 else pts !! (i - 1)
               pNext = if i == n - 1 then pts !! (n - 1) else pts !! (i + 1)
               (tx, tz) = unit2 (sub2 pNext pPrev)
               (nx, nz) = (-tz, tx)
               (x, z) = pts !! i
           in (x + d * nx, z + d * nz)
         | i <- [0 .. n - 1]
         ]

-- Small architectural compass crosshair '+' at center point p
crosshairItems :: StrokeStyle -> Pt2 -> Double -> [Path2DItem]
crosshairItems st (x, z) sz =
  [ strokePoly2D st False [(x - sz, z), (x + sz, z)]
  , strokePoly2D st False [(x, z - sz), (x, z + sz)]
  ]

buildArchitecturalOverlay :: Overlay2DLayer
buildArchitecturalOverlay =
  let inkBold   = strokeSolid (rgb 0.08 0.08 0.09) 1.05
      inkMed    = strokeSolid (rgb 0.10 0.10 0.11) 0.65
      inkFine   = strokeSolid (rgb 0.14 0.14 0.15) 0.36
      inkConst  = strokeSolid (rgba 0.10 0.11 0.12 0.72) 0.32
      inkCenter = strokeDashed (rgb 0.15 0.15 0.16) 0.75 4.0 3.0

      -- A. Vertical center split line (dashed architectural symmetry axis)
      centerAxis = [strokePoly2D inkCenter False [(0.0, -rFrameOut - 0.02), (0.0, rFrameOut + 0.02)]]

      -- B. Left half (x <= 0): thin black compass construction circles & corner squares
      --    overlaid cleanly on the 3D sculpted limestone (matching 1000051142.jpg left!)
      bayStep = pi / 6.0
      halfBay = pi / 12.0
      leftConstItems =
        let leftBays = [3, 4, 5, 6, 7, 8 :: Int] -- angles 105..255 deg (left half)
            bayCircles = concat
              [ let th = halfBay + fromIntegral k * bayStep
                    cMed = rot2 th (0.538, 0.0)
                    cLow = rot2 th (0.345, 0.0)
                    cOut = rot2 th (0.838, 0.0)
                    -- Three construction tangent circles inside outer medallion + inner petal circles
                    rOutC = 0.036
                    c3 = [ add2 cOut (rot2 (th + pi + fromIntegral j * (2.0 * pi / 3.0)) (0.038, 0.0))
                         | j <- [0 .. 2 :: Int]
                         ]
                in map (strokePoly2D inkConst True)
                     ( [ circlePts cMed 0.044 28
                       , circlePts cLow 0.034 24
                       ] ++ map (\cc -> circlePts cc rOutC 20) c3
                     )
              | k <- leftBays
              ]
            -- Corner inscribed squares & flanking equilateral triangles on left corners
            leftCorners = concat
              [ let cPt = (-dCorner, sz * dCorner)
                    rSq = rCorner * 0.56
                    sq = [ add2 cPt (-rSq, -rSq), add2 cPt (rSq, -rSq)
                         , add2 cPt (rSq, rSq),   add2 cPt (-rSq, rSq)
                         ]
                    f1 = (-0.545, sz * 0.864)
                    f2 = (-0.864, sz * 0.545)
                    triAt c a0 = [ add2 c (rot2 (a0 + fromIntegral j * (2.0 * pi / 3.0)) (0.056, 0.0))
                                 | j <- [0 .. 2 :: Int]
                                 ]
                in [ strokePoly2D inkConst True (circlePts cPt (rCorner * 0.78) 36)
                   , strokePoly2D inkConst True sq
                   , strokePoly2D inkConst True (triAt f1 (pi / 2.0))
                   , strokePoly2D inkConst True (triAt f2 0.0)
                   ]
              | sz <- [-1.0, 1.0]
              ]
            -- Central oculus construction circle
            hubC = concatMap (map (strokePoly2D inkConst False))
                     [clipPolylineX (<= 0.0) True (circlePts (0, 0) (rHub * 0.62) 48)]
        in bayCircles ++ leftCorners ++ hubC

      -- C. Top-Right Quadrant (x >= 0, z >= 0): Pure Compass-and-Straightedge Skeleton!
      --    Clean outer square, rose circles, K-petals, outer heart oculi, corner rosette A
      --    with rotated inscribed diamond, radial construction rays & '+' compass centers.
      topRightItems =
        let trBays = [0, 1, 2 :: Int] -- 15, 45, 75 deg
            -- Outer square frame & rose arcs in top-right quadrant
            trFrame =
              [ strokePoly2D inkBold False [(0.0, rFrameOut), (rFrameOut, rFrameOut), (rFrameOut, 0.0)]
              , strokePoly2D inkMed  False [(0.0, rFrameIn),  (rFrameIn,  rFrameIn),  (rFrameIn,  0.0)]
              , strokePoly2D inkBold False (arcPts (0, 0) rRoseOut 0.0 (pi / 2.0) 64)
              , strokePoly2D inkFine False (arcPts (0, 0) (rRoseOut - 0.022) 0.0 (pi / 2.0) 64)
              , strokePoly2D inkBold False (arcPts (0, 0) rHub 0.0 (pi / 2.0) 24)
              , strokePoly2D inkMed  False (arcPts (0, 0) (rHub - 0.018) 0.0 (pi / 2.0) 24)
              ]
            -- 3 pointed lancet petals + inter-petal trefoils + outer heart oculi + '+' centers
            trPetals = concat
              [ let th = halfBay + fromIntegral k * bayStep
                    phiRay = fromIntegral k * bayStep
                    rotBay = map (rot2 th)
                    rotRay = map (rot2 phiRay)
                    (archU, archL) = pointedLancetArc halfBay 0.475 0.722 16
                    petal = rotBay ([(rHub, 0.0)] ++ [(0.475, 0.475 * tan halfBay)] ++ archU ++ tail archL ++ [(0.475, -0.475 * tan halfBay)])
                    heart = rotBay (outerHeartMedallion 0.725 0.848 0.072)
                    -- Construction ray from hub to outer frame
                    ray = rotRay [(rHub, 0.0), (rRoseOut, 0.0)]
                    cMed = rot2 th (0.538, 0.0)
                    cOut = rot2 th (0.838, 0.0)
                    interC = rot2 phiRay (0.706, 0.0)
                    interF = foilLoop 3 interC 0.056 (phiRay + pi) 8
                in [ strokePoly2D inkMed  False (tail petal)
                   , strokePoly2D inkMed  True  heart
                   , strokePoly2D inkFine False ray
                   ]
                   ++ (if k > 0 then [strokePoly2D inkMed True interF] else [])
                   ++ crosshairItems inkFine cMed 0.016
                   ++ crosshairItems inkFine cOut 0.014
              | k <- trBays
              ]
            -- Top-right corner rosette 'A' with 45-deg rotated diamond & diagonal construction lines
            cTR = (dCorner, dCorner)
            rDiam = rCorner * 0.76
            diamond =
              [ add2 cTR (0.0, rDiam),  add2 cTR (rDiam, 0.0)
              , add2 cTR (0.0, -rDiam), add2 cTR (-rDiam, 0.0)
              ]
            trCorner =
              [ strokePoly2D inkMed  True  (circlePts cTR rCorner 48)
              , strokePoly2D inkFine True  (foilLoop 4 cTR (rCorner - 0.015) (pi / 4.0) 10)
              , strokePoly2D inkMed  True  diamond
              , strokePoly2D inkFine False [(0.60, 0.60), (rFrameOut, rFrameOut)]
              , strokePoly2D inkFine False [(dCorner - rCorner, dCorner + rCorner), (dCorner + rCorner, dCorner - rCorner)]
              , strokePoly2D inkMed  True  (foilLoop 3 (0.545, 0.864) 0.068 (-pi / 2.0) 8)
              , strokePoly2D inkMed  True  (foilLoop 3 (0.864, 0.545) 0.068 0.0 8)
              ] ++ crosshairItems inkFine cTR 0.018
        in trFrame ++ trPetals ++ trCorner

      -- D. Bottom-Right Quadrant (x >= 0, z <= 0): Full Multi-Weight Architectural Ink Tracery!
      --    Double-line stone rib outlines + inner bevel lines matching the 3D left half exactly.
      clipPolylineZ keepZ closed pts0 =
        let pts = if closed && not (null pts0) then pts0 ++ [head pts0] else pts0
            crossZ (x0, z0) (x1, z1) =
              let denom = z1 - z0
                  t = if abs denom < 1e-12 then 0.5 else (-z0) / denom
              in (x0 + t * (x1 - x0), 0.0)
            step [] cur out = finish cur out
            step [_] cur out = finish cur out
            step (p0@(_, z0) : p1@(_, z1) : rest) cur out =
              case (keepZ z0, keepZ z1) of
                (True, True) ->
                  let cur' = if null cur then [p1, p0] else p1 : cur
                  in step (p1 : rest) cur' out
                (True, False) ->
                  let pc = crossZ p0 p1
                      cur' = if null cur then [pc, p0] else pc : cur
                  in step (p1 : rest) [] (finish cur' out)
                (False, True) ->
                  let pc = crossZ p0 p1
                  in step (p1 : rest) [p1, pc] out
                (False, False) ->
                  step (p1 : rest) [] out
            finish cur out = if length cur >= 2 then reverse cur : out else out
        in step pts [] []
      clipBR closed pts =
        let clippedX = clipPolylineX (>= 0.0) closed pts
        in concatMap (clipPolylineZ (<= 0.0) False) clippedX

      brItems = concatMap (\rc ->
        let segs = clipBR (rcClosed rc) (rcPts rc)
            (wRib, stOut, stIn) = case rcTier rc of
              TierPrimary   -> (0.0135, inkBold, inkFine)
              TierSecondary -> (0.0090, inkMed,  inkFine)
              TierTertiary  -> (0.0052, inkFine, inkFine)
        in concatMap (\seg ->
             [ strokePoly2D stOut False (offsetPolyline2D   wRib  seg)
             , strokePoly2D stOut False (offsetPolyline2D (-wRib) seg)
             , strokePoly2D stIn  False seg
             ]) segs
        ) allTraceryRibs

      -- Add inscribed square in bottom-right corner rosette 'B' + triangles in flanking trefoils 'R'
      cBR = (dCorner, -dCorner)
      rSqB = rCorner * 0.54
      brCornerExtras =
        [ strokePoly2D inkMed True
            [ add2 cBR (-rSqB, -rSqB), add2 cBR (rSqB, -rSqB)
            , add2 cBR (rSqB, rSqB),   add2 cBR (-rSqB, rSqB)
            ]
        , strokePoly2D inkFine True
            [ add2 (0.545, -0.864) (rot2 (pi / 2.0 + fromIntegral j * (2.0 * pi / 3.0)) (0.052, 0.0))
            | j <- [0 .. 2 :: Int]
            ]
        , strokePoly2D inkFine True
            [ add2 (0.864, -0.545) (rot2 (fromIntegral j * (2.0 * pi / 3.0)) (0.052, 0.0))
            | j <- [0 .. 2 :: Int]
            ]
        ]
  in overlayFromPaths (centerAxis ++ leftConstItems ++ topRightItems ++ brItems ++ brCornerExtras)

--------------------------------------------------------------------------------
-- 7. Scene Assembly & Rendering
--------------------------------------------------------------------------------

buildScene :: Draw Box2D
buildScene = do
  -- 1. Build 3D sculpted limestone tracery strictly on the left half (x <= 0)
  let stoneChunks = foldl' (\acc rc ->
        let clipped = clipPolylineX (<= 0.0) (rcClosed rc) (rcPts rc)
        in foldl' (\a seg -> addStoneRibChunk (rcTier rc) seg a) acc clipped
        ) emptyChunk allTraceryRibs

  stoneMesh <- finalizeChunks stoneChunks

  -- Warm limestone material: vertex colors carry full directional relief & AO shading
  let stoneMat = defaultMaterial
        { matBaseColor      = rgb 1.0 1.0 1.0
        , matBackColor      = Nothing
        , matSpecular       = 0.14
        , matShininess      = 14.0
        , matCreaseAngleDeg = 42.0
        , matShading        = Gouraud
        }
      stoneSil = silSolid (strokeSolid (rgba 0.24 0.20 0.14 0.72) 0.36)

  -- Exact orthographic camera looking straight along +Y onto the XZ plane
  let cam = withOrtho orthoHalf defaultCamera
        { camEye    = (0.0, -10.0, 0.0)
        , camTarget = (0.0,   0.0, 0.0)
        }
      lit = LightingSpec (-0.52, -0.62, 0.58) 0.84 0.16
      ren = defaultRender { bgColor = Just (rgb 1.0 1.0 1.0) }
      vw  = defaultView { viewCamera = cam, viewLighting = lit, viewRender = ren }
      scene = mconcat
        [ meshNode stoneMesh stoneMat stoneSil
        , overlayNode buildArchitecturalOverlay
        ]

  renderScene vw (Viewport vpSize vpSize) scene
