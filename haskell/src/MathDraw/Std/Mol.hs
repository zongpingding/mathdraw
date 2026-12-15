module MathDraw.Std.Mol (cylinderBetween) where

import MathDraw.Core

cylinderBetween :: CylinderSpec -> Pt3 -> Pt3 -> Draw Geometry3D
cylinderBetween spec start@(x,y,z) (a,b,c)
  | len > 0 && not (isInfinite len) = do
      let cylinderSpec = spec { cylCenter = (0,0,0), cylZMin = 0, cylZMax = len }
      aligned <- rotateFromTo (0,0,1) (dx/len,dy/len,dz/len) (cylinder cylinderSpec)
      pure (translate3d start aligned)
  | otherwise = drawError (DrawError "INVALID_AXIS" "Expected two distinct finite endpoints")
  where
    (dx,dy,dz) = (a-x,b-y,c-z)
    len = sqrt (dx*dx + dy*dy + dz*dz)
