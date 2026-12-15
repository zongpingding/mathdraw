module Main (main, renderPreview) where

import System.Exit (exitFailure)
import MathDraw.Core
import MathDraw.Core.Dual (Dual, constD)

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
cubeGeo :: Double -> Draw Geometry3D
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
  in polyhedron pts faces

buildDemo :: Draw ()
buildDemo = do
  let vp = viewport 220.0 185.0
      lit = LightingSpec (1.4, 1.2, 2.3) 0.34 0.66
      gouraudMat col = defaultMaterial
        { matBaseColor = col
        , matSpecular = 0.32
        , matShininess = 32.0
        , matTransparency = PerSheetGroup
        , matShading = Gouraud
        }

  -- Panel 1: Ultra-coarse curved primitives (u_segs = 10 sphere & cone, no silhouette)
  t1 <- textLayout "1. Smooth Sphere & Cone (No Stroke, Antialiased Clip)" 8.2
  coarseCone <- cone defaultCone { coneCenter = (0.85, 0.0, -0.55), coneBottomRadius = 0.65, coneTopRadius = 0.0, coneHeight = 1.45, coneUSegs = 48, coneVSegs = 2 }
  let cam1 = CameraSpec (3.8, 3.2, 2.1) (0.0, 0.0, 0.1) 34.0 Nothing
      coarseSph = sphere (SphereSpec (-0.85, 0.0, 0.05) 0.72 56 36)
      s1 = ( (coarseSph |> meshNode |> material (gouraudMat (rgb 0.24 0.56 0.78)))
             <> (coarseCone |> meshNode |> material (gouraudMat (rgb 0.84 0.42 0.22)))
             <> overlay2d (Overlay2DLayer Nothing []
                  [stampAsset2d 10.0 168.0 200.0 9.5 (Just (rgb 0.10 0.16 0.24)) t1])
           ) |> lighting lit |> camera cam1
  p1 <- renderWith defaultRender vp s1

  -- Panel 2: Coarse translucent torus with inner hole (PerSheetGroup + Back/Front sheets)
  t2 <- textLayout "2. Translucent Torus (Inner Hole + Back/Front Clip)" 8.2
  coarseTorus <- paramSurface (torusSurf 1.05 0.42) (0.0, 2.0 * pi) (0.0, 2.0 * pi) (72, 36) (True, True)
  let cam2 = CameraSpec (4.0, 3.6, 2.8) (0.0, 0.0, 0.0) 34.0 Nothing
      s2 = ( (coarseTorus |> meshNode |> material (gouraudMat (rgb 0.18 0.58 0.56 |> withAlpha 0.72)))
             <> overlay2d (Overlay2DLayer Nothing []
                  [stampAsset2d 10.0 168.0 200.0 9.5 (Just (rgb 0.10 0.16 0.24)) t2])
           ) |> lighting lit |> camera cam2
  p2 <- renderWith defaultRender vp s2

  -- Panel 3: Sharp C0 polyhedron corners vs open curved saddle sheet
  t3 <- textLayout "3. Sharp C0 Cube Corners + Open Curved Saddle" 8.2
  boxRaw <- cubeGeo 0.52
  sadRaw <- paramSurface saddleSurf (-0.95, 0.95) (-0.95, 0.95) (36, 36) (False, False)
  let cam3 = CameraSpec (4.2, 3.4, 2.6) (0.0, 0.0, 0.0) 34.0 Nothing
      box  = boxRaw |> translate3d (-0.95, 0.15, 0.0)
      sad  = sadRaw |> translate3d (0.75, -0.10, 0.0)
      s3 = ( (box |> meshNode |> material (gouraudMat (rgb 0.78 0.58 0.24)))
             <> (sad |> meshNode |> material (gouraudMat (rgb 0.46 0.36 0.74 |> withAlpha 0.85)))
             <> overlay2d (Overlay2DLayer Nothing []
                  [stampAsset2d 10.0 168.0 200.0 9.5 (Just (rgb 0.10 0.16 0.24)) t3])
           ) |> lighting lit |> camera cam3
  p3 <- renderWith defaultRender vp s3

  -- Panel 4: Extreme grazing needle cones (sharp apex + narrow elliptical bases)
  t4 <- textLayout "4. Extreme Grazing Needle Cones (InstancedMesh)" 8.2
  needleProto <- cone defaultCone { coneCenter = (0.0, 0.0, 0.0), coneBottomRadius = 0.14, coneTopRadius = 0.0, coneHeight = 0.85, coneUSegs = 32, coneVSegs = 2 }
  let cam4 = CameraSpec (3.6, 3.2, 2.2) (0.0, 0.0, 0.0) 34.0 Nothing
      insts =
        [ let ang = fromIntegral k * (2.0 * pi / 12.0)
              x   = 0.82 * cos ang
              y   = 0.82 * sin ang
              z   = 0.35 * sin (2.0 * ang)
              dx  = -sin ang
              dy  = cos ang
              dz  = 0.55 * cos (2.0 * ang)
              t   = fromIntegral k / 11.0
              Color cr cg cb _ = evalColormapHs Plasma t
          in (mat4FromPosDirScale (x, y, z) (dx, dy, dz) 1.0, Just (cr, cg, cb))
        | k <- [0 .. 11 :: Int]
        ]
  fieldGeo <- instancedMesh needleProto insts
  let s4 = ( (fieldGeo |> meshNode |> material (gouraudMat (rgb 0.80 0.35 0.20)))
             <> overlay2d (Overlay2DLayer Nothing []
                  [stampAsset2d 10.0 168.0 200.0 9.5 (Just (rgb 0.10 0.16 0.24)) t4])
           ) |> lighting lit |> camera cam4
  p4 <- renderWith defaultRender vp s4

  let topRow = p1 ||| strutX 10.0 ||| p2
      botRow = p3 ||| strutX 10.0 ||| p4
      page   = topRow === strutY 10.0 === botRow
  outputPdf "review/type4_clip_stress_demo.pdf" page
  outputSvg "review/type4_clip_stress_demo.svg" page

renderPreview :: IO ()
renderPreview = do
  res <- runMathDrawDefault buildDemo
  case res of
    Right () -> putStrLn "Rendered review/type4_clip_stress_demo.pdf and .svg"
    Left err -> do
      putStrLn ("Type4ClipStressDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
