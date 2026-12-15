module MathDraw.Std.Surfaces
  ( Platonic (..), platonicFaces, platonic, hollowFaces ) where

import Data.List (foldl')
import MathDraw.Core

data Platonic = Tetrahedron | Cube | Octahedron | Dodecahedron | Icosahedron
  deriving (Eq, Show, Enum, Bounded)

platonicFaces :: Platonic -> Double -> ([Pt3], [[Int]])
platonicFaces solid radius =
  let (vertices, faces) = case solid of
        Tetrahedron -> (tetVerts, tetFaces)
        Cube -> (cubeVerts, cubeFaces)
        Octahedron -> (octVerts, octFaces)
        Dodecahedron -> (dodVerts, dodFaces)
        Icosahedron -> (icoVerts, icoFaces)
  in (map (vScale radius . vNorm) vertices, faces)

platonic :: Platonic -> Double -> Draw Geometry3D
platonic solid radius
  | validRadius radius = uncurry polyhedron (platonicFaces solid radius)
  | otherwise = invalid

validRadius :: Double -> Bool
validRadius r = r > 0 && not (isInfinite r)

invalid :: Draw a
invalid = drawError (DrawError "INVALID_SOLID" "Expected a positive finite radius and a hole ratio in (0,1)")

-- All faces are congruent. Triangulate just one annulus in the local XY plane.
hollowFaces :: Platonic -> Double -> Double -> Draw Geometry3D
hollowFaces solid radius ratio
  | not (validRadius radius && ratio > 0 && ratio < 1) = invalid
  | otherwise = do
      let (vertices, faces) = platonicFaces solid radius
          face = map (vertices !!)
          first = face (head faces)
          (c,x,y,_) = basis first
          local p = (dot (vSub p c) x, dot (vSub p c) y)
          outer = map local first
          hole = [(ratio*u, ratio*v) | (u,v) <- outer]
      proto <- polygonWithHoles (ProfileRegion outer [hole])
      instancedMesh proto [(matrix (basis (face indices)), Nothing) | indices <- faces]
  where
    dot (a,b,c) (d,e,f) = a*d+b*e+c*f
    cross (a,b,c) (d,e,f) = (b*f-c*e, c*d-a*f, a*e-b*d)
    basis pts =
      let c = vScale (1 / fromIntegral (length pts)) (foldl' vAdd (0,0,0) pts)
          x = vNorm (vSub (head pts) c)
          z = vNorm c
      in (c,x,cross z x,z)
    matrix ((a,b,c),(d,e,f),(g,h,i),(j,k,l)) = [d,e,f,0,g,h,i,0,j,k,l,0,a,b,c,1]

vAdd, vSub :: Vec3 -> Vec3 -> Vec3
vAdd (x1, y1, z1) (x2, y2, z2) = (x1 + x2, y1 + y2, z1 + z2)
vSub (x1, y1, z1) (x2, y2, z2) = (x1 - x2, y1 - y2, z1 - z2)

vScale :: Double -> Vec3 -> Vec3
vScale s (x, y, z) = (s * x, s * y, s * z)

vNorm :: Vec3 -> Vec3
vNorm (x, y, z) =
  let l = sqrt (x*x + y*y + z*z)
  in (x / l, y / l, z / l)

-- 1. Cube (6 quad faces, outward CCW)
cubeVerts :: [Pt3]
cubeVerts =
  [ (-1, -1, -1), ( 1, -1, -1), ( 1,  1, -1), (-1,  1, -1)
  , (-1, -1,  1), ( 1, -1,  1), ( 1,  1,  1), (-1,  1,  1)
  ]
cubeFaces :: [[Int]]
cubeFaces =
  [ [0, 3, 2, 1], [4, 5, 6, 7]
  , [0, 1, 5, 4], [2, 3, 7, 6]
  , [1, 2, 6, 5], [3, 0, 4, 7]
  ]

-- 2. Regular Tetrahedron (apex pointing straight up along +Z)
tetVerts :: [Pt3]
tetVerts =
  let zBot = -1.0 / 3.0
      rBot = sqrt (8.0 / 9.0)
      a0   = pi / 6.0
  in [ (0.0, 0.0, 1.0)
     , (rBot * cos a0,                 rBot * sin a0,                 zBot)
     , (rBot * cos (a0 + 2.0*pi/3.0),  rBot * sin (a0 + 2.0*pi/3.0),  zBot)
     , (rBot * cos (a0 + 4.0*pi/3.0),  rBot * sin (a0 + 4.0*pi/3.0),  zBot)
     ]
tetFaces :: [[Int]]
tetFaces = [[0, 1, 2], [0, 2, 3], [0, 3, 1], [1, 3, 2]]

-- 3. Regular Octahedron
octVerts :: [Pt3]
octVerts = [(1,0,0), (-1,0,0), (0,1,0), (0,-1,0), (0,0,1), (0,0,-1)]
octFaces :: [[Int]]
octFaces =
  [ [4, 0, 2], [4, 2, 1], [4, 1, 3], [4, 3, 0]
  , [5, 2, 0], [5, 1, 2], [5, 3, 1], [5, 0, 3]
  ]

-- 4. Regular Icosahedron
icoVerts :: [Pt3]
icoVerts =
  let phi = (1.0 + sqrt 5.0) / 2.0
  in [ (-1,  phi, 0), ( 1,  phi, 0), (-1, -phi, 0), ( 1, -phi, 0)
     , ( 0, -1,  phi), ( 0,  1,  phi), ( 0, -1, -phi), ( 0,  1, -phi)
     , ( phi, 0, -1), ( phi, 0,  1), (-phi, 0, -1), (-phi, 0,  1)
     ]
icoFaces :: [[Int]]
icoFaces =
  [ [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11]
  , [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8]
  , [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9]
  , [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1]
  ]

-- 5. Regular Dodecahedron (dual of icosahedron)
dodVerts :: [Pt3]
dodVerts =
  [ vNorm (foldl' vAdd (0, 0, 0) [icoVerts !! i | i <- f])
  | f <- icoFaces
  ]

dodFaces :: [[Int]]
dodFaces =
  [ let v = vNorm (icoVerts !! vi)
        inc = [fi | (fi, f) <- zip [0..] icoFaces, vi `elem` f]
        ref = if abs (let (_,_,z) = v in z) < 0.9 then (0,0,1) else (1,0,0)
        cross3 (a1,a2,a3) (b1,b2,b3) = (a2*b3-a3*b2, a3*b1-a1*b3, a1*b2-a2*b1)
        dot3   (a1,a2,a3) (b1,b2,b3) = a1*b1 + a2*b2 + a3*b3
        e1 = vNorm (cross3 ref v)
        e2 = cross3 v e1
        ang fi =
          let d = vSub (dodVerts !! fi) v
          in atan2 (dot3 d e2) (dot3 d e1)
        insertByA x [] = [x]
        insertByA x (y:ys) = if ang x <= ang y then x : y : ys else y : insertByA x ys
    in foldr insertByA [] inc
  | vi <- [0 .. 11]
  ]
