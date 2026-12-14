module MathDraw.Core.Geometry where

import MathDraw.Core.Dual (Dual, evalWithDeriv)
import qualified MathDraw.Core.Tolerance as Tol
import MathDraw.Core.Types

circle2d :: Double -> Int -> Profile2D
circle2d r segs =
  let n = max 6 segs
      pts = [ let a = (fromIntegral i / fromIntegral n) * 2.0 * pi
              in (r * cos a, r * sin a)
            | i <- [0 .. n - 1]
            ]
  in ClosedProfile pts

arc2d :: Double -> Double -> Double -> Int -> Profile2D
arc2d r startRad endRad segs =
  let n = max 2 segs
      pts = [ let a = startRad + (fromIntegral i / fromIntegral n) * (endRad - startRad)
              in (r * cos a, r * sin a)
            | i <- [0 .. n]
            ]
  in OpenProfile pts


forcePt3 :: Pt3 -> Pt3
forcePt3 p@(x, y, z) = x `seq` y `seq` z `seq` p

forcePt3List :: [Pt3] -> [Pt3]
forcePt3List [] = []
forcePt3List (p:ps) =
  let p' = forcePt3 p
      ps' = forcePt3List ps
  in p' `seq` ps' `seq` (p' : ps')

curve3d :: (Dual -> (Dual, Dual, Dual)) -> (Double, Double) -> Int -> Curve3DData
curve3d f (t0, t1) steps =
  let n = max 2 steps
      samples = [ let t = t0 + (fromIntegral i / fromIntegral n) * (t1 - t0)
                  in evalWithDeriv f t
                | i <- [0 .. n]
                ]
      pts = forcePt3List (map fst samples)
      tangs = forcePt3List (map snd samples)
  in pts `seq` tangs `seq` Curve3DData pts tangs

curve3dNum :: (Double -> Pt3) -> (Double, Double) -> Int -> Curve3DData
curve3dNum f (t0, t1) steps =
  let n = max 2 steps
      pts = forcePt3List
              [ let t = t0 + (fromIntegral i / fromIntegral n) * (t1 - t0)
                in f t
              | i <- [0 .. n]
              ]
      dt = (t1 - t0) / fromIntegral n
      diff h (x,y,z) (u,v,w)
        | h == 0 = (0,0,0)
        | otherwise = ((u-x)/h, (v-y)/h, (w-z)/h)
      tangents = case pts of
        a:b:_ -> diff dt a b : zipWith (diff (2*dt)) pts (drop 2 pts)
                 ++ [diff dt (pts !! (n-1)) (last pts)]
        _ -> []
      strictTangents = forcePt3List tangents
  in pts `seq` strictTangents `seq` Curve3DData pts strictTangents

curve3dFromPts :: [Pt3] -> Curve3DData
curve3dFromPts pts = Curve3DData pts []


planeZ :: Double -> Plane3D
planeZ z = (0.0, 0.0, 1.0, -z)

planeXY :: Double -> Plane3D
planeXY z = (0.0, 0.0, 1.0, -z)

planeXZ :: Double -> Plane3D
planeXZ y = (0.0, 1.0, 0.0, -y)

planeYZ :: Double -> Plane3D
planeYZ x = (1.0, 0.0, 0.0, -x)

planeFromPointNormal :: Pt3 -> Vec3 -> Plane3D
planeFromPointNormal (px, py, pz) (nx, ny, nz) =
  (nx, ny, nz, -(nx * px + ny * py + nz * pz))

planeFromPoints :: Pt3 -> Pt3 -> Pt3 -> Plane3D
planeFromPoints (x0, y0, z0) (x1, y1, z1) (x2, y2, z2) =
  let ux = x1 - x0; uy = y1 - y0; uz = z1 - z0
      vx = x2 - x0; vy = y2 - y0; vz = z2 - z0
      nx = uy * vz - uz * vy
      ny = uz * vx - ux * vz
      nz = ux * vy - uy * vx
  in planeFromPointNormal (x0, y0, z0) (nx, ny, nz)

