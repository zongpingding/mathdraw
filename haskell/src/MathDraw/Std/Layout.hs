module MathDraw.Std.Layout
  ( Diagram2D (..)
  , Viewport (..)
  , viewport
  , mm
  , cm
  , strutX
  , strutY
  , (|||)
  , (===)
  , hcat
  , vcat
  , grid
  ) where

import Data.Word (Word64)

infixl 6 |||
infixl 5 ===

-- Physical typesetting viewport dimensions in PostScript pt.
data Viewport = Viewport
  { vpWidthPt  :: Double
  , vpHeightPt :: Double
  } deriving (Show, Eq)

viewport :: Double -> Double -> Viewport
viewport = Viewport

-- Converts millimeters to physical PostScript points (pt).
mm :: Double -> Double
mm x = x * 2.83464567

-- Converts centimeters to physical PostScript points (pt).
cm :: Double -> Double
cm x = x * 28.3464567

-- Composable 2D layout tree with all lengths in physical pt.
data Diagram2D
  = Panel2D Word64 Double Double
  | HCat2D [Diagram2D]
  | VCat2D [Diagram2D]
  | StrutX2D Double
  | StrutY2D Double
  deriving (Show, Eq)

strutX :: Double -> Diagram2D
strutX = StrutX2D

strutY :: Double -> Diagram2D
strutY = StrutY2D

(|||) :: Diagram2D -> Diagram2D -> Diagram2D
HCat2D xs ||| HCat2D ys = HCat2D (xs ++ ys)
HCat2D xs ||| y         = HCat2D (xs ++ [y])
x         ||| HCat2D ys = HCat2D (x : ys)
x         ||| y         = HCat2D [x, y]

(===) :: Diagram2D -> Diagram2D -> Diagram2D
VCat2D xs === VCat2D ys = VCat2D (xs ++ ys)
VCat2D xs === y         = VCat2D (xs ++ [y])
x         === VCat2D ys = VCat2D (x : ys)
x         === y         = VCat2D [x, y]

hcat :: [Diagram2D] -> Diagram2D
hcat = HCat2D

vcat :: [Diagram2D] -> Diagram2D
vcat = VCat2D

-- Arranges rows of diagrams with uniform horizontal and vertical pt spacing.
grid :: Double -> Double -> [[Diagram2D]] -> Diagram2D
grid gapX gapY rows =
  let joinRow []     = StrutX2D 0.0
      joinRow [x]    = x
      joinRow (x:xs) = x ||| strutX gapX ||| joinRow xs
      joinCol []     = StrutY2D 0.0
      joinCol [r]    = r
      joinCol (r:rs) = r === strutY gapY === joinCol rs
  in joinCol (map joinRow rows)
