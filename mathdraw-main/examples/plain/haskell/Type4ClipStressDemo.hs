module Main (main, renderPreview) where

import MathDraw.Plain
import System.Directory (createDirectoryIfMissing)
import System.Exit (exitFailure)

mat4FromPosDirScale :: Pt3 -> Vec3 -> Double -> Mat4
mat4FromPosDirScale (px, py, pz) dir s =
  let zAxis@(zx, zy, zz) = vUnit dir
      ref = if abs zz < 0.9 then (0.0, 0.0, 1.0) else (1.0, 0.0, 0.0)
      xAxis@(xx, xy, xz) = vUnit (vCross ref zAxis)
      (yx, yy, yz) = vCross zAxis xAxis
  in [ s * xx, s * xy, s * xz, 0.0
     , s * yx, s * yy, s * yz, 0.0
     , s * zx, s * zy, s * zz, 0.0
     , px,     py,     pz,     1.0
     ]

plasmaRgb :: Double -> (Double, Double, Double)
plasmaRgb rawT =
  let t = max 0.0 (min 1.0 rawT)
      c0 = (0.050, 0.030, 0.528)
      c1 = (0.494, 0.012, 0.658)
      c2 = (0.798, 0.280, 0.470)
      c3 = (0.973, 0.586, 0.254)
      c4 = (0.940, 0.975, 0.131)
  in if t < 0.25 then vLerp (t / 0.25) c0 c1
     else if t < 0.50 then vLerp ((t - 0.25) / 0.25) c1 c2
     else if t < 0.75 then vLerp ((t - 0.50) / 0.25) c2 c3
     else vLerp ((t - 0.75) / 0.25) c3 c4

-- Low-poly torus surface (u in [0, 2pi], v in [0, 2pi])
torusSurf :: Double -> Double -> Dual -> Dual -> (Dual, Dual, Dual)
torusSurf rMaj rMin u v =
  let bigR = constD rMaj
      smlR = constD rMin
      rad  = bigR + smlR * cos v
  in (rad * cos u, rad * sin u, smlR * sin v)

-- Open curved hyperbolic paraboloid (saddle)
saddleSurf :: Dual -> Dual -> (Dual, Dual, Dual)
saddleSurf u v = (u, v, constD 0.42 * (u * u - v * v))

-- Regular cube vertices/faces for sharp-corner C0 verification
cubeGeo :: Double -> Draw Mesh3D
cubeGeo s =
  let pts =
        [ (-s, -s, -s), ( s, -s, -s), ( s,  s, -s), (-s,  s, -s)
        , (-s, -s,  s), ( s, -s,  s), ( s,  s,  s), (-s,  s,  s)
        ]
      faces =
        [ [0, 3, 2, 1], [4, 5, 6, 7]
        , [0, 1, 5, 4], [2, 3, 7, 6]
        , [1, 2, 6, 5], [3, 0, 4, 7]
        ]
  in meshPolyhedron pts faces

