module MathDraw.Std.Hyperbolic (hyperboloidPoint, poincareDisk) where

import MathDraw.Core (Pt2, Pt3)

-- Polar coordinates on the unit hyperboloid and its conformal disk.
hyperboloidPoint :: Double -> Double -> Pt3
hyperboloidPoint distance angle = (sinh distance * cos angle, sinh distance * sin angle, cosh distance)

poincareDisk :: Double -> Double -> Pt2
poincareDisk distance angle = (r * cos angle, r * sin angle)
  where r = tanh (distance / 2)
