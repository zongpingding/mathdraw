module OctaMoleculeDemo where

import Data.List (foldl')
import MathDraw.Core
import MathDraw.Core.Tuning

-- =========================================================================
-- Octahedron Ball-and-Stick Molecule with Depth Fog (m3Dmanual.6 reproduction)
-- Pure MathDraw.Core v3 API:
--   - Exact octahedron vertices M1..M6 = (+-1,0,0), (0,+-1,0), (0,0,+-1)
--   - 6 red spheres (srad = 0.25) + 12 dark-gray cylindrical links (lrad = 0.10)
--     trimmed at exact sphere-cylinder intersection d_trim = sqrt(srad^2 - lrad^2)
--   - Perspective camera along (1,1,1) matching ObsZ = 10cm, scale = 2cm
--   - Post-lighting exponential fog
-- =========================================================================

mm :: Double -> Double
mm x = x * 72.0 / 25.4

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

white :: Color
white = Color 1.0 1.0 1.0 1.0

identityMat4 :: Mat4
identityMat4 =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , 0.0, 0.0, 0.0, 1.0
  ]

baseTuning :: TuningSpec
baseTuning = TuningSpec
  { tunHlrRayBias         = 0.0025
  , tunHlrRayBiasMin      = 0.012
  , tunHlrPierceEps       = 1.0e-4
  , tunSilOpenRayBias     = 0.004
  , tunSilSmoothNormBias  = 0.0015
  , tunSilSmoothViewBias  = 0.0004
  , tunSilCornerSplitDeg  = 41.4
  , tunSilSimplifyPt      = 0.35
  , tunRasterMaxPx        = 420
  , tunAntiSeamBevelPt    = 0.18
  , tunPanelBorderWidthPt = 0.5
  }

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
atom center = SphereSpec
  { sphCenter = center
  , sphRadius = srad
  , sphUSegs  = 28
  , sphVSegs  = 16
  }

-- Orthonormal basis perpendicular to unit axis d, with e1 x e2 = d.
perpBasis :: Vec3 -> (Vec3, Vec3)
perpBasis (dx, dy, dz) =
  let (rx, ry, rz) = if abs dz < 0.9 then (0.0, 0.0, 1.0) else (1.0, 0.0, 0.0)
      ux = dy * rz - dz * ry
      uy = dz * rx - dx * rz
      uz = dx * ry - dy * rx
      ul = sqrt (ux * ux + uy * uy + uz * uz)
      e1@(e1x, e1y, e1z) = (ux / ul, uy / ul, uz / ul)
      e2 = (dy * e1z - dz * e1y, dz * e1x - dx * e1z, dx * e1y - dy * e1x)
  in (e1, e2)

cylinderBetween :: Double -> Int -> Int -> Bool -> Pt3 -> Pt3 -> Draw Mesh3D
cylinderBetween rad uSegs vSegs capped (ax, ay, az) (bx, by, bz) = do
  let vx = bx - ax
      vy = by - ay
      vz = bz - az
      len = sqrt (vx * vx + vy * vy + vz * vz)
      d@(dx, dy, dz) = (vx / len, vy / len, vz / len)
      ((e1x, e1y, e1z), (e2x, e2y, e2z)) = perpBasis d
      mat =
        [ e1x, e1y, e1z, 0.0
        , e2x, e2y, e2z, 0.0
        , dx,  dy,  dz,  0.0
        , ax,  ay,  az,  1.0
        ]
  cyl <- meshCylinder (CylinderSpec (0.0, 0.0, 0.0) rad 0.0 len uSegs vSegs capped)
  meshTransform mat cyl

buildFogLink :: Pt3 -> Pt3 -> Draw Mesh3D
buildFogLink (ax, ay, az) (bx, by, bz) =
  let (x, y, z) = (bx - ax, by - ay, bz - az)
      t = sqrt (srad * srad - lrad * lrad) / sqrt (x * x + y * y + z * z)
      point f = (ax + f * x, ay + f * y, az + f * z)
  in cylinderBetween lrad 20 18 False (point t) (point (1.0 - t))

data Mode = Clear | Premixed | Shaded deriving (Eq)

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
premixedSphere :: Pt3 -> (Double, Double, Double) -> Draw Mesh3D
premixedSphere center@(cx, cy, cz) baseCol = do
  let spec = atom center
      position i j =
        let u = -pi + 2.0 * pi * fromIntegral i / fromIntegral (sphUSegs spec)
            v = pi * fromIntegral j / fromIntegral (sphVSegs spec)
        in (cx + srad * sin v * cos u, cy + srad * sin v * sin u, cz + srad * cos v)
      cols = [applyDepthFog baseCol (position i j) | j <- [0 .. sphVSegs spec], i <- [0 .. sphUSegs spec]]
  sph <- meshSphere spec
  meshSetVertexColors cols sph

