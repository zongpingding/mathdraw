module Main where

import Data.List (foldl')
import MathDraw.Core

-- =========================================================================
-- Perforated Cube with Hexagonal Holes (LuaDraw `plans` reproduction)
-- Pure MathDraw.Core API (zero internal hacks, zero manual occlusion split):
--   - 4x4x4 cube [-2,2]^3 with regular hexagonal holes (R = 1.0) on all 6 faces
--   - Exact 10-triangle planar triangulation per perforated square face
--   - Outer Crimson shell + Inner Crimson!60!black lining (offset by 0.012)
--   - Gold silhouette edges (automatically strokes both 90-deg cube edges AND
--     all 6 open hexagonal hole boundaries with zero internal diagonals!)
--   - LightGray backdrop quad behind the cube (matching bg="LightGray")
-- =========================================================================

vAdd :: Vec3 -> Vec3 -> Vec3
vAdd (x1, y1, z1) (x2, y2, z2) = (x1 + x2, y1 + y2, z1 + z2)

sMul :: Double -> Vec3 -> Vec3
sMul s (x, y, z) = (s * x, s * y, s * z)

-- Build 6 perforated square faces (each with a regular hexagonal hole of radius rHole)
-- `flipWinding = True` builds the inward-facing dark Crimson interior lining.
buildPerforatedCube :: Bool -> Double -> Double -> Draw Geometry3D
buildPerforatedCube flipWinding halfS rHole = do
  let sq2d =
        [ ( halfS, -halfS)
        , ( halfS,  halfS)
        , (-halfS,  halfS)
        , (-halfS, -halfS)
        ]
      hex2d =
        [ (rHole * cos a, rHole * sin a)
        | k <- [0 .. 5 :: Int]
        , let a = fromIntegral k * pi / 3.0
        ]
      pts2d = sq2d ++ hex2d

      -- Exact 10-triangle CCW triangulation of square minus hexagon
      tris2d :: [[Int]]
      tris2d =
        [ [0, 1, 4], [1, 5, 4], [0, 4, 9]
        , [1, 2, 6], [1, 6, 5]
        , [2, 3, 7], [2, 7, 6], [3, 8, 7]
        , [3, 0, 9], [3, 9, 8]
        ]

      -- 6 cube faces: (center, uAxis, vAxis) with u x v = outward normal
      faceFrames :: [(Pt3, Vec3, Vec3)]
      faceFrames =
        [ ((0, -halfS, 0), (0, 0, 1), (-1, 0, 0)) -- Front (-Y)
        , ((0,  halfS, 0), (0, 0, 1), ( 1, 0, 0)) -- Back  (+Y)
        , ((0, 0,  halfS), (1, 0, 0), ( 0, 1, 0)) -- Top   (+Z)
        , ((0, 0, -halfS), (1, 0, 0), ( 0,-1, 0)) -- Bot   (-Z)
        , (( halfS, 0, 0), (0, 0, 1), ( 0,-1, 0)) -- Right (+X)
        , ((-halfS, 0, 0), (0, 0, 1), ( 0, 1, 0)) -- Left  (-X)
        ]

      addFace (accV, accF) (c, u, v) =
        let base = length accV
            verts3d = [ vAdd c (vAdd (sMul pu u) (sMul pv v)) | (pu, pv) <- pts2d ]
            faces3d =
              [ let f = map (+ base) tri
                in if flipWinding then reverse f else f
              | tri <- tris2d
              ]
        in (accV ++ verts3d, accF ++ faces3d)

      (allV, allF) = foldl' addFace ([], []) faceFrames
  polyhedron allV allF

-- LightGray backdrop plane far behind the cube, perpendicular to view ray
buildBackdrop :: Vec3 -> Draw Geometry3D
buildBackdrop eyeDir = do
  let vNorm (x, y, z) = let l = sqrt (x*x + y*y + z*z) in (x/l, y/l, z/l)
      cross3 (a1,a2,a3) (b1,b2,b3) = (a2*b3-a3*b2, a3*b1-a1*b3, a1*b2-a2*b1)
      n = vNorm eyeDir
      r = vNorm (cross3 (0, 0, 1) n)
      u = cross3 n r
      c = sMul (-12.0) n
      sz = 22.0
      v0 = vAdd c (vAdd (sMul (-sz) r) (sMul (-sz) u))
      v1 = vAdd c (vAdd (sMul   sz  r) (sMul (-sz) u))
      v2 = vAdd c (vAdd (sMul   sz  r) (sMul   sz  u))
      v3 = vAdd c (vAdd (sMul (-sz) r) (sMul   sz  u))
  polyhedron [v0, v1, v2, v3] [[0, 1, 2, 3]]

buildScene :: Draw ()
buildScene = do
  -- viewdir = {"central", 20, 60}
  let th = 20.0 * pi / 180.0
      ph = 60.0 * pi / 180.0
      eyeDir = (sin th * sin ph, -cos th * sin ph, cos ph)
      camDist = 13.0
      eyePos = sMul camDist eyeDir

  outerCube <- buildPerforatedCube False 2.0   1.0
  innerCube <- buildPerforatedCube True  1.988 1.0
  bgQuad    <- buildBackdrop eyeDir

  let crimsonOut = rgb 0.86 0.08 0.24 -- Crimson
      crimsonIn  = rgb 0.52 0.04 0.14 -- Crimson!60!black
      lightGray  = rgb 0.83 0.83 0.83 -- LightGray
      goldPen    = strokeSolid (rgb 1.00 0.84 0.00) 1.0

      flatMat col = defaultMat
        { matBaseColor      = col
        , matSpecular       = 0.0
        , matShading        = Faceted
        , matCreaseAngleDeg = 30.0
        }

      outerNode = meshNode outerCube |> material (flatMat crimsonOut) |> silhouette goldPen
      innerNode = meshNode innerCube |> material (flatMat crimsonIn)  |> silhouette goldPen
      bgNode    = meshNode bgQuad    |> material (flatMat lightGray)

      cam = defaultCamera
        { camEye    = eyePos
        , camTarget = (0.0, 0.0, -0.06)
        , camFovDeg = 30.5
        }

      scene =
        (bgNode <> outerNode <> innerNode)
        |> camera cam
        |> lighting (LightingSpec eyeDir 0.96 0.04)
        |> tuning (defaultTuning { tunPanelBorderWidthPt = 0.0 })

  diag <- renderWith defaultRenderOptions (viewport (mm 120) (mm 120)) scene
  outputPdf "/tmp/perforated_cube.pdf" diag

main :: IO ()
main = do
  res <- runMathDrawDefault buildScene
  case res of
    Left err -> putStrLn ("ERROR: " ++ show err)
    Right () -> putStrLn "Rendered /tmp/perforated_cube.pdf"
