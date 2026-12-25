-- Work 09: 2D geometric marks (triangle, angle arcs, right-angle square, dimension lines,
-- leaders) across standard, mirrored, and non-square/short-edge/long-formula stress panels.
module GeometryMarks
  ( figure
  ) where

import qualified MathDraw.Core as C
import MathDraw.Lab

-- World-to-screen mapping in bottom-up pt coordinates preserving isotropic scale.
data Frame2D = Frame2D
  { fScale :: Double
  , fOffX  :: Double
  , fOffY  :: Double
  }

toScreen :: Frame2D -> C.Pt2 -> C.Pt2
toScreen fr (x, y) = (fOffX fr + fScale fr * x, fOffY fr + fScale fr * y)

vecSub :: C.Pt2 -> C.Pt2 -> C.Vec2
vecSub (x1, y1) (x0, y0) = (x1 - x0, y1 - y0)

vecAdd :: C.Pt2 -> C.Vec2 -> C.Pt2
vecAdd (x, y) (dx, dy) = (x + dx, y + dy)

vecScale :: Double -> C.Vec2 -> C.Vec2
vecScale s (x, y) = (s * x, s * y)

vecLen :: C.Vec2 -> Double
vecLen (x, y) = sqrt (x * x + y * y)

vecUnit :: C.Vec2 -> C.Vec2
vecUnit v = let l = vecLen v in if l <= 1.0e-12 then (1.0, 0.0) else vecScale (1.0 / l) v

-- Right-angle square clamped to at most 35% of the shorter adjacent edge.
rightAngleMark :: Frame2D -> C.Pt2 -> C.Pt2 -> C.Pt2 -> Double -> C.Path2DItem
rightAngleMark fr v p1 p2 reqSize =
  let d1 = vecSub p1 v
      d2 = vecSub p2 v
      sz = min reqSize (0.26 * min (vecLen d1) (vecLen d2))
      u1 = vecScale sz (vecUnit d1)
      u2 = vecScale sz (vecUnit d2)
      q1 = toScreen fr (vecAdd v u1)
      q2 = toScreen fr (vecAdd v (vecAdd u1 u2))
      q3 = toScreen fr (vecAdd v u2)
  in C.Path2DItem [C.MoveTo q1, C.LineTo q2, C.LineTo q3] Nothing C.FillNonZero (Just (strokeOf crimsonRed 0.9))

angleArcMark :: Frame2D -> C.Pt2 -> C.Pt2 -> C.Pt2 -> Double -> C.Color -> C.Path2DItem
angleArcMark fr v p1 p2 reqRad col =
  let d1 = vecSub p1 v
      d2 = vecSub p2 v
      rad = min reqRad (0.24 * min (vecLen d1) (vecLen d2))
      a1 = atan2 (snd d1) (fst d1)
      a2 = atan2 (snd d2) (fst d2)
      diff = wrapPi (a2 - a1)
      n = 18 :: Int
      pts = [let a = a1 + diff * fromIntegral i / fromIntegral n
             in toScreen fr (vecAdd v (rad * cos a, rad * sin a))
            | i <- [0 .. n]]
      cmds = case pts of
        [] -> []
        (p : ps) -> C.MoveTo p : map C.LineTo ps
  in C.Path2DItem cmds Nothing C.FillNonZero (Just (strokeOf col 0.95))

wrapPi :: Double -> Double
wrapPi a
  | a > pi    = wrapPi (a - 2.0 * pi)
  | a < (-pi) = wrapPi (a + 2.0 * pi)
  | otherwise = a

dimensionLine :: Frame2D -> C.Pt2 -> C.Pt2 -> Double -> [C.Path2DItem]
dimensionLine fr p0 p1 off =
  let (ux, uy) = vecUnit (vecSub p1 p0)
      nrm = (-uy, ux)
      q0 = vecAdd p0 (vecScale off nrm)
      q1 = vecAdd p1 (vecScale off nrm)
      ext0a = toScreen fr (vecAdd p0 (vecScale (0.25 * off) nrm))
      ext0b = toScreen fr (vecAdd p0 (vecScale (1.15 * off) nrm))
      ext1a = toScreen fr (vecAdd p1 (vecScale (0.25 * off) nrm))
      ext1b = toScreen fr (vecAdd p1 (vecScale (1.15 * off) nrm))
      sq0 = toScreen fr q0
      sq1 = toScreen fr q1
      stDim = strokeOf slateGray 0.75
      stExt = strokeOf gridGray 0.65
  in [ C.Path2DItem [C.MoveTo ext0a, C.LineTo ext0b] Nothing C.FillNonZero (Just stExt)
     , C.Path2DItem [C.MoveTo ext1a, C.LineTo ext1b] Nothing C.FillNonZero (Just stExt)
     , C.Path2DItem [C.MoveTo sq0, C.LineTo sq1] Nothing C.FillNonZero (Just stDim)
     ]

