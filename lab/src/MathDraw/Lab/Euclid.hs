-- 2D synthetic Euclidean geometry DSL over MathDraw.Core and FigureTheme.
-- Provides exact triangle centers, line/circle intersections, compass-and-straightedge
-- marks, circle clipping (in/out), and TeX math labels styled via FigureTheme.
module MathDraw.Lab.Euclid
  ( -- * Pure 2D Euclidean Constructions
    dist2
  , midpoint2
  , lerp2
  , unit2
  , perp2
  , projectOntoLine
  , reflectOverLine
  , parallelThrough
  , squareFromEdge
  , interLL
  , interLC
  , interLCNextTo
  , interLCOther
  , invertPoint
  , invertCircle
  , poincareGeodesic
    -- * Triangle Centers & Special Triangles
  , centroid
  , circumcenter
  , orthocenter
  , eulerCenter
  , incenter
  , lemoinePoint
  , excenters
  , medialTriangle
  , incentralTriangle
  , symmedianTriangle
  , spiekerCenter
  , ninePointCircle
  , excircle
    -- * Themed 2D Euclidean Drawing Canvas
  , LabelPos (..)
  , EuclidItem (..)
  , EuclidScene (..)
  , euclidScene
  , euSegment
  , euDashed
  , euPolygon
  , euFillPolygon
  , euFillEvenOdd
  , euCircle
  , euFillCircle
  , euPoincarePoly
  , euSemicircle
  , euLineInCircle
  , euClipCircleIn
  , euClipCircleOut
  , euPoint
  , euHollowPoint
  , euRightAngle
  , euSegmentMark
  , euLabel
  , euCenterLabel
  , euAutoLabel
  , euAutoLabels
  , renderEuclid
  ) where

import qualified MathDraw.Core as C
import MathDraw.Lab.Base (Figure, dashedStroke, rgba, strokeOf)
import MathDraw.Lab.Internal.LabelPlacer
import MathDraw.Lab.Theme

-- ============================================================================
-- Pure 2D Vector & Synthetic Geometry Constructions
-- ============================================================================

dist2 :: C.Pt2 -> C.Pt2 -> Double
dist2 (x1, y1) (x2, y2) = hypot (x2 - x1) (y2 - y1)
  where
    hypot a b = sqrt (a * a + b * b)

midpoint2 :: C.Pt2 -> C.Pt2 -> C.Pt2
midpoint2 (x1, y1) (x2, y2) = (0.5 * (x1 + x2), 0.5 * (y1 + y2))

lerp2 :: Double -> C.Pt2 -> C.Pt2 -> C.Pt2
lerp2 t (x1, y1) (x2, y2) = (x1 + t * (x2 - x1), y1 + t * (y2 - y1))

unit2 :: C.Pt2 -> C.Pt2 -> C.Pt2
unit2 (x1, y1) (x2, y2) =
  let dx = x2 - x1
      dy = y2 - y1
      len = max 1.0e-12 (sqrt (dx * dx + dy * dy))
  in (dx / len, dy / len)

perp2 :: (Double, Double) -> (Double, Double)
perp2 (ux, uy) = (-uy, ux)

projectOntoLine :: C.Pt2 -> C.Pt2 -> C.Pt2 -> C.Pt2
projectOntoLine (px, py) (ax, ay) (bx, by) =
  let dx = bx - ax
      dy = by - ay
      d2 = max 1.0e-18 (dx * dx + dy * dy)
      t  = ((px - ax) * dx + (py - ay) * dy) / d2
  in (ax + t * dx, ay + t * dy)

reflectOverLine :: C.Pt2 -> C.Pt2 -> C.Pt2 -> C.Pt2
reflectOverLine p a b =
  let (hx, hy) = projectOntoLine p a b
      (px, py) = p
  in (2.0 * hx - px, 2.0 * hy - py)

parallelThrough :: C.Pt2 -> C.Pt2 -> C.Pt2 -> C.Pt2
parallelThrough (px, py) (ax, ay) (bx, by) = (px + (bx - ax), py + (by - ay))

