-- Internal column-major 4x4 matrix and 3D vector algebra.
-- Column-vector convention: applying transform A then B is matMul B A.
module MathDraw.Lab.Internal.Mat4
  ( matIdentity
  , matTranslate
  , matScale
  , matRotateX
  , matRotateY
  , matRotateZ
  , matRotateAxis
  , matMirrorPlane
  , matMul
  , isFiniteMat4
  , det3
  , applyMat4Point
  , dot3
  , cross3
  , norm3
  , normalize3
  , sub3
  , add3
  , scaleVec3
  ) where

import qualified MathDraw.Core as C

isFinite :: Double -> Bool
isFinite x = not (isNaN x || isInfinite x)

isFiniteMat4 :: C.Mat4 -> Bool
isFiniteMat4 m = length m == 16 && all isFinite m

matIdentity :: C.Mat4
matIdentity =
  [ 1, 0, 0, 0
  , 0, 1, 0, 0
  , 0, 0, 1, 0
  , 0, 0, 0, 1
  ]

matTranslate :: C.Vec3 -> C.Mat4
matTranslate (tx, ty, tz) =
  [ 1,  0,  0,  0
  , 0,  1,  0,  0
  , 0,  0,  1,  0
  , tx, ty, tz, 1
  ]

matScale :: C.Vec3 -> C.Mat4
matScale (sx, sy, sz) =
  [ sx, 0,  0,  0
  , 0,  sy, 0,  0
  , 0,  0,  sz, 0
  , 0,  0,  0,  1
  ]

matRotateX :: Double -> C.Mat4
matRotateX a =
  let c = cos a
      s = sin a
  in [ 1, 0,  0, 0
     , 0, c,  s, 0
     , 0, -s, c, 0
     , 0, 0,  0, 1
     ]

matRotateY :: Double -> C.Mat4
matRotateY a =
  let c = cos a
      s = sin a
  in [ c, 0, -s, 0
     , 0, 1,  0, 0
     , s, 0,  c, 0
     , 0, 0,  0, 1
     ]

matRotateZ :: Double -> C.Mat4
matRotateZ a =
  let c = cos a
      s = sin a
  in [ c,  s, 0, 0
     , -s, c, 0, 0
     , 0,  0, 1, 0
     , 0,  0, 0, 1
     ]

-- Rodrigues rotation around an arbitrary axis (radians).
matRotateAxis :: C.Vec3 -> Double -> C.Mat4
matRotateAxis axis angle =
  let (ux, uy, uz) = normalize3 axis
      c = cos angle
      s = sin angle
      t = 1.0 - c
  in [ t*ux*ux + c,      t*ux*uy + s*uz, t*ux*uz - s*uy, 0
     , t*ux*uy - s*uz,   t*uy*uy + c,    t*uy*uz + s*ux, 0
     , t*ux*uz + s*uy,   t*uy*uz - s*ux, t*uz*uz + c,    0
     , 0,                0,              0,              1
     ]

-- Householder reflection across a plane through the origin with normal n.
matMirrorPlane :: C.Vec3 -> C.Mat4
matMirrorPlane n =
  let (nx, ny, nz) = normalize3 n
  in [ 1 - 2*nx*nx, -2*nx*ny,    -2*nx*nz,    0
     , -2*nx*ny,    1 - 2*ny*ny, -2*ny*nz,    0
     , -2*nx*nz,    -2*ny*nz,    1 - 2*nz*nz, 0
     , 0,           0,           0,           1
     ]

-- Column-major matrix product C = A * B.
matMul :: C.Mat4 -> C.Mat4 -> C.Mat4
matMul a b =
  [ sum [elemAt a row k * elemAt b k col | k <- [0 .. 3]]
  | col <- [0 .. 3]
  , row <- [0 .. 3]
  ]
  where
    elemAt m r c = m !! (c * 4 + r)

-- Determinant of the upper-left 3x3 linear block.
det3 :: C.Mat4 -> Double
det3 m =
  let e r c = m !! (c * 4 + r)
  in e 0 0 * (e 1 1 * e 2 2 - e 1 2 * e 2 1)
   - e 0 1 * (e 1 0 * e 2 2 - e 1 2 * e 2 0)
   + e 0 2 * (e 1 0 * e 2 1 - e 1 1 * e 2 0)

applyMat4Point :: C.Mat4 -> C.Pt3 -> C.Pt3
applyMat4Point m (x, y, z) =
  let e r c = m !! (c * 4 + r)
  in ( e 0 0 * x + e 0 1 * y + e 0 2 * z + e 0 3
     , e 1 0 * x + e 1 1 * y + e 1 2 * z + e 1 3
     , e 2 0 * x + e 2 1 * y + e 2 2 * z + e 2 3
     )

dot3 :: C.Vec3 -> C.Vec3 -> Double
dot3 (x0, y0, z0) (x1, y1, z1) = x0 * x1 + y0 * y1 + z0 * z1

cross3 :: C.Vec3 -> C.Vec3 -> C.Vec3
cross3 (x0, y0, z0) (x1, y1, z1) =
  (y0 * z1 - z0 * y1, z0 * x1 - x0 * z1, x0 * y1 - y0 * x1)

norm3 :: C.Vec3 -> Double
norm3 v = sqrt (dot3 v v)

normalize3 :: C.Vec3 -> C.Vec3
normalize3 v@(x, y, z) =
  let l = norm3 v
  in if l <= 1.0e-12 then (0.0, 0.0, 1.0) else (x / l, y / l, z / l)

sub3 :: C.Pt3 -> C.Pt3 -> C.Vec3
sub3 (x0, y0, z0) (x1, y1, z1) = (x0 - x1, y0 - y1, z0 - z1)

add3 :: C.Pt3 -> C.Vec3 -> C.Pt3
add3 (x0, y0, z0) (x1, y1, z1) = (x0 + x1, y0 + y1, z0 + z1)

scaleVec3 :: Double -> C.Vec3 -> C.Vec3
scaleVec3 s (x, y, z) = (s * x, s * y, s * z)
