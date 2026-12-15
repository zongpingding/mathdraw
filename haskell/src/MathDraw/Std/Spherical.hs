module MathDraw.Std.Spherical (spherePoint) where

import MathDraw.Core (Pt3)

-- Longitude and latitude in radians, with north along +Z.
spherePoint :: Double -> Double -> Double -> Pt3
spherePoint r lon lat = (r * cos lat * cos lon, r * cos lat * sin lon, r * sin lat)
