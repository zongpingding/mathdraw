module Main (main, renderPreview) where

import Control.Monad (void)
import Data.Maybe (fromMaybe)
import MathDraw.Core
import MathDraw.Core.Dual (Dual, constD, evalSurfaceWithNormal)
import System.Directory (createDirectoryIfMissing)
import System.Environment (lookupEnv)
import System.Exit (exitFailure)

identityMat4 :: Mat4
identityMat4 =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , 0.0, 0.0, 0.0, 1.0
  ]

translateMat4 :: Vec3 -> Mat4
translateMat4 (tx, ty, tz) =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , tx,  ty,  tz,  1.0
  ]

normalize3 :: Vec3 -> Vec3
normalize3 (x, y, z) =
  let len = sqrt (x * x + y * y + z * z)
  in if len <= 1.0e-12 then (0.0, 0.0, 1.0) else (x / len, y / len, z / len)

cross3 :: Vec3 -> Vec3 -> Vec3
cross3 (ax, ay, az) (bx, by, bz) =
  (ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx)

mat4FromPosDirScale :: Pt3 -> Vec3 -> Double -> Mat4
mat4FromPosDirScale (px, py, pz) dir s =
  let zAxis@(zx, zy, zz) = normalize3 dir
      ref = if abs zz < 0.9 then (0.0, 0.0, 1.0) else (1.0, 0.0, 0.0)
      xAxis@(xx, xy, xz) = normalize3 (cross3 ref zAxis)
      (yx, yy, yz) = cross3 zAxis xAxis
  in [ s * xx, s * xy, s * xz, 0.0
     , s * yx, s * yy, s * yz, 0.0
     , s * zx, s * zy, s * zz, 0.0
     , px,     py,     pz,     1.0
     ]

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

withAlpha :: Double -> Color -> Color
withAlpha a (Color r g b _) = Color r g b a

defaultTextLayout :: TextSpec
defaultTextLayout = TextSpec (FontSpec BundledFont 0 []) (ShapingSpec [] Nothing Nothing Nothing) 10

defaultRenderSpec :: RenderSpec
defaultRenderSpec = RenderSpec HiddenLine OpaqueOnly Nothing Nothing

plasmaRgb :: Double -> (Double, Double, Double)
plasmaRgb rawT =
  let t = max 0.0 (min 1.0 rawT)
      lerp3 (r0, g0, b0) (r1, g1, b1) u =
        (r0 + u * (r1 - r0), g0 + u * (g1 - g0), b0 + u * (b1 - b0))
      c0 = (0.050, 0.030, 0.528)
      c1 = (0.494, 0.012, 0.658)
      c2 = (0.798, 0.280, 0.470)
      c3 = (0.973, 0.586, 0.254)
      c4 = (0.940, 0.975, 0.131)
  in if t < 0.25 then lerp3 c0 c1 (t / 0.25)
     else if t < 0.50 then lerp3 c1 c2 ((t - 0.25) / 0.25)
     else if t < 0.75 then lerp3 c2 c3 ((t - 0.50) / 0.25)
     else lerp3 c3 c4 ((t - 0.75) / 0.25)

buildParamMesh
  :: (Dual -> Dual -> (Dual, Dual, Dual))
  -> (Double, Double)
  -> (Double, Double)
  -> (Int, Int)
  -> (Bool, Bool)
  -> Draw Mesh3D