-- Construct counter-clockwise square vertices (C, D) on edge A -> B.
squareFromEdge :: C.Pt2 -> C.Pt2 -> (C.Pt2, C.Pt2)
squareFromEdge (ax, ay) (bx, by) =
  let dx = bx - ax
      dy = by - ay
      c  = (bx - dy, by + dx)
      d  = (ax - dy, ay + dx)
  in (c, d)

interLL :: C.Pt2 -> C.Pt2 -> C.Pt2 -> C.Pt2 -> C.Pt2
interLL (x1, y1) (x2, y2) (x3, y3) (x4, y4) =
  let d = (x1 - x2) * (y3 - y4) - (y1 - y2) * (x3 - x4)
      denom = if abs d < 1.0e-15 then 1.0e-15 else d
      a = x1 * y2 - y1 * x2
      b = x3 * y4 - y3 * x4
      px = (a * (x3 - x4) - (x1 - x2) * b) / denom
      py = (a * (y3 - y4) - (y1 - y2) * b) / denom
  in (px, py)

-- Line (p1, p2) intersected with circle (center, radius), ordered along p1 -> p2.
interLC :: C.Pt2 -> C.Pt2 -> C.Pt2 -> Double -> (C.Pt2, C.Pt2)
interLC p1 p2 (cx, cy) r =
  let (ux, uy) = unit2 p1 p2
      (px, py) = p1
      fx = px - cx
      fy = py - cy
      b = fx * ux + fy * uy
      c = fx * fx + fy * fy - r * r
      disc = max 0.0 (b * b - c)
      s = sqrt disc
      t1 = -b - s
      t2 = -b + s
  in ((px + t1 * ux, py + t1 * uy), (px + t2 * ux, py + t2 * uy))

-- Pick the line-circle intersection closest to refPt (tkzInterLC[next to=...]).
interLCNextTo :: C.Pt2 -> C.Pt2 -> C.Pt2 -> C.Pt2 -> Double -> C.Pt2
interLCNextTo refPt p1 p2 c r =
  let (q1, q2) = interLC p1 p2 c r
  in if dist2 refPt q1 <= dist2 refPt q2 then q1 else q2

-- Pick the line-circle intersection farthest from commonPt (tkzInterLC[common=...]).
interLCOther :: C.Pt2 -> C.Pt2 -> C.Pt2 -> C.Pt2 -> Double -> C.Pt2
interLCOther commonPt p1 p2 c r =
  let (q1, q2) = interLC p1 p2 c r
  in if dist2 commonPt q1 >= dist2 commonPt q2 then q1 else q2

-- Circle inversion of point p across circle (center, radius).
invertPoint :: C.Pt2 -> Double -> C.Pt2 -> C.Pt2
invertPoint (ox, oy) r (px, py) =
  let dx = px - ox
      dy = py - oy
      d2 = max 1.0e-18 (dx * dx + dy * dy)
      k  = (r * r) / d2
  in (ox + k * dx, oy + k * dy)

-- Circle inversion of circle (c, rc) across circle (o, r) (not passing through o).
invertCircle :: C.Pt2 -> Double -> (C.Pt2, Double) -> (C.Pt2, Double)
invertCircle (ox, oy) r ((cx, cy), rc) =
  let dx = cx - ox
      dy = cy - oy
      d2 = dx * dx + dy * dy
      denom = d2 - rc * rc
      s  = (r * r) / (if abs denom < 1.0e-15 then 1.0e-15 else denom)
  in ((ox + s * dx, oy + s * dy), abs s * rc)

-- Exact geodesic between two points inside the unit Poincare disk:
-- Left (p, q) if collinear with origin; Right (center, radius) of the orthogonal circle.
poincareGeodesic :: C.Pt2 -> C.Pt2 -> Either (C.Pt2, C.Pt2) (C.Pt2, Double)
poincareGeodesic p@(x1, y1) q@(x2, y2) =
  let cross = x1 * y2 - y1 * x2
  in if abs cross < 1.0e-9
       then Left (p, q)
       else
         let n1 = x1 * x1 + y1 * y1 + 1.0
             n2 = x2 * x2 + y2 * y2 + 1.0
             cx = (y2 * n1 - y1 * n2) / (2.0 * cross)
             cy = (x1 * n2 - x2 * n1) / (2.0 * cross)
             rad = sqrt (max 0.0 (cx * cx + cy * cy - 1.0))
         in Right ((cx, cy), rad)