buildDemo :: Draw ()
buildDemo = do
  let vp = Viewport 220.0 185.0
      lit = LightingSpec (1.4, 1.2, 2.3) 0.34 0.66
      titleInk = rgb 0.10 0.16 0.24
      gouraudMat col = (defaultMaterial { matShininess = 32.0, matCreaseAngleDeg = 35.0 })
        |> withBaseColor col
        |> withSpecular 0.32
        |> withShading Gouraud
      mkView cam = defaultView |> withCamera cam |> withLighting lit
      titleOverlay a = Overlay2DLayer Nothing FillNonZero 1.0
        [OverlayStamp (StampedAsset2D 10.0 168.0 200.0 9.5 a (Just titleInk))]

  -- Panel 1: Smooth sphere & cone (no stroke, antialiased clip)
  t1 <- assetText (defaultTextSpec { textSizePt = 8.2 }) titleInk "1. Smooth Sphere & Cone (No Stroke, Antialiased Clip)"
  coarseCone <- meshCone
    (defaultCone { coneCenter = (0.85, 0.0, -0.55), coneBottomRadius = 0.65, coneHeight = 1.45, coneVSegs = 2, coneApexEpsRatio = 1.0e-4 })
  coarseSph  <- meshSphere
    (defaultSphere { sphCenter = (-0.85, 0.0, 0.05), sphRadius = 0.72, sphUSegs = 56, sphVSegs = 36 })
  let cam1 = defaultCamera { camEye = (3.8, 3.2, 2.1), camTarget = (0.0, 0.0, 0.1), camFovDeg = 34.0 }
      s1 = mconcat
        [ meshNode coarseSph  (gouraudMat (rgb 0.24 0.56 0.78)) noSilhouette
        , meshNode coarseCone (gouraudMat (rgb 0.84 0.42 0.22)) noSilhouette
        , overlayNode (titleOverlay t1)
        ]
  p1 <- renderScene (mkView cam1) vp s1

  -- Panel 2: Translucent torus with inner hole (PerSheetGroup + Back/Front sheets)
  t2 <- assetText (defaultTextSpec { textSizePt = 8.2 }) titleInk "2. Translucent Torus (Inner Hole + Back/Front Clip)"
  coarseTorus <- sampleSurface (torusSurf 1.05 0.42) (0.0, 2.0 * pi) (0.0, 2.0 * pi) (72, 36) (True, True)
  let cam2 = defaultCamera { camEye = (4.0, 3.6, 2.8), camTarget = (0.0, 0.0, 0.0), camFovDeg = 34.0 }
      s2 = meshNode coarseTorus (gouraudMat (withAlpha 0.72 (rgb 0.18 0.58 0.56))) noSilhouette
        <> overlayNode (titleOverlay t2)
  p2 <- renderScene (mkView cam2) vp s2

  -- Panel 3: Sharp C0 polyhedron corners vs open curved saddle sheet
  t3 <- assetText (defaultTextSpec { textSizePt = 8.2 }) titleInk "3. Sharp C0 Cube Corners + Open Curved Saddle"
  boxRaw <- cubeGeo 0.52
  sadRaw <- sampleSurface saddleSurf (-0.95, 0.95) (-0.95, 0.95) (36, 36) (False, False)
  let cam3 = defaultCamera { camEye = (4.2, 3.4, 2.6), camTarget = (0.0, 0.0, 0.0), camFovDeg = 34.0 }
      s3 = mconcat
        [ meshNodeAt (matTranslate (-0.95, 0.15, 0.0)) boxRaw (gouraudMat (rgb 0.78 0.58 0.24)) noSilhouette
        , meshNodeAt (matTranslate (0.75, -0.10, 0.0)) sadRaw (gouraudMat (withAlpha 0.85 (rgb 0.46 0.36 0.74))) noSilhouette
        , overlayNode (titleOverlay t3)
        ]
  p3 <- renderScene (mkView cam3) vp s3

  -- Panel 4: Extreme grazing needle cones (sharp apex + narrow elliptical bases)
  t4 <- assetText (defaultTextSpec { textSizePt = 8.2 }) titleInk "4. Extreme Grazing Needle Cones (InstancedMesh)"
  needleProto <- meshCone
    (defaultCone { coneBottomRadius = 0.14, coneHeight = 0.85, coneUSegs = 32, coneVSegs = 2, coneApexEpsRatio = 1.0e-4 })
  let cam4 = defaultCamera { camEye = (3.6, 3.2, 2.2), camTarget = (0.0, 0.0, 0.0), camFovDeg = 34.0 }
      insts =
        [ let ang = fromIntegral k * (2.0 * pi / 12.0)
              x   = 0.82 * cos ang
              y   = 0.82 * sin ang
              z   = 0.35 * sin (2.0 * ang)
              dx  = -sin ang
              dy  = cos ang
              dz  = 0.55 * cos (2.0 * ang)
              t   = fromIntegral k / 11.0
              col = plasmaRgb t
          in (mat4FromPosDirScale (x, y, z) (dx, dy, dz) 1.0, Just col)
        | k <- [0 .. 11 :: Int]
        ]
  fieldGeo <- meshInstanced needleProto insts
  let s4 = meshNode fieldGeo (gouraudMat (rgb 0.80 0.35 0.20)) noSilhouette
        <> overlayNode (titleOverlay t4)
  p4 <- renderScene (mkView cam4) vp s4

  let page = grid2D 10.0 10.0 [[p1, p2], [p3, p4]]
  pdf "review/type4_clip_stress_demo.pdf" page
  shipoutSvg "review/type4_clip_stress_demo.svg" page

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  res <- runMathDrawDefault buildDemo
  case res of
    Right () -> putStrLn "Rendered review/type4_clip_stress_demo.pdf and .svg"
    Left err -> do
      putStrLn ("Type4ClipStressDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