projectPointAlong :: Plane3D -> Vec3 -> Pt3 -> Either String Pt3
projectPointAlong (a, b, c, d) (dx, dy, dz) (px, py, pz) =
  let nLen = sqrt (a * a + b * b + c * c)
      dLen = sqrt (dx * dx + dy * dy + dz * dz)
  in if nLen < Tol.directionLengthMin || dLen < Tol.directionLengthMin
       then Left "plane normal or projection direction is zero"
       else
         let nx = a / nLen; ny = b / nLen; nz = c / nLen; dn = d / nLen
             ux = dx / dLen; uy = dy / dLen; uz = dz / dLen
             denom = nx * ux + ny * uy + nz * uz
         in if abs denom < Tol.parallelDotEps
              then Left "projection direction is parallel to target plane"
              else
                let t = -(nx * px + ny * py + nz * pz + dn) / denom
                in Right (px + t * ux, py + t * uy, pz + t * uz)

-- Pure orthogonal projection of a 3D curve onto an arbitrary plane.
projectCurveOntoPlane :: Plane3D -> Curve3DData -> Curve3DData
projectCurveOntoPlane pl@(a, b, c, _) curve =
  let projectOne p = either (const p) id (projectPointAlong pl (a, b, c) p)
  in Curve3DData (map projectOne (curveDataPts curve)) []

-- Oblique projection of a 3D curve along a direction vector onto an arbitrary plane.
projectCurveAlong :: Plane3D -> Vec3 -> Curve3DData -> Draw Curve3DData
projectCurveAlong pl dir curve =
  case mapM (projectPointAlong pl dir) (curveDataPts curve) of
    Left msg  -> Draw (\_ -> pure (Left (DrawError "DEGENERATE_PROJECTION" msg)))
    Right pts -> pure (Curve3DData pts [])

-- Safe branch extraction without partial head.
firstBranch :: [Curve3DData] -> Draw Curve3DData
firstBranch (b : _) = pure b
firstBranch []      = Draw (\_ -> pure (Left (DrawError "EMPTY_BRANCHES" "no intersection curve branch found")))

requireSingleBranch :: [Curve3DData] -> Draw Curve3DData
requireSingleBranch [b] = pure b
requireSingleBranch xs  =
  let msg = "expected exactly 1 branch, found " ++ show (length xs)
  in Draw (\_ -> pure (Left (DrawError "BRANCH_COUNT_MISMATCH" msg)))

quatIdentity :: Quat
quatIdentity = Quat 1.0 0.0 0.0 0.0

quatNormalize :: Quat -> Quat
quatNormalize (Quat w x y z) =
  let n = sqrt (w * w + x * x + y * y + z * z)
  in if n < Tol.quaternionNormMin then quatIdentity else Quat (w / n) (x / n) (y / n) (z / n)

quatMul :: Quat -> Quat -> Quat
quatMul (Quat w1 x1 y1 z1) (Quat w2 x2 y2 z2) = quatNormalize $ Quat
  (w1 * w2 - x1 * x2 - y1 * y2 - z1 * z2)
  (w1 * x2 + x1 * w2 + y1 * z2 - z1 * y2)
  (w1 * y2 - x1 * z2 + y1 * w2 + z1 * x2)
  (w1 * z2 + x1 * y2 - y1 * x2 + z1 * w2)

quatAxisAngle :: Vec3 -> Double -> Quat
quatAxisAngle (ax, ay, az) rad =
  let n = sqrt (ax * ax + ay * ay + az * az)
      half = 0.5 * rad
      s = sin half
  in if n < Tol.directionLengthMin
     then quatIdentity
     else quatNormalize (Quat (cos half) ((ax / n) * s) ((ay / n) * s) ((az / n) * s))

quatFromTo :: Vec3 -> Vec3 -> Quat
quatFromTo (x1, y1, z1) (x2, y2, z2) =
  let n1 = sqrt (x1 * x1 + y1 * y1 + z1 * z1)
      n2 = sqrt (x2 * x2 + y2 * y2 + z2 * z2)
      (ax, ay, az) = (x1 / max Tol.directionLengthMin n1, y1 / max Tol.directionLengthMin n1, z1 / max Tol.directionLengthMin n1)
      (bx, by, bz) = (x2 / max Tol.directionLengthMin n2, y2 / max Tol.directionLengthMin n2, z2 / max Tol.directionLengthMin n2)
      d = ax * bx + ay * by + az * bz
      cx = ay * bz - az * by
      cy = az * bx - ax * bz
      cz = ax * by - ay * bx
  in if d < -0.999999
     then let ortho = if abs ax < 0.9 then (1.0, 0.0, 0.0) else (0.0, 1.0, 0.0)
              (ox, oy, oz) = ortho
              px = ay * oz - az * oy
              py = az * ox - ax * oz
              pz = ax * oy - ay * ox
          in quatAxisAngle (px, py, pz) pi
     else quatNormalize (Quat (1.0 + d) cx cy cz)