-- ============================================================================
-- Triangle Centers & Special Triangles
-- ============================================================================

barycentric :: (Double, Double, Double) -> C.Pt2 -> C.Pt2 -> C.Pt2 -> C.Pt2
barycentric (wa, wb, wc) (ax, ay) (bx, by) (cx, cy) =
  let s = max 1.0e-15 (wa + wb + wc)
  in ((wa * ax + wb * bx + wc * cx) / s, (wa * ay + wb * by + wc * cy) / s)

sideLengths :: C.Pt2 -> C.Pt2 -> C.Pt2 -> (Double, Double, Double)
sideLengths a b c = (dist2 b c, dist2 c a, dist2 a b)

centroid :: C.Pt2 -> C.Pt2 -> C.Pt2 -> C.Pt2
centroid = barycentric (1.0, 1.0, 1.0)

incenter :: C.Pt2 -> C.Pt2 -> C.Pt2 -> C.Pt2
incenter a b c =
  let (sa, sb, sc) = sideLengths a b c
  in barycentric (sa, sb, sc) a b c

lemoinePoint :: C.Pt2 -> C.Pt2 -> C.Pt2 -> C.Pt2
lemoinePoint a b c =
  let (sa, sb, sc) = sideLengths a b c
  in barycentric (sa * sa, sb * sb, sc * sc) a b c

circumcenter :: C.Pt2 -> C.Pt2 -> C.Pt2 -> C.Pt2
circumcenter (ax, ay) (bx, by) (cx, cy) =
  let d = 2.0 * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by))
      denom = if abs d < 1.0e-15 then 1.0e-15 else d
      a2 = ax * ax + ay * ay
      b2 = bx * bx + by * by
      c2 = cx * cx + cy * cy
      ox = (a2 * (by - cy) + b2 * (cy - ay) + c2 * (ay - by)) / denom
      oy = (a2 * (cx - bx) + b2 * (ax - cx) + c2 * (bx - ax)) / denom
  in (ox, oy)

orthocenter :: C.Pt2 -> C.Pt2 -> C.Pt2 -> C.Pt2
orthocenter a@(ax, ay) b@(bx, by) c@(cx, cy) =
  let (ox, oy) = circumcenter a b c
  in (ax + bx + cx - 2.0 * ox, ay + by + cy - 2.0 * oy)

eulerCenter :: C.Pt2 -> C.Pt2 -> C.Pt2 -> C.Pt2
eulerCenter a b c = midpoint2 (circumcenter a b c) (orthocenter a b c)

excenters :: C.Pt2 -> C.Pt2 -> C.Pt2 -> (C.Pt2, C.Pt2, C.Pt2)
excenters a b c =
  let (sa, sb, sc) = sideLengths a b c
      ja = barycentric (-sa, sb, sc) a b c
      jb = barycentric (sa, -sb, sc) a b c
      jc = barycentric (sa, sb, -sc) a b c
  in (ja, jb, jc)

medialTriangle :: C.Pt2 -> C.Pt2 -> C.Pt2 -> (C.Pt2, C.Pt2, C.Pt2)
medialTriangle a b c = (midpoint2 b c, midpoint2 c a, midpoint2 a b)

incentralTriangle :: C.Pt2 -> C.Pt2 -> C.Pt2 -> (C.Pt2, C.Pt2, C.Pt2)
incentralTriangle a b c =
  let iPt = incenter a b c
  in (interLL a iPt b c, interLL b iPt c a, interLL c iPt a b)

