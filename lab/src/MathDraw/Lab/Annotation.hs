-- Three-stage 2D annotation engine:
--   Stage 1 (Draw): create Asset2D and measure (w, h) via assetSizePt
--   Stage 2 (Pure): deterministic candidate-box placement with obstacle & overlap avoidance
--   Stage 3 (Pure): emit Overlay2DLayer leader lines and StampedAsset2D placements
module MathDraw.Lab.Annotation
  ( Rect2D (..)
  , MeasuredLabel (..)
  , LabelSpec (..)
  , PlacedLabel (..)
  , measureFormula
  , measureText
  , rectsOverlapArea
  , placeLabels
  , renderPlacedLabels
  ) where

import Data.List (minimumBy)
import Data.Ord (comparing)
import qualified MathDraw.Core as C
import MathDraw.Lab.Base (strokeOf)

data Rect2D = Rect2D
  { r2X :: Double
  , r2Y :: Double
  , r2W :: Double
  , r2H :: Double
  } deriving (Show, Eq)

data MeasuredLabel = MeasuredLabel
  { mlAsset    :: C.Asset2D
  , mlWidthPt  :: Double
  , mlHeightPt :: Double
  , mlColor    :: C.Color
  } deriving (Show, Eq)

data LabelSpec = LabelSpec
  { lsAnchor      :: C.Pt2
  , lsMeasured    :: MeasuredLabel
  , lsMinOffsetPt :: Double
  , lsLeader      :: Bool
  } deriving (Show, Eq)

data PlacedLabel = PlacedLabel
  { plRect       :: Rect2D
  , plAnchor     :: C.Pt2
  , plMeasured   :: MeasuredLabel
  , plLeader     :: Bool
  , plHadOverlap :: Bool
  } deriving (Show, Eq)

-- Stage 1a: Create a LaTeX formula asset and measure its physical size in pt.
measureFormula :: C.Color -> String -> C.Draw MeasuredLabel
measureFormula col latex = do
  asset <- C.assetFormula C.FormulaLaTeX latex
  let (w, h) = C.assetSizePt asset
  pure (MeasuredLabel asset w h col)

-- Stage 1b: Create a plain text asset and measure its physical size in pt.
measureText :: Double -> C.Color -> String -> C.Draw MeasuredLabel
measureText ptSize col txt = do
  let spec = C.TextSpec (C.FontSpec C.BundledFont 0 []) (C.ShapingSpec [] Nothing Nothing Nothing) 10
  asset <- C.shapeText (spec { C.textSizePt = ptSize }) txt >>= C.assetGlyphRun col
  let (w, h) = C.assetSizePt asset
  pure (MeasuredLabel asset w h col)

-- Overlap area between two axis-aligned rectangles (0 if disjoint).
rectsOverlapArea :: Rect2D -> Rect2D -> Double
rectsOverlapArea a b =
  let xOverlap = min (r2X a + r2W a) (r2X b + r2W b) - max (r2X a) (r2X b)
      yOverlap = min (r2Y a + r2H a) (r2Y b + r2H b) - max (r2Y a) (r2Y b)
  in if xOverlap > 0.0 && yOverlap > 0.0 then xOverlap * yOverlap else 0.0

expandRect :: Double -> Rect2D -> Rect2D
expandRect pad (Rect2D x y w h) = Rect2D (x - pad) (y - pad) (w + 2.0 * pad) (h + 2.0 * pad)

clampToBounds :: Rect2D -> Rect2D -> Rect2D
clampToBounds bounds (Rect2D x y w h) =
  let maxX = r2X bounds + max 0.0 (r2W bounds - w)
      maxY = r2Y bounds + max 0.0 (r2H bounds - h)
      cx = min maxX (max (r2X bounds) x)
      cy = min maxY (max (r2Y bounds) y)
  in Rect2D cx cy w h

outOfBoundsPenalty :: Rect2D -> Rect2D -> Double
outOfBoundsPenalty bounds r =
  let dxLo = max 0.0 (r2X bounds - r2X r)
      dxHi = max 0.0 ((r2X r + r2W r) - (r2X bounds + r2W bounds))
      dyLo = max 0.0 (r2Y bounds - r2Y r)
      dyHi = max 0.0 ((r2Y r + r2H r) - (r2Y bounds + r2H bounds))
  in (dxLo + dxHi + dyLo + dyHi) * 100.0

