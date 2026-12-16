-- Core physical-pt 2D box model (analogous to TeX \hbox, \vbox, \kern).
module MathDraw.Core.Layout
  ( Viewport (..)
  , Box2D (..)
  , hcat
  , vcat
  , strutX
  , strutY
  ) where

import Data.Word (Word64)

-- Physical typesetting viewport dimensions in PostScript pt.
data Viewport = Viewport
  { vpWidthPt  :: Double
  , vpHeightPt :: Double
  } deriving (Show, Eq)

-- Composable 2D layout tree of rendered panels and fixed physical struts.
data Box2D
  = Panel2D Word64 Double Double
  | HCat2D [Box2D]
  | VCat2D [Box2D]
  | StrutX2D Double
  | StrutY2D Double
  deriving (Show, Eq)

hcat :: [Box2D] -> Box2D
hcat = HCat2D

vcat :: [Box2D] -> Box2D
vcat = VCat2D

strutX :: Double -> Box2D
strutX = StrutX2D

strutY :: Double -> Box2D
strutY = StrutY2D