symmedianTriangle :: C.Pt2 -> C.Pt2 -> C.Pt2 -> (C.Pt2, C.Pt2, C.Pt2)
symmedianTriangle a b c =
  let kPt = lemoinePoint a b c
  in (interLL a kPt b c, interLL b kPt c a, interLL c kPt a b)

spiekerCenter :: C.Pt2 -> C.Pt2 -> C.Pt2 -> C.Pt2
spiekerCenter a b c =
  let (ma, mb, mc) = medialTriangle a b c
  in incenter ma mb mc

ninePointCircle :: C.Pt2 -> C.Pt2 -> C.Pt2 -> (C.Pt2, Double)
ninePointCircle a b c =
  let nPt = eulerCenter a b c
      ma  = midpoint2 b c
  in (nPt, dist2 nPt ma)

-- Excircle opposite the first vertex (a).
excircle :: C.Pt2 -> C.Pt2 -> C.Pt2 -> (C.Pt2, Double)
excircle a b c =
  let (ja, _, _) = excenters a b c
      foot = projectOntoLine ja b c
  in (ja, dist2 ja foot)

-- ============================================================================
-- Themed 2D Euclidean Drawing Canvas
-- ============================================================================

data LabelPos
  = PosAbove | PosBelow | PosLeft | PosRight
  | PosAboveLeft | PosAboveRight | PosBelowLeft | PosBelowRight
  deriving (Show, Eq)

data EuclidItem
  = EuSegment C.Pt2 C.Pt2 C.StrokeStyle
  | EuPolygon [C.Pt2] (Maybe C.Color) (Maybe C.StrokeStyle)
  | EuCircle C.Pt2 Double (Maybe C.Color) (Maybe C.StrokeStyle)
  | EuSemicircle C.Pt2 C.Pt2 C.StrokeStyle
  | EuClipped C.Pt2 Double Bool [EuclidItem]  -- center, radius, isOut, children
  | EuFillEvenOdd C.Color [EuclidItem]        -- compound even-odd fill
  | EuPoint C.Pt2 Double C.Color Bool         -- center, radiusPt, color, hollow
  | EuRightAngle C.Pt2 C.Pt2 C.Pt2 Double C.StrokeStyle
  | EuSegmentMark C.Pt2 C.Pt2 Double C.StrokeStyle
  | EuPoincarePoly [C.Pt2] (Maybe C.Color) (Maybe C.StrokeStyle)
  | EuLabel C.Pt2 LabelPos Double C.Color String
  | EuCenterLabel C.Pt2 Double C.Color String
  | EuAutoLabel C.Pt2 Double C.Color String

data EuclidScene = EuclidScene
  { esTheme    :: FigureTheme
  , esBounds   :: (Double, Double, Double, Double) -- (xMin, xMax, yMin, yMax)
  , esViewport :: C.Viewport
  , esPadding  :: Double
  , esItems    :: [EuclidItem]
  }

euclidScene :: FigureTheme -> (Double, Double, Double, Double) -> C.Viewport -> [EuclidItem] -> EuclidScene
euclidScene th bnds vp items = EuclidScene th bnds vp 16.0 items

euSegment :: C.Color -> Double -> C.Pt2 -> C.Pt2 -> EuclidItem
euSegment col w a b = EuSegment a b (strokeOf col w)

euDashed :: C.Color -> Double -> [Double] -> C.Pt2 -> C.Pt2 -> EuclidItem
euDashed col w pat a b = EuSegment a b (dashedStroke col w pat)

euPolygon :: C.Color -> Double -> [C.Pt2] -> EuclidItem
euPolygon col w pts = EuPolygon pts Nothing (Just (strokeOf col w))

euFillPolygon :: C.Color -> [C.Pt2] -> EuclidItem
euFillPolygon col pts = EuPolygon pts (Just col) Nothing

euFillEvenOdd :: C.Color -> [EuclidItem] -> EuclidItem
euFillEvenOdd = EuFillEvenOdd

euCircle :: C.Color -> Double -> C.Pt2 -> Double -> EuclidItem
euCircle col w c r = EuCircle c r Nothing (Just (strokeOf col w))