quatToMat4Cols :: Quat -> [Double]
quatToMat4Cols q =
  let Quat w x y z = quatNormalize q
      xx = x * x; yy = y * y; zz = z * z
      xy = x * y; xz = x * z; yz = y * z
      wx = w * x; wy = w * y; wz = w * z
  in [ 1.0 - 2.0 * (yy + zz), 2.0 * (xy + wz),       2.0 * (xz - wy),       0.0
     , 2.0 * (xy - wz),       1.0 - 2.0 * (xx + zz), 2.0 * (yz + wx),       0.0
     , 2.0 * (xz + wy),       2.0 * (yz - wx),       1.0 - 2.0 * (xx + yy), 0.0
     , 0.0,                   0.0,                   0.0,                   1.0
     ]


translateToMat4Cols :: Vec3 -> [Double]
translateToMat4Cols (tx, ty, tz) =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , tx,  ty,  tz,  1.0
  ]

scaleToMat4Cols :: Vec3 -> [Double]
scaleToMat4Cols (sx, sy, sz) =
  [ sx,  0.0, 0.0, 0.0
  , 0.0, sy,  0.0, 0.0
  , 0.0, 0.0, sz,  0.0
  , 0.0, 0.0, 0.0, 1.0
  ]


segment3d :: Pt3 -> Pt3 -> Curve3DData
segment3d p0 p1 = curve3dFromPts [p0, p1]

evalCurveAtArc :: Double -> Curve3DData -> Pt3
evalCurveAtArc frac c = case curveDataPts c of
  [] -> (0.0, 0.0, 0.0)
  [p] -> p
  _ ->
    let segLens = zipWith dist3 (curveDataPts c) (tail (curveDataPts c))
        total = sum segLens
        target = max 0.0 (min 1.0 frac) * total
        walk _ [p] = p
        walk remD (p:q:rest) =
          let d = dist3 p q
          in if d < Tol.arcLengthMin
             then walk remD (q:rest)
             else if remD <= d
               then lerp3 p q (remD / d)
               else walk (remD - d) (q:rest)
        walk _ [] = (0.0, 0.0, 0.0)
    in walk target (curveDataPts c)
  where
    dist3 (x1, y1, z1) (x2, y2, z2) =
      sqrt ((x2 - x1) * (x2 - x1) + (y2 - y1) * (y2 - y1) + (z2 - z1) * (z2 - z1))
    lerp3 (x1, y1, z1) (x2, y2, z2) t =
      (x1 + t * (x2 - x1), y1 + t * (y2 - y1), z1 + t * (z2 - z1))

mat4FromPosDirScale :: Pt3 -> Vec3 -> Double -> [Double]
mat4FromPosDirScale (px, py, pz) (dx, dy, dz) s =
  let dLen = sqrt (dx * dx + dy * dy + dz * dz)
      (zx, zy, zz) = if dLen > Tol.directionLengthMin then (dx / dLen, dy / dLen, dz / dLen) else (0.0, 0.0, 1.0)
      (refX, refY, refZ) = if abs zz < 0.9 then (0.0, 0.0, 1.0) else (1.0, 0.0, 0.0)
      ux0 = refY * zz - refZ * zy
      uy0 = refZ * zx - refX * zz
      uz0 = refX * zy - refY * zx
      uLen = sqrt (ux0 * ux0 + uy0 * uy0 + uz0 * uz0)
      (ux, uy, uz) = if uLen > Tol.directionLengthMin then (ux0 / uLen, uy0 / uLen, uz0 / uLen) else (1.0, 0.0, 0.0)
      vx = zy * uz - zz * uy
      vy = zz * ux - zx * uz
      vz = zx * uy - zy * ux
  in [ ux * s, uy * s, uz * s, 0.0
     , vx * s, vy * s, vz * s, 0.0
     , zx * s, zy * s, zz * s, 0.0
     , px,     py,     pz,     1.0
     ]


