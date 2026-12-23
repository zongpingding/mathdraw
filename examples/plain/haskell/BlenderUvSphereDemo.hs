-- Blender-style UV sphere (32x16 flat-shaded quad grid) with 482 instanced
-- 3D glossy black vertex bead spheres and dark viewport floor axes.
module Main (main, renderPreview) where

import MathDraw.Plain
import System.Directory (createDirectoryIfMissing)
import System.Exit (die)

uvSphereScene :: Draw Scene3D
uvSphereScene = do
  let r     = 1.0
      uSegs = 32
      vSegs = 16
      wireInk = rgb 0.05 0.05 0.05
      clay  = rgb 0.63 0.63 0.63

  -- 1. Default 32x16 UV sphere: flat-shaded clay + quad meridian/parallel wireframe
  sph <- meshSphere (SphereSpec (0.0, 0.0, 0.0) r uSegs vSegs)
  let sphMat = defaultMaterial
        { matBaseColor = clay
        , matSpecular  = 0.08
        , matShininess = 16.0
        , matShading   = Faceted
        , matMeshEdge  = Just (ParameterGrid (strokeSolid wireInk 0.45))
        }
      sphSil = SilhouetteSpec (Just (strokeSolid wireInk 0.55)) Nothing

  -- 2. Single low-poly 3D black bead sphere instanced at all 482 vertices
  beadMesh <- meshSphere (SphereSpec (0.0, 0.0, 0.0) 0.015 10 8)
  let beadMat = defaultMaterial
        { matBaseColor = rgb 0.04 0.04 0.04
        , matSpecular  = 0.22
        , matShininess = 28.0
        , matShading   = Gouraud
        , matMeshEdge  = Nothing
        }
      ringPts =
        [ let theta = pi * fromIntegral j / fromIntegral vSegs
              phi   = 2.0 * pi * fromIntegral i / fromIntegral uSegs
          in (r * sin theta * cos phi, r * sin theta * sin phi, r * cos theta)
        | j <- [1 .. vSegs - 1]
        , i <- [0 .. uSegs - 1]
        ]
      verts = (0.0, 0.0, r) : (0.0, 0.0, -r) : ringPts
      mkBead p = meshNodeAt (matTranslate p) beadMesh beadMat noSilhouette

  -- 3. Blender-style dark viewport floor grid + red X / green Y axes on z = 0
  let gridStroke = strokeSolid (rgb 0.40 0.40 0.40) 0.40
      axisX = seg3d (strokeSolid (rgb 0.78 0.26 0.30) 0.60) Nothing (-4.0, 0.0, 0.0) (4.0, 0.0, 0.0)
      axisY = seg3d (strokeSolid (rgb 0.46 0.68 0.24) 0.60) Nothing (0.0, -4.0, 0.0) (0.0, 4.0, 0.0)
      gridLines = mconcat
        [ seg3d gridStroke Nothing (fromIntegral k, -4.0, 0.0) (fromIntegral k, 4.0, 0.0)
            <> seg3d gridStroke Nothing (-4.0, fromIntegral k, 0.0) (4.0, fromIntegral k, 0.0)
        | k <- [-4 .. 4 :: Int]
        , k /= 0
        ]

  pure (mconcat (meshNode sph sphMat sphSil : axisX : axisY : gridLines : map mkBead verts))

example :: Draw ()
example = do
  scene <- uvSphereScene
  let cam = defaultCamera
        { camEye    = (2.35, -2.35, 2.05)
        , camTarget = (0.0, 0.0, 0.0)
        , camFovDeg = 38.0
        }
      light = LightingSpec (1.4, -0.8, 2.6) 0.42 0.58
      rnd   = defaultRender { bgColor = Just (rgb 0.24 0.24 0.24) }
      view  = ViewSpec cam light rnd Nothing
  page <- renderScene view (Viewport 420.0 420.0) scene
  pdf "review/blender_uv_sphere.pdf" page
  shipoutSvg "review/blender_uv_sphere.svg" page

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  runMathDrawDefault example >>= either (die . show) pure

main :: IO ()
main = renderPreview