euFillCircle :: C.Color -> C.Color -> Double -> C.Pt2 -> Double -> EuclidItem
euFillCircle fillCol strokeCol w c r = EuCircle c r (Just fillCol) (Just (strokeOf strokeCol w))

euPoincarePoly :: Maybe C.Color -> Maybe C.StrokeStyle -> [C.Pt2] -> EuclidItem
euPoincarePoly mFill mSt pts = EuPoincarePoly pts mFill mSt

euSemicircle :: C.Color -> Double -> C.Pt2 -> C.Pt2 -> EuclidItem
euSemicircle col w center startPt = EuSemicircle center startPt (strokeOf col w)

euLineInCircle :: C.Color -> Double -> C.Pt2 -> C.Pt2 -> C.Pt2 -> Double -> EuclidItem
euLineInCircle col w p1 p2 c r =
  let (q1, q2) = interLC p1 p2 c r
  in EuSegment q1 q2 (strokeOf col w)

euClipCircleIn :: C.Pt2 -> Double -> [EuclidItem] -> EuclidItem
euClipCircleIn c r = EuClipped c r False

euClipCircleOut :: C.Pt2 -> Double -> [EuclidItem] -> EuclidItem
euClipCircleOut c r = EuClipped c r True

euPoint :: Double -> C.Color -> C.Pt2 -> EuclidItem
euPoint rPt col p = EuPoint p rPt col False

euHollowPoint :: Double -> C.Color -> C.Pt2 -> EuclidItem
euHollowPoint rPt col p = EuPoint p rPt col True

euRightAngle :: C.Color -> Double -> Double -> C.Pt2 -> C.Pt2 -> C.Pt2 -> EuclidItem
euRightAngle col w sizePt a vertex b = EuRightAngle a vertex b sizePt (strokeOf col w)

euSegmentMark :: C.Color -> Double -> Double -> C.Pt2 -> C.Pt2 -> EuclidItem
euSegmentMark col w halfLenPt a b = EuSegmentMark a b halfLenPt (strokeOf col w)

euLabel :: LabelPos -> Double -> C.Color -> C.Pt2 -> String -> EuclidItem
euLabel pos sc col pt tex = EuLabel pt pos sc col tex

euCenterLabel :: Double -> C.Color -> C.Pt2 -> String -> EuclidItem
euCenterLabel sc col pt tex = EuCenterLabel pt sc col tex

euAutoLabel :: Double -> C.Color -> C.Pt2 -> String -> EuclidItem
euAutoLabel sc col pt tex = EuAutoLabel pt sc col tex

euAutoLabels :: Double -> C.Color -> [(C.Pt2, String)] -> [EuclidItem]
euAutoLabels sc col = map (\(pt, tex) -> EuAutoLabel pt sc col tex)

-- Smooth 4-arc cubic Bezier circle path.
circleCmds :: C.Pt2 -> Double -> [C.PathCmd]
circleCmds (cx, cy) r =
  let k = 0.5522847498307936 * r
  in [ C.MoveTo (cx + r, cy)
     , C.CubicTo (cx + r, cy + k) (cx + k, cy + r) (cx, cy + r)
     , C.CubicTo (cx - k, cy + r) (cx - r, cy + k) (cx - r, cy)
     , C.CubicTo (cx - r, cy - k) (cx - k, cy - r) (cx, cy - r)
     , C.CubicTo (cx + k, cy - r) (cx + r, cy - k) (cx + r, cy)
     , C.ClosePath
     ]

-- Smooth counter-clockwise semicircle from startPt around center (180 degrees).
semicircleCmds :: C.Pt2 -> C.Pt2 -> [C.PathCmd]
semicircleCmds (cx, cy) (sx, sy) =
  let dx = sx - cx
      dy = sy - cy
      r  = sqrt (dx * dx + dy * dy)
      a0 = atan2 dy dx
      arc90 ang =
        let a1 = ang + 0.5 * pi
            k  = 0.5522847498307936 * r
            c0 = cos ang; s0 = sin ang
            c1 = cos a1;  s1 = sin a1
        in C.CubicTo
             (cx + r * c0 - k * s0, cy + r * s0 + k * c0)
             (cx + r * c1 + k * s1, cy + r * s1 - k * c1)
             (cx + r * c1,          cy + r * s1)
  in [C.MoveTo (sx, sy), arc90 a0, arc90 (a0 + 0.5 * pi)]