-- Build a cylindrical SpheresLink(a, b, srad, srad, lrad) with per-vertex depth fog
premixedLink :: Pt3 -> Pt3 -> (Double, Double, Double) -> Draw Mesh3D
premixedLink (ax, ay, az) (bx, by, bz) baseCol = do
  let vx = bx - ax
      vy = by - ay
      vz = bz - az
      len = sqrt (vx * vx + vy * vy + vz * vz)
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
      uVals = [u0 + (u1 - u0) * fromIntegral i / fromIntegral uSegs | i <- [0 .. uSegs]]
      vVals = [fromIntegral j / fromIntegral vSegs | j <- [0 .. vSegs]]
      ptFn u v =
        let s = tStart + v * (tEnd - tStart)
            cu = cos u
            su = sin u
        in ( ax + s * dx + lrad * (cu * e1x + su * e2x)
           , ay + s * dy + lrad * (cu * e1y + su * e2y)
           , az + s * dz + lrad * (cu * e1z + su * e2z)
           )
      nrmFn u =
        let cu = cos u
            su = sin u
        in (cu * e1x + su * e2x, cu * e1y + su * e2y, cu * e1z + su * e2z)
      pts  = [ptFn u v | v <- vVals, u <- uVals]
      nrms = [nrmFn u  | _ <- vVals, u <- uVals]
      cols = [applyDepthFog baseCol p | p <- pts]
      grid = ParamGridSpec
        { paramUCount    = uSegs + 1
        , paramVCount    = vSegs + 1
        , paramURange    = (u0, u1)
        , paramVRange    = (0.0, 1.0)
        , paramPoints    = pts
        , paramNormals   = nrms
        , paramUPeriodic = False
        , paramVPeriodic = False
        }
  mesh <- meshParamSurface grid
  meshSetVertexColors cols mesh

buildScene :: Mode -> Draw Box2D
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

  spheres <- if fog == Premixed
               then mapM (\p -> premixedSphere p (0.92, 0.04, 0.04)) verts
               else mapM (meshSphere . atom) verts
  links   <- if fog == Premixed
               then mapM (\(a, b) -> premixedLink a b (0.34, 0.34, 0.35)) edges
               else mapM (uncurry buildFogLink) edges

  let sphereMat = MaterialSpec
        { matBaseColor      = rgb 0.92 0.04 0.04
        , matBackColor      = Nothing
        , matSpecular       = 0.85
        , matShininess      = 16.0
        , matCreaseAngleDeg = 60.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerFacet
        , matShading        = Gouraud
        }
      linkMat = MaterialSpec
        { matBaseColor      = rgb 0.34 0.34 0.35
        , matBackColor      = Nothing
        , matSpecular       = 0.72
        , matShininess      = 14.0
        , matCreaseAngleDeg = 60.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerFacet
        , matShading        = Gouraud
        }
      noSil = SilhouetteSpec Nothing Nothing
      mkNode m s = mempty { sceneMeshes = [MeshNode s identityMat4 m noSil] }
      sphereNodes = foldl' (<>) mempty [mkNode sphereMat s | s <- spheres]
      linkNodes   = foldl' (<>) mempty [mkNode linkMat   l | l <- links]

      -- Perspective camera matching ObsZ = 10cm, scale = 2cm, looking along (1,1,1)
      cam = CameraSpec
        { camEye             = camEyePos
        , camTarget          = (0.0, 0.0, 0.0)
        , camFovDeg          = 27.5
        , camOrthoHalfHeight = Nothing
        , camNear            = Nothing
        , camFar             = Nothing
        }

      fogSpec = if fog == Shaded
                  then Just (ExponentialFog white (camDist - 0.05) (log 2.0 / 0.36))
                  else Nothing
      rSpec = RenderSpec
        { curveVisibility   = HiddenLine
        , outlineVisibility = OpaqueOnly
        , bgColor           = Nothing
        , renderFog         = fogSpec
        }
      -- LightSource slightly upper-right of camera matching m3Dmanual.mp
      view = ViewSpec
        { viewCamera   = cam
        , viewLighting = LightingSpec (0.15, 1.45, 1.35) 0.46 0.54
        , viewRender   = rSpec
        , viewTuning   = Just (baseTuning { tunPanelBorderWidthPt = 0.8 })
        }

  renderScene view (Viewport (mm 120.0) (mm 120.0)) (sphereNodes <> linkNodes)