evalCurveTangent :: Double -> Curve3DData -> Vec3
evalCurveTangent frac c = case curveDataPts c of
  [] -> (1.0, 0.0, 0.0)
  [_] -> (1.0, 0.0, 0.0)
  pts ->
    let segLens = zipWith dist3 pts (tail pts)
        total = sum segLens
        target = max 0.0 (min 1.0 frac) * total
        walk [p, q] _ = norm3 (sub3 q p)
        walk (p:q:rest) remD =
          let d = dist3 p q
          in if d < Tol.arcLengthMin
             then walk (q:rest) remD
             else if remD <= d
               then norm3 (sub3 q p)
               else walk (q:rest) (remD - d)
        walk _ _ = (1.0, 0.0, 0.0)
    in walk pts target
  where
    sub3 (x1, y1, z1) (x2, y2, z2) = (x1 - x2, y1 - y2, z1 - z2)
    dist3 a b = let (x, y, z) = sub3 a b in sqrt (x * x + y * y + z * z)
    norm3 (x, y, z) =
      let l = sqrt (x * x + y * y + z * z)
      in if l > Tol.arcLengthMin then (x / l, y / l, z / l) else (1.0, 0.0, 0.0)

evalCurveFrame :: Double -> Curve3DData -> (Pt3, Vec3, Vec3, Vec3)
evalCurveFrame frac c =
  let p = evalCurveAtArc frac c
      t = evalCurveTangent frac c
      tPrev = evalCurveTangent (max 0.0 (frac - 0.015)) c
      tNext = evalCurveTangent (min 1.0 (frac + 0.015)) c
      dtRaw = sub3 tNext tPrev
      (tx, ty, tz) = t
      dtDot = dot3 dtRaw t
      dt = sub3 dtRaw (tx * dtDot, ty * dtDot, tz * dtDot)
      dtLen = len3 dt
      n = if dtLen > Tol.tangentChangeMin
          then norm3 dt
          else let ref = if abs tz < 0.9 then (0.0, 0.0, 1.0) else (1.0, 0.0, 0.0)
               in norm3 (cross3 ref t)
      b = norm3 (cross3 t n)
  in (p, (tx, ty, tz), n, b)
  where
    dot3 (ax, ay, az) (bx, by, bz) = ax * bx + ay * by + az * bz
    sub3 (x1, y1, z1) (x2, y2, z2) = (x1 - x2, y1 - y2, z1 - z2)
    len3 (x, y, z) = sqrt (x * x + y * y + z * z)
    norm3 v = let l = len3 v in if l > Tol.directionLengthMin then (fst3 v / l, snd3 v / l, trd3 v / l) else (0.0, 0.0, 1.0)
    fst3 (x, _, _) = x
    snd3 (_, y, _) = y
    trd3 (_, _, z) = z
    cross3 (ax, ay, az) (bx, by, bz) = (ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx)


evalColormapHs :: Colormap -> Double -> Color
evalColormapHs pal tIn =
  let t = max 0.0 (min 1.0 tIn)
      stops = case pal of
        Viridis ->
          [ (0.267, 0.005, 0.329), (0.230, 0.322, 0.546), (0.128, 0.567, 0.551)
          , (0.369, 0.789, 0.383), (0.993, 0.906, 0.144) ]
        Plasma ->
          [ (0.050, 0.030, 0.528), (0.494, 0.012, 0.658), (0.798, 0.280, 0.470)
          , (0.973, 0.586, 0.254), (0.940, 0.975, 0.131) ]
        CoolWarm ->
          [ (0.230, 0.299, 0.754), (0.553, 0.690, 0.996), (0.865, 0.865, 0.865)
          , (0.958, 0.605, 0.482), (0.706, 0.016, 0.150) ]
        Turbo ->
          [ (0.190, 0.072, 0.232), (0.160, 0.733, 0.925), (0.482, 0.955, 0.355)
          , (0.985, 0.720, 0.130), (0.480, 0.016, 0.012) ]
      scaled = t * 4.0
      i0 = min 3 (floor scaled :: Int)
      f  = scaled - fromIntegral i0
      (r0, g0, b0) = stops !! i0
      (r1, g1, b1) = stops !! (i0 + 1)
  in rgb (r0 + (r1 - r0) * f) (g0 + (g1 - g0) * f) (b0 + (b1 - b0) * f)

-- | Renders a 3D curve with explicit per-vertex colors (interpolated across HLR splits).