trianglePanel
  :: String
  -> (Double, Double)
  -> Frame2D
  -> (C.Pt2, C.Pt2, C.Pt2)
  -> (Double, Double)
  -> (String, String, String)
  -> Figure
trianglePanel title (vw, vh) fr (a, b, c) (offAB, offAC) (lblAB, lblAC, lblHyp) = do
  mTitle <- measureText 9.5 inkBlack title
  mAB <- measureFormula slateGray lblAB
  mAC <- measureFormula slateGray lblAC
  mHyp <- measureFormula steelBlue lblHyp
  mBeta <- measureFormula forestGreen "$\\beta$"
  let sA = toScreen fr a
      sB = toScreen fr b
      sC = toScreen fr c
      bg = C.Path2DItem
            [C.MoveTo (0, 0), C.LineTo (vw, 0), C.LineTo (vw, vh), C.LineTo (0, vh), C.ClosePath]
            (Just paperWhite) C.FillNonZero
            (Just (strokeOf gridGray 0.7))
      tri = C.Path2DItem
            [C.MoveTo sA, C.LineTo sB, C.LineTo sC, C.ClosePath]
            (Just (rgba 0.16 0.42 0.68 0.10)) C.FillNonZero
            (Just ((strokeOf inkBlack 1.35) { C.strokeLineJoin = C.JoinMiter, C.strokeMiterLimit = 3.0 }))
      rtMark = rightAngleMark fr a b c 0.25
      arcB = angleArcMark fr b a c 0.34 forestGreen
      arcC = angleArcMark fr c a b 0.30 warmAmber
      dims = dimensionLine fr a b offAB ++ dimensionLine fr a c offAC
      midPt p q = (0.5 * (fst p + fst q), 0.5 * (snd p + snd q))
      dimAnchor p q off =
        let (ux, uy) = vecUnit (vecSub q p)
        in toScreen fr (vecAdd (midPt p q) (vecScale off (-uy, ux)))
      -- Keep triangle vertices as small obstacle boxes so labels prefer outside directions.
      triObstacles =
        [ Rect2D (fst sA - 10.0) (snd sA - 10.0) 20.0 20.0
        , Rect2D (fst sC - 10.0) (snd sC - 10.0) 20.0 20.0
        ]
      bounds = Rect2D 6.0 8.0 (vw - 12.0) (vh - 30.0)
      specs =
        [ LabelSpec (dimAnchor a b (offAB * 1.15)) mAB 5.0 False
        , LabelSpec (dimAnchor a c (offAC * 1.25)) mAC 5.0 False
        , LabelSpec (toScreen fr (midPt b c)) mHyp 12.0 True
        , LabelSpec sB mBeta 12.0 False
        ]
      placed = placeLabels bounds triObstacles specs
      (annItems, annStamps) = renderPlacedLabels placed
      titleStamp = C.StampedAsset2D (0.5 * (vw - mlWidthPt mTitle)) (vh - 17.0) (mlWidthPt mTitle) (mlHeightPt mTitle) (mlAsset mTitle) (Just inkBlack)
      layer = C.Overlay2DLayer Nothing C.FillNonZero 1.0 (map C.OverlayPath ([bg, tri, rtMark, arcB, arcC] ++ dims ++ annItems) ++ map C.OverlayStamp (titleStamp : annStamps))
  C.renderOverlay (C.Viewport vw vh) layer

standardPanel :: Figure
standardPanel =
  trianglePanel "Standard Right Triangle" (230.0, 175.0) (Frame2D 30.0 54.0 42.0)
    ((0.0, 0.0), (4.2, 0.0), (0.0, 2.8)) (-0.50, 0.52)
    ("$a = 4.2$", "$b = 2.8$", "$c \\approx 5.05$")

mirroredPanel :: Figure
mirroredPanel =
  trianglePanel "Mirrored Across X" (230.0, 175.0) (Frame2D 30.0 176.0 42.0)
    ((0.0, 0.0), (-4.2, 0.0), (0.0, 2.8)) (0.50, -0.52)
    ("$a = 4.2$", "$b = 2.8$", "$c \\approx 5.05$")

stressPanel :: Figure
stressPanel =
  trianglePanel "Non-Square Aspect, Short Edge & Long Formula" (470.0, 142.0) (Frame2D 52.0 88.0 46.0)
    ((0.0, 0.0), (5.2, 0.0), (0.0, 0.55)) (-0.36, 0.52)
    ("$a = 5.20$", "$b = 0.55$", "$c = \\sqrt{a^2 + b^2} \\approx 5.23$")

figure :: Figure
figure =
  vstackSepM 10.0
    [ hstackSepM 10.0 [standardPanel, mirroredPanel]
    , stressPanel
    ]