buildParamMesh surfFn (u0, u1) (v0, v1) (uSegs, vSegs) (uPer, vPer) =
  let uCount = uSegs + 1
      vCount = vSegs + 1
      pn =
        [ evalSurfaceWithNormal
            surfFn
            (u0 + (u1 - u0) * fromIntegral iu / fromIntegral uSegs)
            (v0 + (v1 - v0) * fromIntegral iv / fromIntegral vSegs)
        | iv <- [0 .. vSegs]
        , iu <- [0 .. uSegs]
        ]
      grid = ParamGridSpec
        { paramUCount    = uCount
        , paramVCount    = vCount
        , paramURange    = (u0, u1)
        , paramVRange    = (v0, v1)
        , paramPoints    = map fst pn
        , paramNormals   = map snd pn
        , paramUPeriodic = uPer
        , paramVPeriodic = vPer
        }
  in meshParamSurface grid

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
      ink = rgb 0.10 0.16 0.24
      noSil = SilhouetteSpec Nothing Nothing
      gouraudMat col = MaterialSpec
        { matBaseColor      = col
        , matBackColor      = Nothing
        , matSpecular       = 0.32
        , matShininess      = 32.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      titleOverlay a = Overlay2DLayer Nothing FillNonZero 1.0
        [OverlayStamp (StampedAsset2D 10.0 168.0 200.0 9.5 a (Just ink))]

  -- Panel 1: Smooth sphere & cone (no stroke, antialiased clip)
  t1 <- shapeText (defaultTextLayout { textSizePt = 8.2 }) "1. Smooth Sphere & Cone (No Stroke, Antialiased Clip)" >>= assetGlyphRun ink
  coarseCone <- meshCone (ConeSpec (0.85, 0.0, -0.55) 0.65 0.0 1.45 48 2 True 1.0e-4)
  coarseSph  <- meshSphere (SphereSpec (-0.85, 0.0, 0.05) 0.72 56 36)
  let cam1 = CameraSpec (3.8, 3.2, 2.1) (0.0, 0.0, 0.1) 34.0 Nothing Nothing Nothing
      s1 = mempty
        { sceneMeshes =
            [ MeshNode coarseSph  identityMat4 (gouraudMat (rgb 0.24 0.56 0.78)) noSil
            , MeshNode coarseCone identityMat4 (gouraudMat (rgb 0.84 0.42 0.22)) noSil
            ]
        , sceneOverlays2d = [titleOverlay t1]
        }
  p1 <- renderScene (ViewSpec cam1 lit defaultRenderSpec Nothing) vp s1

  -- Panel 2: Translucent torus with inner hole (PerSheetGroup + Back/Front sheets)
  t2 <- shapeText (defaultTextLayout { textSizePt = 8.2 }) "2. Translucent Torus (Inner Hole + Back/Front Clip)" >>= assetGlyphRun ink
  coarseTorus <- buildParamMesh (torusSurf 1.05 0.42) (0.0, 2.0 * pi) (0.0, 2.0 * pi) (72, 36) (True, True)
  let cam2 = CameraSpec (4.0, 3.6, 2.8) (0.0, 0.0, 0.0) 34.0 Nothing Nothing Nothing
      s2 = mempty
        { sceneMeshes =
            [ MeshNode coarseTorus identityMat4 (gouraudMat (withAlpha 0.72 (rgb 0.18 0.58 0.56))) noSil ]
        , sceneOverlays2d = [titleOverlay t2]
        }
  p2 <- renderScene (ViewSpec cam2 lit defaultRenderSpec Nothing) vp s2

  -- Panel 3: Sharp C0 polyhedron corners vs open curved saddle sheet
  t3 <- shapeText (defaultTextLayout { textSizePt = 8.2 }) "3. Sharp C0 Cube Corners + Open Curved Saddle" >>= assetGlyphRun ink
  boxRaw <- cubeGeo 0.52
  sadRaw <- buildParamMesh saddleSurf (-0.95, 0.95) (-0.95, 0.95) (36, 36) (False, False)
  let cam3 = CameraSpec (4.2, 3.4, 2.6) (0.0, 0.0, 0.0) 34.0 Nothing Nothing Nothing
      s3 = mempty
        { sceneMeshes =
            [ MeshNode boxRaw (translateMat4 (-0.95, 0.15, 0.0)) (gouraudMat (rgb 0.78 0.58 0.24)) noSil
            , MeshNode sadRaw (translateMat4 (0.75, -0.10, 0.0)) (gouraudMat (withAlpha 0.85 (rgb 0.46 0.36 0.74))) noSil
            ]
        , sceneOverlays2d = [titleOverlay t3]
        }
  p3 <- renderScene (ViewSpec cam3 lit defaultRenderSpec Nothing) vp s3

  -- Panel 4: Extreme grazing needle cones (sharp apex + narrow elliptical bases)
  t4 <- shapeText (defaultTextLayout { textSizePt = 8.2 }) "4. Extreme Grazing Needle Cones (InstancedMesh)" >>= assetGlyphRun ink
  needleProto <- meshCone (ConeSpec (0.0, 0.0, 0.0) 0.14 0.0 0.85 32 2 True 1.0e-4)
  let cam4 = CameraSpec (3.6, 3.2, 2.2) (0.0, 0.0, 0.0) 34.0 Nothing Nothing Nothing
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
  let s4 = mempty
        { sceneMeshes =
            [ MeshNode fieldGeo identityMat4 (gouraudMat (rgb 0.80 0.35 0.20)) noSil ]
        , sceneOverlays2d = [titleOverlay t4]
        }
  p4 <- renderScene (ViewSpec cam4 lit defaultRenderSpec Nothing) vp s4

  let topRow = hcat [p1, strutX 10.0, p2]
      botRow = hcat [p3, strutX 10.0, p4]
      page   = vcat [topRow, strutY 10.0, botRow]
  void (shipoutPdf "review/type4_clip_stress_demo.pdf" (PdfSpec PdfOutlines Nothing) page)
  shipoutSvg "review/type4_clip_stress_demo.svg" page

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  res <- runMathDraw sock buildDemo
  case res of
    Right () -> putStrLn "Rendered review/type4_clip_stress_demo.pdf and .svg"
    Left err -> do
      putStrLn ("Type4ClipStressDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
