-- Pure and monadic multi-panel layout combinators over Core Box2D.
module MathDraw.Lab.Layout
  ( hstack
  , vstack
  , hstackSep
  , vstackSep
  , hstackM
  , vstackM
  , hstackSepM
  , vstackSepM
  , gridM
  , gridSepM
  ) where

import Data.List (intersperse)
import GHC.Stack (HasCallStack)
import qualified MathDraw.Core as C
import MathDraw.Lab.Base (Figure, labError, panelScope)

-- Pure horizontal concatenation of rendered boxes.
hstack :: [C.Box2D] -> C.Box2D
hstack = C.hcat

-- Pure vertical concatenation of rendered boxes.
vstack :: [C.Box2D] -> C.Box2D
vstack = C.vcat

-- Pure horizontal concatenation with a fixed physical gap in pt.
hstackSep :: Double -> [C.Box2D] -> C.Box2D
hstackSep gap boxes
  | gap <= 0.0 = C.hcat boxes
  | otherwise  = C.hcat (intersperse (C.strutX gap) boxes)

-- Pure vertical concatenation with a fixed physical gap in pt.
vstackSep :: Double -> [C.Box2D] -> C.Box2D
vstackSep gap boxes
  | gap <= 0.0 = C.vcat boxes
  | otherwise  = C.vcat (intersperse (C.strutY gap) boxes)

-- Monadic horizontal stack; each child runs in panelScope to transfer resources.
hstackM :: [Figure] -> Figure
hstackM fs = hstack <$> traverse panelScope fs

-- Monadic vertical stack; each child runs in panelScope.
vstackM :: [Figure] -> Figure
vstackM fs = vstack <$> traverse panelScope fs

-- Monadic horizontal stack with fixed pt gap.
hstackSepM :: Double -> [Figure] -> Figure
hstackSepM gap fs = hstackSep gap <$> traverse panelScope fs

-- Monadic vertical stack with fixed pt gap.
vstackSepM :: Double -> [Figure] -> Figure
vstackSepM gap fs = vstackSep gap <$> traverse panelScope fs

-- Arrange figures into rows of cols columns with zero gap.
gridM :: HasCallStack => Int -> [Figure] -> Figure
gridM cols = gridSepM cols 0.0 0.0

-- Arrange figures into rows of cols columns with horizontal and vertical gaps (pt).
gridSepM :: HasCallStack => Int -> Double -> Double -> [Figure] -> Figure
gridSepM cols hGap vGap fs
  | cols <= 0 = labError "LAB_INVALID_GRID" "grid columns must be > 0"
  | null fs   = labError "LAB_EMPTY_GRID" "grid requires at least one panel"
  | otherwise = do
      boxes <- traverse panelScope fs
      let rows = chunksOf cols boxes
      pure (vstackSep vGap (map (hstackSep hGap) rows))

chunksOf :: Int -> [a] -> [[a]]
chunksOf _ [] = []
chunksOf n xs =
  let (h, t) = splitAt n xs
  in h : chunksOf n t
