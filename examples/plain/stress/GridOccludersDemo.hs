-- Stress test: dense 3D multi-occluder scene with a faceted ParameterGrid torus
-- pierced at all 512 UV grid intersections by alternating small spheres and cubes.
module GridOccludersDemo (buildScene) where

import MathDraw.Plain

torusPt :: Double -> Double -> Double -> Double -> Pt3
torusPt rMaj rMin u v =
  let rad = rMaj + rMin * cos v
  in (rad * cos u, rad * sin u, rMin * sin v)

buildScene :: Draw Box2D
buildScene = do
  let rMaj  = 1.35
      rMin  = 0.52
      uSegs = 32
      vSegs = 16 :: Int
      wireInk = rgb 0.06 0.06 0.06
      clay    = rgb 0.68 0.70 0.73

  -- 1. Faceted parametric torus with explicit quad ParameterGrid edges.
  let profRz =
        [ let v = 2.0 * pi * fromIntegral j / fromIntegral vSegs
          in (rMaj + rMin * cos v, rMin * sin v)
        | j <- [0 .. vSegs - 1]
        ]
  torus <- meshRevolve (defaultRevolve { revolveClosedV = True }) profRz (0.0, 2.0 * pi) uSegs
  let torusMat = defaultMaterial
        { matBaseColor = clay
        , matSpecular  = 0.10
        , matShininess = 18.0
        , matShading   = Faceted
        , matMeshEdge  = Just (ParameterGrid (strokeSolid wireInk 0.45))
        }
      torusSil = SilhouetteSpec (Just (strokeSolid wireInk 0.55)) Nothing

  -- 2. Instanced small spheres and cubes piercing every UV vertex (256 spheres + 256 cubes = 512).
  beadSphere <- meshSphere (SphereSpec (0.0, 0.0, 0.0) 0.022 10 8)
  let h = 0.018
  cubeReg  <- regionFromRings FillNonZero [[(-h, -h), (h, -h), (h, h), (-h, h)]]
  cubeRaw  <- meshExtrude (ExtrudeSpec (2.0 * h) 1 True) cubeReg
  beadCube <- meshTransform (matTranslate (0.0, 0.0, -h)) cubeRaw

  let sphereMat = defaultMaterial
        { matBaseColor = rgb 0.08 0.16 0.30
        , matSpecular  = 0.25
        , matShininess = 28.0
        , matShading   = Gouraud
        , matMeshEdge  = Nothing
        }
      cubeMat = defaultMaterial
        { matBaseColor = rgb 0.58 0.16 0.14
        , matSpecular  = 0.12
        , matShininess = 16.0
        , matShading   = Faceted
        , matMeshEdge  = Nothing
        }
      piercingNodes =
        [ let u = 2.0 * pi * fromIntegral i / fromIntegral uSegs
              v = 2.0 * pi * fromIntegral j / fromIntegral vSegs
              p = torusPt rMaj rMin u v
              xf = matTranslate p
          in if even (i + j)
               then meshNodeAt xf beadSphere sphereMat noSilhouette
               else meshNodeAt (matMul xf (matRotateZ u)) beadCube cubeMat noSilhouette
        | i <- [0 .. uSegs - 1]
        , j <- [0 .. vSegs - 1]
        ]

  let scene = mconcat (meshNode torus torusMat torusSil : piercingNodes)
      cam = defaultCamera
        { camEye    = (3.2, -3.4, 2.5)
        , camTarget = (0.0, 0.0, 0.0)
        , camFovDeg = 36.0
        }
      light = LightingSpec (2.2, -1.6, 3.2) 0.42 0.58
      rnd   = defaultRender { bgColor = Just (rgb 0.96 0.96 0.97) }
      view  = ViewSpec cam light rnd Nothing
  renderScene view (Viewport 420.0 340.0) scene
