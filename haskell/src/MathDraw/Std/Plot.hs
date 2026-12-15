module MathDraw.Std.Plot (polyline3d) where

import Data.List (group)
import MathDraw.Core

-- Repeat the first point at the end to close a polyline.
polyline3d :: [Pt3] -> Curve3DData
polyline3d = curve3dFromPts . map head . group