polygonCmds :: [C.Pt2] -> [C.PathCmd]
polygonCmds []       = []
polygonCmds (p : ps) = C.MoveTo p : map C.LineTo ps ++ [C.ClosePath]

-- Smooth cubic Bezier circular arc from angle a0 to a1 around center (cx, cy).
arcSegmentCmds :: C.Pt2 -> Double -> Double -> Double -> [C.PathCmd]
arcSegmentCmds (cx, cy) r a0 a1 =
  let delta0 = a1 - a0
      delta  = atan2 (sin delta0) (cos delta0)
      nSegs  = max 1 (ceiling (abs delta / (0.5 * pi)) :: Int)
      step   = delta / fromIntegral nSegs
      k      = (4.0 / 3.0) * tan (0.25 * step)
      mkSeg i =
        let t0 = a0 + fromIntegral i * step
            t1 = t0 + step
            c0 = cos t0; s0 = sin t0
            c1 = cos t1; s1 = sin t1
        in C.CubicTo
             (cx + r * (c0 - k * s0), cy + r * (s0 + k * c0))
             (cx + r * (c1 + k * s1), cy + r * (s1 - k * c1))
             (cx + r * c1,            cy + r * s1)
  in [mkSeg i | i <- [0 .. nSegs - 1]]

poincarePolyCmds :: Double -> (C.Pt2 -> C.Pt2) -> [C.Pt2] -> [C.PathCmd]
poincarePolyCmds _ _ [] = []
poincarePolyCmds uScale toScr pts@(p0 : _) =
  let edges = zip pts (drop 1 pts ++ [p0])
      edgeCmd (a, b) = case poincareGeodesic a b of
        Left _        -> [C.LineTo (toScr b)]
        Right (c, r)  ->
          let sc@(cx, cy) = toScr c
              (ax, ay) = toScr a
              (bx, by) = toScr b
          in arcSegmentCmds sc (r * uScale) (atan2 (ay - cy) (ax - cx)) (atan2 (by - cy) (bx - cx))
  in C.MoveTo (toScr p0) : concatMap edgeCmd edges ++ [C.ClosePath]

ensureMath :: String -> String
ensureMath s = case s of
  ('$' : _) -> s
  _         -> "$" ++ s ++ "$"

labelOffset :: LabelPos -> Double -> Double -> Double -> (Double, Double)
labelOffset pos w h pad = case pos of
  PosAbove      -> (-0.5 * w,  pad)
  PosBelow      -> (-0.5 * w, -h - pad)
  PosLeft       -> (-w - pad, -0.5 * h)
  PosRight      -> (pad,      -0.5 * h)
  PosAboveLeft  -> (-w - pad * 0.8,  pad * 0.8)
  PosAboveRight -> (pad * 0.8,       pad * 0.8)
  PosBelowLeft  -> (-w - pad * 0.8, -h - pad * 0.8)
  PosBelowRight -> (pad * 0.8,      -h - pad * 0.8)

renderEuclid :: EuclidScene -> Figure
renderEuclid sc = do
  let th = esTheme sc
      vp@(C.Viewport vw vh) = esViewport sc
      (x0, x1, y0, y1) = esBounds sc
      pad = esPadding sc
      scaleX = (vw - 2.0 * pad) / max 1.0e-9 (x1 - x0)
      scaleY = (vh - 2.0 * pad) / max 1.0e-9 (y1 - y0)
      uScale = min scaleX scaleY
      usedW = (x1 - x0) * uScale
      usedH = (y1 - y0) * uScale
      ox = 0.5 * (vw - usedW) - x0 * uScale
      oy = 0.5 * (vh - usedH) - y0 * uScale
      toScr (x, y) = (ox + x * uScale, oy + y * uScale)
      bg = C.OverlayPath $ C.Path2DItem
             (polygonCmds [(0, 0), (vw, 0), (vw, vh), (0, vh)])
             (Just (fpBackground (ftPalette th))) C.FillNonZero Nothing
  let (regularItems, autoSpecs) = partitionAutoItems (esItems sc)
  regNodes  <- mapM (emitItem vw vh uScale toScr) regularItems
  autoNodes <- emitAutoLabels vw vh uScale toScr regularItems autoSpecs
  C.renderOverlay vp (C.Overlay2DLayer Nothing C.FillNonZero 1.0 (bg : regNodes ++ autoNodes))