-- Fixed deterministic candidate directions (NE, E, SE, N, S, NW, W, SW) at 1.0x and 1.8x offset.
candidateRects :: Rect2D -> LabelSpec -> [(Int, Rect2D, Double)]
candidateRects bounds spec =
  let (ax, ay) = lsAnchor spec
      w = mlWidthPt (lsMeasured spec)
      h = mlHeightPt (lsMeasured spec)
      d1 = max 4.0 (lsMinOffsetPt spec)
      d2 = d1 * 1.85
      rawOffsets d =
        [ (ax + d,           ay + d)           -- NE (Y-up)
        , (ax + d,           ay - 0.5 * h)     -- E
        , (ax + d,           ay - h - d)       -- SE
        , (ax - 0.5 * w,     ay + d)           -- N
        , (ax - 0.5 * w,     ay - h - d)       -- S
        , (ax - w - d,       ay + d)           -- NW
        , (ax - w - d,       ay - 0.5 * h)     -- W
        , (ax - w - d,       ay - h - d)       -- SW
        ]
      allRaw = rawOffsets d1 ++ rawOffsets d2
      mkCand (idx, (rx, ry)) =
        let rawR = Rect2D rx ry w h
            clamped = clampToBounds bounds rawR
            oob = outOfBoundsPenalty bounds rawR
        in (idx, clamped, oob)
  in map mkCand (zip [0 ..] allRaw)

-- Stage 2: Pure deterministic placement avoiding obstacles and previously placed labels.
placeLabels :: Rect2D -> [Rect2D] -> [LabelSpec] -> [PlacedLabel]
placeLabels bounds obstacles specs = reverse (fst (foldl step ([], obstacles) specs))
  where
    step (placed, occ) spec =
      let cands = candidateRects bounds spec
          score (idx, rect, oob) =
            let padded = expandRect 2.0 rect
                ov = sum (map (rectsOverlapArea padded) occ)
            in (ov + oob, idx)
          (_, bestRect, _) = minimumBy (comparing score) cands
          overlapNow = sum (map (rectsOverlapArea (expandRect 1.0 bestRect)) occ) > 1.0e-6
          pl = PlacedLabel bestRect (lsAnchor spec) (lsMeasured spec) (lsLeader spec) overlapNow
      in (pl : placed, expandRect 2.0 bestRect : occ)

nearestPointOnRect :: Rect2D -> C.Pt2 -> C.Pt2
nearestPointOnRect (Rect2D x y w h) (px, py) =
  (min (x + w) (max x px), min (y + h) (max y py))

-- Stage 3: Convert placed labels into leader Path2DItems and StampedAsset2Ds.
renderPlacedLabels :: [PlacedLabel] -> ([C.Path2DItem], [C.StampedAsset2D])
renderPlacedLabels placed = (concatMap mkLeader placed, map mkStamp placed)
  where
    mkStamp pl =
      let r = plRect pl
          m = plMeasured pl
      in C.StampedAsset2D (r2X r) (r2Y r) (r2W r) (r2H r) (mlAsset m) (Just (mlColor m))
    mkLeader pl
      | not (plLeader pl) = []
      | otherwise =
          let anc = plAnchor pl
              tgt = nearestPointOnRect (expandRect 2.0 (plRect pl)) anc
              col = mlColor (plMeasured pl)
              line = C.Path2DItem [C.MoveTo anc, C.LineTo tgt] Nothing C.FillNonZero (Just (strokeOf col 0.65))
              dot = circleDot anc 1.8 col
          in [line, dot]

circleDot :: C.Pt2 -> Double -> C.Color -> C.Path2DItem
circleDot (cx, cy) r col =
  let k = 0.5522847498307936 * r
      cmds =
        [ C.MoveTo (cx + r, cy)
        , C.CubicTo (cx + r, cy + k) (cx + k, cy + r) (cx, cy + r)
        , C.CubicTo (cx - k, cy + r) (cx - r, cy + k) (cx - r, cy)
        , C.CubicTo (cx - r, cy - k) (cx - k, cy - r) (cx, cy - r)
        , C.CubicTo (cx + k, cy - r) (cx + r, cy - k) (cx + r, cy)
        , C.ClosePath
        ]
  in C.Path2DItem cmds (Just col) C.FillNonZero Nothing
