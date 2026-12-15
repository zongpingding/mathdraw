module MathDraw.Std.Layout.Internal where

import Data.Word (Word64)

-- Composable 2D layout tree with all lengths in physical pt.
data Diagram2D
  = Panel2D Word64 Double Double
  | HCat2D [Diagram2D]
  | VCat2D [Diagram2D]
  | StrutX2D Double
  | StrutY2D Double
  deriving (Show, Eq)