emitItem :: Double -> Double -> Double -> (C.Pt2 -> C.Pt2) -> EuclidItem -> C.Draw C.OverlayNode
emitItem vw vh uScale toScr item = case item of
  EuSegment a b st ->
    pure $ C.OverlayPath $ C.Path2DItem [C.MoveTo (toScr a), C.LineTo (toScr b)] Nothing C.FillNonZero (Just st)
  EuPolygon pts mFill mSt ->
    pure $ C.OverlayPath $ C.Path2DItem (polygonCmds (map toScr pts)) mFill C.FillNonZero mSt
  EuCircle c r mFill mSt ->
    pure $ C.OverlayPath $ C.Path2DItem (circleCmds (toScr c) (r * uScale)) mFill C.FillNonZero mSt
  EuSemicircle c s st ->
    pure $ C.OverlayPath $ C.Path2DItem (semicircleCmds (toScr c) (toScr s)) Nothing C.FillNonZero (Just st)
  EuFillEvenOdd col kids ->
    let toSubpath kid = case kid of
          EuPolygon pts _ _ -> polygonCmds (map toScr pts)
          EuCircle c r _ _ -> circleCmds (toScr c) (r * uScale)
          EuSemicircle c stPt _ -> semicircleCmds (toScr c) (toScr stPt) ++ [C.ClosePath]
          _ -> []
    in pure $ C.OverlayPath $ C.Path2DItem (concatMap toSubpath kids) (Just col) C.FillEvenOdd Nothing
  EuClipped c r isOut children -> do
    childNodes <- mapM (emitItem vw vh uScale toScr) children
    let circ = circleCmds (toScr c) (r * uScale)
        clipPath = if isOut
                     then polygonCmds [(0, 0), (vw, 0), (vw, vh), (0, vh)] ++ circ
                     else circ
        rule = if isOut then C.FillEvenOdd else C.FillNonZero
    pure $ C.OverlayGroup (C.Overlay2DLayer (Just clipPath) rule 1.0 childNodes)
  EuPoint p rPt col hollow ->
    let fillCol = if hollow then Just (rgba 1.0 1.0 1.0 1.0) else Just col
        st      = if hollow then Just (strokeOf col 0.55) else Nothing
    in pure $ C.OverlayPath $ C.Path2DItem (circleCmds (toScr p) rPt) fillCol C.FillNonZero st
  EuRightAngle a v b sz st ->
    let vs@(vx, vy) = toScr v
        (u1x, u1y) = unit2 vs (toScr a)
        (u2x, u2y) = unit2 vs (toScr b)
        p1 = (vx + sz * u1x, vy + sz * u1y)
        p2 = (vx + sz * (u1x + u2x), vy + sz * (u1y + u2y))
        p3 = (vx + sz * u2x, vy + sz * u2y)
    in pure $ C.OverlayPath $ C.Path2DItem [C.MoveTo p1, C.LineTo p2, C.LineTo p3] Nothing C.FillNonZero (Just st)
  EuSegmentMark a b halfLen st ->
    let sa = toScr a
        sb = toScr b
        (mx, my) = midpoint2 sa sb
        (nx, ny) = perp2 (unit2 sa sb)
    in pure $ C.OverlayPath $ C.Path2DItem
         [C.MoveTo (mx - halfLen * nx, my - halfLen * ny), C.LineTo (mx + halfLen * nx, my + halfLen * ny)]
         Nothing C.FillNonZero (Just st)
  EuPoincarePoly pts mFill mSt ->
    pure $ C.OverlayPath $ C.Path2DItem (poincarePolyCmds uScale toScr pts) mFill C.FillNonZero mSt
  EuLabel p pos sc col tex -> do
    a <- C.assetFormula C.FormulaLaTeX (ensureMath tex)
    let (w0, h0) = C.assetSizePt a
        (w, h) = (w0 * sc, h0 * sc)
        (sx, sy) = toScr p
        (dx, dy) = labelOffset pos w h 3.2
    pure $ C.OverlayStamp (C.StampedAsset2D (sx + dx) (sy + dy) w h a (Just col))
  EuCenterLabel p sc col tex -> do
    a <- C.assetFormula C.FormulaLaTeX (ensureMath tex)
    let (w0, h0) = C.assetSizePt a
        (w, h) = (w0 * sc, h0 * sc)
        (sx, sy) = toScr p
    pure $ C.OverlayStamp (C.StampedAsset2D (sx - 0.5 * w) (sy - 0.5 * h) w h a (Just col))
  EuAutoLabel {} ->
    pure $ C.OverlayGroup (C.Overlay2DLayer Nothing C.FillNonZero 1.0 [])

