module MathDraw.Std.Color (colorsByArc) where

import MathDraw.Core

-- Each sample uses its cumulative chord distance, not its position in the list.
colorsByArc :: (Double -> Color) -> Curve3DData -> [Color]
colorsByArc f curve = case curveDataPts curve of
  [] -> []
  ps ->
    let dist (x,y,z) (a,b,c) = sqrt ((x-a)*(x-a) + (y-b)*(y-b) + (z-c)*(z-c))
        lengths = scanl (+) 0 (zipWith dist ps (tail ps))
        total = last lengths
    in [f (if total > 0 then s / total else 0) | s <- lengths]
