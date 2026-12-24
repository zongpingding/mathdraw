-- Advanced Euclidean & Non-Euclidean Showcase over MathDraw.Lab.Euclid & FigureTheme:
--   1. apollonianGasket: Recursive integral Apollonian gasket (-1, 2, 2, 3) via linear Descartes flip
--   2. poincareTiling:   Hyperbolic {5, 4} Poincare disk tiling via exact circle inversion & geodesic arcs
--   3. ponceletPorism:   Poncelet's porism bicentric triangle family & caustic envelope
module AdvancedEuclid
  ( figure
  , apollonianGasket
  , poincareTiling
  , ponceletPorism
  ) where

import Data.List (foldl')
import qualified MathDraw.Core as C
import MathDraw.Lab

-- ============================================================================
-- 1. Integral Apollonian Gasket (-1, 2, 2, 3) via Linear Descartes Flip
-- ============================================================================

-- Circle stored as (signed curvature k, k * cx, k * cy) for exact root-free flips.
data ApCircle = ApCircle
  { apK  :: Double
  , apKX :: Double
  , apKY :: Double
  }

apCenter :: ApCircle -> C.Pt2
apCenter (ApCircle k kx ky) = (kx / k, ky / k)

apRadius :: ApCircle -> Double
apRadius (ApCircle k _ _) = 1.0 / abs k

-- Linear Descartes twin: replacing c4 in mutually tangent (c1, c2, c3, c4).
descartesFlip :: ApCircle -> ApCircle -> ApCircle -> ApCircle -> ApCircle
descartesFlip c1 c2 c3 c4 =
  ApCircle
    (2.0 * (apK  c1 + apK  c2 + apK  c3) - apK  c4)
    (2.0 * (apKX c1 + apKX c2 + apKX c3) - apKX c4)
    (2.0 * (apKY c1 + apKY c2 + apKY c3) - apKY c4)

generateGasket :: Double -> Int -> [ApCircle]
generateGasket maxK maxDepth =
  let c0 = ApCircle (-1.0) 0.0 0.0
      c1 = ApCircle 2.0 (-1.0) 0.0
      c2 = ApCircle 2.0 1.0 0.0
      c3 = ApCircle 3.0 0.0 2.0
      c3Bot = descartesFlip c0 c1 c2 c3
      go :: Int -> ApCircle -> ApCircle -> ApCircle -> ApCircle -> [ApCircle]
      go d a b c old
        | d <= 0 = []
        | otherwise =
            let nxt = descartesFlip a b c old
            in if apK nxt > maxK || apK nxt <= 0.0
                 then []
                 else nxt : ( go (d - 1) a b nxt c
                           ++ go (d - 1) a c nxt b
                           ++ go (d - 1) b c nxt a )
      seeds = [c1, c2, c3, c3Bot]
      topSub = go maxDepth c0 c1 c3 c2 ++ go maxDepth c0 c2 c3 c1 ++ go maxDepth c1 c2 c3 c0
      botSub = go maxDepth c0 c1 c3Bot c2 ++ go maxDepth c0 c2 c3Bot c1 ++ go maxDepth c1 c2 c3Bot c0
  in seeds ++ topSub ++ botSub

apollonianGasket :: Figure
apollonianGasket =
  let fig = ptFigure themeTextbook
      ss  = ftStrokeScale fig
      ink = fpInk (ftPalette fig)
      cobalt = figureAccent fig 0
      circles = generateGasket 140.0 7

      tintFor k
        | k <= 2.5  = rgba 0.11 0.29 0.58 0.10
        | k <= 3.5  = rgba 0.14 0.52 0.54 0.14
        | k <= 12.0 = rgba 0.11 0.29 0.58 0.07
        | k <= 30.0 = rgba 0.72 0.14 0.18 0.08
        | otherwise = rgba 0.14 0.52 0.54 0.06

      strokeW k
        | k <= 6.5  = ssThin ss * 1.05
        | k <= 25.0 = ssVeryThin ss * 1.45
        | otherwise = ssUltraThin ss * 1.35

      outerItem = euCircle ink (ssSemiThick ss) (0.0, 0.0) 1.0
      innerItems =
        [ euFillCircle (tintFor (apK c)) cobalt (strokeW (apK c)) (apCenter c) (apRadius c)
        | c <- circles ]
      labelItems =
        [ let kInt = round (apK c) :: Int
              sc   = if kInt <= 3 then 0.85 else if kInt <= 6 then 0.65 else 0.45
          in euCenterLabel sc ink (apCenter c) (show kInt)
        | c <- circles, apK c <= 15.5 ]
      caption = euCenterLabel 0.78 ink (0.0, -1.16) "\\text{Apollonian Gasket } (-1,2,2,3)"
  in renderEuclid (euclidScene fig (-1.08, 1.08, -1.24, 1.08) (C.Viewport 240.0 258.0)
                    ([outerItem] ++ innerItems ++ labelItems ++ [caption]))

-- ============================================================================
-- 2. Poincare Disk {5, 4} Hyperbolic Tiling via Exact Circle Inversion
-- ============================================================================

-- Reflect a point across the Poincare geodesic connecting edge (a, b).
reflectAcrossGeodesic :: C.Pt2 -> C.Pt2 -> C.Pt2 -> C.Pt2
reflectAcrossGeodesic a b p =
  case poincareGeodesic a b of
    Left _       -> reflectOverLine p a b
    Right (c, r) -> invertPoint c r p

polyCenter :: [C.Pt2] -> C.Pt2
polyCenter pts =
  let n = fromIntegral (length pts)
      (sx, sy) = foldl' (\(ax, ay) (x, y) -> (ax + x, ay + y)) (0.0, 0.0) pts
  in (sx / n, sy / n)

polyKey :: [C.Pt2] -> (Int, Int)
polyKey pts =
  let (cx, cy) = polyCenter pts
  in (round (cx * 2000.0), round (cy * 2000.0))

polyDiam :: [C.Pt2] -> Double
polyDiam [] = 0.0
polyDiam (p : ps) = maximum (0.0 : map (dist2 p) ps)

-- BFS expansion of {p, q} tiles by reflecting across each geodesic edge.
generatePoincareTiles :: Int -> Int -> Int -> Double -> [([C.Pt2], Bool)]
generatePoincareTiles p q maxDepth minDiam =
  let piP = pi / fromIntegral p
      piQ = pi / fromIntegral q
      r0  = sqrt (cos (piP + piQ) / cos (piP - piQ))
      rootVerts =
        [ let ang = 2.0 * pi * fromIntegral i / fromIntegral p + 0.1 * pi
          in (r0 * cos ang, r0 * sin ang)
        | i <- [0 .. p - 1] ]
      step :: Int -> [(Int, Int)] -> [([C.Pt2], Bool)] -> [([C.Pt2], Bool)] -> [([C.Pt2], Bool)]
      step _ _ [] acc = acc
      step 0 _ _  acc = acc
      step d visited frontier acc =
        let expandTile (verts, par) =
              let edges = zip verts (drop 1 verts ++ [head verts])
              in [ (map (reflectAcrossGeodesic a b) verts, not par) | (a, b) <- edges ]
            candidates = concatMap expandTile frontier
            (vis', nextFront) = foldl' addIfNew (visited, []) candidates
            addIfNew (vis, nf) tile@(vs, _) =
              let k = polyKey vs
              in if polyDiam vs < minDiam || elem k vis
                   then (vis, nf)
                   else (k : vis, tile : nf)
        in step (d - 1) vis' nextFront (acc ++ nextFront)
  in step maxDepth [polyKey rootVerts] [(rootVerts, True)] [(rootVerts, True)]

poincareTiling :: Figure
poincareTiling =
  let fig = ptFigure themeTextbook
      ss  = ftStrokeScale fig
      ink = fpInk (ftPalette fig)
      tiles = generatePoincareTiles 5 4 4 0.045
      darkFill  = rgba 0.11 0.34 0.44 0.72
      lightFill = rgba 0.96 0.98 0.99 1.0
      edgeSt    = strokeOf (rgba 0.08 0.22 0.30 0.75) (ssUltraThin ss * 1.5)
      tileItems =
        [ euPoincarePoly (Just (if par then darkFill else lightFill)) (Just edgeSt) vs
        | (vs, par) <- tiles ]
      boundary = euCircle ink (ssSemiThick ss) (0.0, 0.0) 1.0
      caption  = euCenterLabel 0.78 ink (0.0, -1.16) "\\text{Poincar\\'e Disk } \\{5,4\\}"
  in renderEuclid (euclidScene fig (-1.08, 1.08, -1.24, 1.08) (C.Viewport 240.0 258.0)
                    (tileItems ++ [boundary, caption]))

-- ============================================================================
-- 3. Poncelet's Porism (Bicentric Triangle Family & Caustic Envelope)
-- ============================================================================

-- Cast the counter-clockwise tangent from p on outer circle (0, R) to inner circle (ic, r),
-- returning (tangency point on inner circle, next vertex on outer circle).
ponceletStep :: Double -> C.Pt2 -> Double -> C.Pt2 -> (C.Pt2, C.Pt2)
ponceletStep rOut ic@(ix, iy) rIn p@(px, py) =
  let dx = px - ix
      dy = py - iy
      d  = max (rIn + 1.0e-9) (sqrt (dx * dx + dy * dy))
      baseAng = atan2 dy dx
      alpha   = acos (min 1.0 (rIn / d))
      -- Choose the forward tangent (+alpha) around the inner circle
      tangAng = baseAng + alpha
      tPt     = (ix + rIn * cos tangAng, iy + rIn * sin tangAng)
      nextPt  = interLCOther p p tPt (0.0, 0.0) rOut
  in (tPt, nextPt)

ponceletTriangle :: Double -> C.Pt2 -> Double -> Double -> ([C.Pt2], [C.Pt2])
ponceletTriangle rOut ic rIn theta =
  let p0 = (rOut * cos theta, rOut * sin theta)
      (t0, p1) = ponceletStep rOut ic rIn p0
      (t1, p2) = ponceletStep rOut ic rIn p1
      (t2, _)  = ponceletStep rOut ic rIn p2
  in ([p0, p1, p2], [t0, t1, t2])

ponceletPorism :: Figure
ponceletPorism =
  let fig = ptFigure themeTextbook
      ss  = ftStrokeScale fig
      ink = fpInk (ftPalette fig)
      cobalt  = figureAccent fig 0
      carmine = figureAccent fig 1

      rOut = 1.0
      rIn  = 0.38
      d    = sqrt (rOut * (rOut - 2.0 * rIn))  -- Euler's exact bicentric closure condition
      ic   = (d, 0.0)

      -- 20-member Poncelet family forming the caustic envelope around Gamma_I
      nFam = 20 :: Int
      famTris =
        [ fst (ponceletTriangle rOut ic rIn (2.0 * pi * fromIntegral i / fromIntegral nFam))
        | i <- [0 .. nFam - 1] ]
      envCol = rgba 0.11 0.29 0.58 0.26
      famItems = [euPolygon envCol (ssVeryThin ss * 1.1) tri | tri <- famTris]

      -- Two highlighted closed triangles with tangency points on Gamma_I
      (triA, tangA) = ponceletTriangle rOut ic rIn 0.42
      (triB, tangB) = ponceletTriangle rOut ic rIn 2.25

      circles =
        [ euCircle ink (ssSemiThick ss) (0.0, 0.0) rOut
        , euFillCircle (rgba 0.72 0.14 0.18 0.07) carmine (ssSemiThick ss) ic rIn
        ]
      highlights =
        [ euPolygon cobalt  (ssThick ss) triA
        , euPolygon carmine (ssSemiThick ss * 1.15) triB
        ]
        ++ map (euHollowPoint 1.7 cobalt)  (triA ++ tangA)
        ++ map (euHollowPoint 1.5 carmine) (triB ++ tangB)
        ++ [ euPoint 1.2 ink (0.0, 0.0)
           , euPoint 1.2 ink ic
           , euLabel PosBelowLeft  0.72 ink (0.0, 0.0) "O"
           , euLabel PosBelowRight 0.72 ink ic "I"
           , euLabel PosAboveRight 0.72 ink (0.72, 0.72) "\\Gamma_O"
           , euLabel PosAbove      0.72 carmine (d, rIn + 0.03) "\\Gamma_I"
           ]
      caption = euCenterLabel 0.76 ink (0.0, -1.16) "\\text{Poncelet Porism } (d^2 = R(R-2r))"
  in renderEuclid (euclidScene fig (-1.08, 1.08, -1.24, 1.08) (C.Viewport 240.0 258.0)
                    (famItems ++ circles ++ highlights ++ [caption]))

figure :: Figure
figure = hstackSepM 14.0 [apollonianGasket, poincareTiling, ponceletPorism]