partitionAutoItems :: [EuclidItem] -> ([EuclidItem], [(C.Pt2, Double, C.Color, String)])
partitionAutoItems [] = ([], [])
partitionAutoItems (it : rest) =
  let (regs, autos) = partitionAutoItems rest
  in case it of
       EuAutoLabel p sc col tex -> (regs, (p, sc, col, tex) : autos)
       _                        -> (it : regs, autos)

itemObstacles :: Double -> (C.Pt2 -> C.Pt2) -> EuclidItem -> [Obstacle]
itemObstacles uScale toScr item = case item of
  EuSegment a b _ -> [ObsSegment (toScr a) (toScr b)]
  EuPolygon pts _ (Just _) ->
    let spts = map toScr pts
    in [ObsSegment a b | (a, b) <- zip spts (drop 1 spts ++ take 1 spts)]
  EuCircle c r _ (Just _) -> [ObsCircle (toScr c) (r * uScale)]
  EuSemicircle c s _      -> [ObsCircle (toScr c) (dist2 (toScr c) (toScr s))]
  EuPoint p rPt _ _       -> [ObsPoint (toScr p) rPt]
  EuClipped _ _ _ ch      -> concatMap (itemObstacles uScale toScr) ch
  _                       -> []

emitAutoLabels
  :: Double -> Double -> Double -> (C.Pt2 -> C.Pt2)
  -> [EuclidItem] -> [(C.Pt2, Double, C.Color, String)]
  -> C.Draw [C.OverlayNode]
emitAutoLabels _ _ _ _ _ [] = pure []
emitAutoLabels vw vh uScale toScr regItems specs = do
  let obs = concatMap (itemObstacles uScale toScr) regItems
  measured <- mapM (\(p, sc, col, tex) -> do
    a <- C.assetFormula C.FormulaLaTeX (ensureMath tex)
    let (w0, h0) = C.assetSizePt a
    pure (LabelReq (toScr p) (w0 * sc) (h0 * sc), a, col)) specs
  let reqs   = [r | (r, _, _) <- measured]
      placed = placeLabels vw vh obs reqs
      leaderSt = strokeOf (rgba 0.45 0.48 0.52 0.55) 0.35
      toNodes ((_, a, col), PlacedLabel (Box x0 y0 x1 y1) _ mLead) =
        let stamp = C.OverlayStamp (C.StampedAsset2D x0 y0 (x1 - x0) (y1 - y0) a (Just col))
        in case mLead of
             Nothing       -> [stamp]
             Just (p1, p2) ->
               [ C.OverlayPath (C.Path2DItem [C.MoveTo p1, C.LineTo p2] Nothing C.FillNonZero (Just leaderSt))
               , stamp ]
  pure (concatMap toNodes (zip measured placed))
