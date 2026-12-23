module OctaMoleculeDemo where

import MathDraw.Plain

-- =========================================================================
-- Octahedron Ball-and-Stick Molecule with Depth Fog (m3Dmanual.6 reproduction)
-- MathDraw.Plain API:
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
  { sphCenter = center
  , sphRadius = srad
  , sphUSegs  = 28
  , sphVSegs  = 16
  }

-- Orthonormal basis perpendicular to unit axis d, with e1 x e2 = d.
perpBasis :: Vec3 -> (Vec3, Vec3)
perpBasis d@(_, _, dz) =
  let ref = if abs dz < 0.9 then (0.0, 0.0, 1.0) else (1.0, 0.0, 0.0)
      e1  = vUnit (vCross d ref)
      e2  = vCross d e1
  in (e1, e2)

cylinderBetween :: Double -> Int -> Int -> Bool -> Pt3 -> Pt3 -> Draw Mesh3D
cylinderBetween rad uSegs vSegs capped a@(ax, ay, az) b = do
  let v   = vSub b a
      len = vNorm v
      d@(dx, dy, dz) = vScale (1.0 / len) v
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
buildFogLink a b =
  let v = vSub b a
      t = sqrt (srad * srad - lrad * lrad) / vNorm v
      point f = vAdd a (vScale f v)
  in cylinderBetween lrad 20 18 False (point t) (point (1.0 - t))

data Mode = Clear | Premixed | Shaded deriving (Eq)

-- Control: sample the original vertex colors before lighting.
-- Signed depth along camera forward axis (-camDir); > 0 means behind origin (in fog)
depthBehindOrigin :: Pt3 -> Double
depthBehindOrigin (x, y, z) = -(x * invSqrt3 + y * invSqrt3 + z * invSqrt3)

-- Exponential white depth fog matching m3Dmanual.mp (FogZ = 0, FogHalf = 0.5 in unit coords)
applyDepthFog :: (Double, Double, Double) -> Pt3 -> (Double, Double, Double)
applyDepthFog (r, g, b) p =
  let d = max 0.0 (depthBehindOrigin p + 0.05)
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
premixedLink a@(ax, ay, az) b baseCol = do
  let v   = vSub b a
      len = vNorm v
      d@(dx, dy, dz) = vScale (1.0 / len) v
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
      ptFn u vv =
        let s = tStart + vv * (tEnd - tStart)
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
      pts  = [ptFn u vv | vv <- vVals, u <- uVals]
      nrms = [nrmFn u   | _  <- vVals, u <- uVals]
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

  let sphereMat =
        defaultMaterial { matShininess = 16.0, matCreaseAngleDeg = 60.0 }
          |> withBaseColor (rgb 0.92 0.04 0.04)
          |> withSpecular 0.85
          |> withTransparency PerFacet
          |> withShading Gouraud
      linkMat =
        defaultMaterial { matShininess = 14.0, matCreaseAngleDeg = 60.0 }
          |> withBaseColor (rgb 0.34 0.34 0.35)
          |> withSpecular 0.72
          |> withTransparency PerFacet
          |> withShading Gouraud
      sphereNodes = mconcat [meshNode s sphereMat noSilhouette | s <- spheres]
      linkNodes   = mconcat [meshNode l linkMat   noSilhouette | l <- links]

      -- Perspective camera matching ObsZ = 10cm, scale = 2cm, looking along (1,1,1)
      cam = defaultCamera
        { camEye    = camEyePos
        , camTarget = (0.0, 0.0, 0.0)
        , camFovDeg = 27.5
        }

      fogSpec = if fog == Shaded
                  then Just (ExponentialFog white (camDist - 0.05) (log 2.0 / 0.36))
                  else Nothing
      -- LightSource slightly upper-right of camera matching m3Dmanual.mp
      view =
        defaultView
          |> withCamera cam
          |> withLighting (LightingSpec (0.15, 1.45, 1.35) 0.46 0.54)
          |> withRender (defaultRender |> withFog fogSpec)
          |> withTuning (Just (defaultTuning { tunPanelBorderWidthPt = 0.8 }))

  renderScene view (Viewport (mm 120.0) (mm 120.0)) (sphereNodes <> linkNodes)
