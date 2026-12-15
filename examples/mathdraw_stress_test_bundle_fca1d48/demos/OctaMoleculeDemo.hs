module OctaMoleculeDemo where

import Data.List (foldl')
import MathDraw.Core
import MathDraw.Std.Mol

-- =========================================================================
-- Octahedron Ball-and-Stick Molecule with Depth Fog (m3Dmanual.6 reproduction)
-- Pure MathDraw.Core API:
--   - Exact octahedron vertices M1..M6 = (+-1,0,0), (0,+-1,0), (0,0,+-1)
--   - 6 red spheres (srad = 0.25) + 12 dark-gray cylindrical links (lrad = 0.10)
--     trimmed at exact sphere-cylinder intersection d_trim = sqrt(srad^2 - lrad^2)
--   - Perspective camera along (1,1,1) matching ObsZ = 10cm, scale = 2cm
--   - Post-lighting exponential fog
-- =========================================================================

srad, lrad :: Double
srad = 0.25
lrad = 0.10

-- Camera along (1,1,1) at distance d = 5.0 (ObsZ = 10cm / scale = 2cm)
camDist :: Double
camDist = 5.0

invSqrt3 :: Double
invSqrt3 = 1.0 / sqrt 3.0

camDir :: Vec3
camDir = (invSqrt3, invSqrt3, invSqrt3)

camEyePos :: Pt3
camEyePos = (camDist * invSqrt3, camDist * invSqrt3, camDist * invSqrt3)

-- Use the same closed mesh, including both poles, for all fog variants.
atom :: Pt3 -> SphereSpec
atom center = defaultSphere
  { sphCenter = center, sphRadius = srad, sphUSegs = 28, sphVSegs = 16 }

buildFogLink :: Pt3 -> Pt3 -> Draw Geometry3D
buildFogLink (ax,ay,az) (bx,by,bz) =
  let (x,y,z) = (bx-ax,by-ay,bz-az)
      t = sqrt (srad*srad - lrad*lrad) / sqrt (x*x + y*y + z*z)
      point f = (ax + f*x, ay + f*y, az + f*z)
      spec = defaultCylinder { cylRadius = lrad, cylCapped = False, cylUSegs = 20, cylVSegs = 18 }
  in cylinderBetween spec (point t) (point (1-t))

data FogMode = Clear | Premixed | Shaded deriving Eq

-- Control: sample the original vertex colors before lighting.
-- Signed depth along camera forward axis (-camDir); > 0 means behind origin (in fog)
depthBehindOrigin :: Pt3 -> Double
depthBehindOrigin (x, y, z) = -(x * invSqrt3 + y * invSqrt3 + z * invSqrt3)

-- Exponential white depth fog matching m3Dmanual.mp (FogZ = 0, FogHalf = 0.5 in unit coords)
applyDepthFog :: (Double, Double, Double) -> Pt3 -> (Double, Double, Double)
applyDepthFog (r, g, b) pt =
  let d = max 0.0 (depthBehindOrigin pt + 0.05)
      -- Fog factor: 1.0 in front of origin, decays smoothly toward 0.22 in back
      k = 2.0 ** (-(d / 0.36))
      blend c = k * c + (1.0 - k) * 1.0
  in (blend r, blend g, blend b)

-- Follow the sphere primitive's row-major longitude and colatitude samples.
premixedSphere :: Pt3 -> (Double, Double, Double) -> Draw Geometry3D
premixedSphere center@(cx, cy, cz) baseCol =
  let spec = atom center
      position i j =
        let u = -pi + 2 * pi * fromIntegral i / fromIntegral (sphUSegs spec)
            v = pi * fromIntegral j / fromIntegral (sphVSegs spec)
        in (cx + srad * sin v * cos u, cy + srad * sin v * sin u, cz + srad * cos v)
      cols = [applyDepthFog baseCol (position i j) | j <- [0 .. sphVSegs spec], i <- [0 .. sphUSegs spec]]
  in setVertexColors (sphere spec) cols

-- Orthonormal basis perpendicular to unit axis d
perpBasis :: Vec3 -> (Vec3, Vec3)
perpBasis (dx, dy, dz) =
  let (rx, ry, rz) = if abs dz < 0.9 then (0.0, 0.0, 1.0) else (1.0, 0.0, 0.0)
      -- u = normalize(d x r)
      ux = dy * rz - dz * ry
      uy = dz * rx - dx * rz
      uz = dx * ry - dy * rx
      ul = sqrt (ux*ux + uy*uy + uz*uz)
      e1@(e1x, e1y, e1z) = (ux / ul, uy / ul, uz / ul)
      -- v = d x e1
      e2 = (dy * e1z - dz * e1y, dz * e1x - dx * e1z, dx * e1y - dy * e1x)
  in (e1, e2)

-- Build a cylindrical SpheresLink(a, b, srad, srad, lrad) with per-vertex depth fog
premixedLink :: Pt3 -> Pt3 -> (Double, Double, Double) -> Draw Geometry3D
premixedLink (ax, ay, az) (bx, by, bz) baseCol = do
  let vx = bx - ax
      vy = by - ay
      vz = bz - az
      len = sqrt (vx*vx + vy*vy + vz*vz)
      d@(dx, dy, dz) = (vx / len, vy / len, vz / len)
      ((e1x, e1y, e1z), (e2x, e2y, e2z)) = perpBasis d
      -- Exact sphere-cylinder intersection distance
      dTrim = sqrt (srad * srad - lrad * lrad)
      tStart = dTrim
      tEnd   = len - dTrim
      uSegs = 20
      vSegs = 18
      u0 = 0.0
      u1 = 2.0 * pi
      ptFn u v =
        let s = tStart + v * (tEnd - tStart)
            cu = cos u
            su = sin u
        in ( ax + s * dx + lrad * (cu * e1x + su * e2x)
           , ay + s * dy + lrad * (cu * e1y + su * e2y)
           , az + s * dz + lrad * (cu * e1z + su * e2z)
           )
  mesh <- paramSurfaceNum ptFn (u0, u1) (0.0, 1.0) (uSegs, vSegs) (False, False)
  let uVals = [u0 + (u1 - u0) * fromIntegral i / fromIntegral uSegs | i <- [0 .. uSegs]]
      vVals = [fromIntegral j / fromIntegral vSegs | j <- [0 .. vSegs]]
      cols  = [applyDepthFog baseCol (ptFn u v) | v <- vVals, u <- uVals]
  setVertexColors mesh cols

buildScene :: FogMode -> Draw Diagram2D
buildScene fog = do
  let m1 = ( 0.0,  0.0,  1.0)
      m2 = ( 1.0,  0.0,  0.0)
      m3 = ( 0.0,  1.0,  0.0)
      m4 = (-1.0,  0.0,  0.0)
      m5 = ( 0.0, -1.0,  0.0)
      m6 = ( 0.0,  0.0, -1.0)

      verts = [m1, m2, m3, m4, m5, m6]
      edges =
        [ (m1, m2), (m1, m3), (m1, m4), (m1, m5)
        , (m6, m2), (m6, m3), (m6, m4), (m6, m5)
        , (m2, m3), (m3, m4), (m4, m5), (m5, m2)
        ]

  spheres <- if fog == Premixed then mapM (\p -> premixedSphere p (0.92,0.04,0.04)) verts
             else pure (map (sphere . atom) verts)
  links <- if fog == Premixed then mapM (\(a,b) -> premixedLink a b (0.34,0.34,0.35)) edges
           else mapM (uncurry buildFogLink) edges

  let sphereMat = defaultMaterial
        { matBaseColor      = rgb 0.92 0.04 0.04
        , matSpecular       = 0.85
        , matShininess      = 16.0
        , matShading        = Gouraud
        , matCreaseAngleDeg = 60.0
        }
      linkMat = defaultMaterial
        { matBaseColor      = rgb 0.34 0.34 0.35
        , matSpecular       = 0.72
        , matShininess      = 14.0
        , matShading        = Gouraud
        , matCreaseAngleDeg = 60.0
        }

      sphereNodes = foldl' (<>) mempty [meshNode s |> material sphereMat | s <- spheres]
      linkNodes   = foldl' (<>) mempty [meshNode l |> material linkMat   | l <- links]

      -- Perspective camera matching ObsZ = 10cm, scale = 2cm, looking along (1,1,1)
      cam = defaultCamera
        { camEye    = camEyePos
        , camTarget = (0.0, 0.0, 0.0)
        , camFovDeg = 27.5
        }

      -- LightSource slightly upper-right of camera matching m3Dmanual.mp
      scene =
        (sphereNodes <> linkNodes)
        |> camera cam
        |> lighting (LightingSpec (0.15, 1.45, 1.35) 0.46 0.54)
        |> tuning (defaultTuning { tunPanelBorderWidthPt = 0.8 })

  diag <- renderWith defaultRender { renderFog = if fog == Shaded then Just (ExponentialFog white (camDist - 0.05) (log 2 / 0.36)) else Nothing } (viewport (mm 120) (mm 120)) scene
  pure diag
