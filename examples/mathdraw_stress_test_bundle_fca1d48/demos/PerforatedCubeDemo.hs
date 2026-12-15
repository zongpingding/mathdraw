module PerforatedCubeDemo where

import Data.List (foldl')
import MathDraw.Core

-- Six copies of one flat polygon with an actual through-hole.
cube :: Double -> Draw Geometry3D
cube r = do
  let square = [(r,-r),(r,r),(-r,r),(-r,-r)]
      hole = [(cos a, sin a) | k <- [0..5 :: Int], let a = fromIntegral k * pi / 3]
      frames =
        [ ((0,-r,0), (0,0,1), (-1,0,0))
        , ((0, r,0), (0,0,1), ( 1,0,0))
        , ((0,0, r), (1,0,0), (0, 1,0))
        , ((0,0,-r), (1,0,0), (0,-1,0))
        , (( r,0,0), (0,0,1), (0,-1,0))
        , ((-r,0,0), (0,0,1), (0, 1,0)) ]
      frame ((x,y,z),(a,b,c),(u,v,w)) =
        ([a,b,c,0,u,v,w,0,b*w-c*v,c*u-a*w,a*v-b*u,0,x,y,z,1], Nothing)
  face <- polygonWithHoles (ProfileRegion square [hole])
  instancedMesh face (map frame frames)

-- Control: the original ten triangles and inner shell, without the backdrop mesh.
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

buildScene :: Bool -> Draw Diagram2D
buildScene control = do
  -- viewdir = {"central", 20, 60}
  let th = 20.0 * pi / 180.0
      ph = 60.0 * pi / 180.0
      eyeDir = (sin th * sin ph, -cos th * sin ph, cos ph)
      (dx,dy,dz) = eyeDir
      eyePos = (13*dx,13*dy,13*dz)

  outerCube <- if control then buildPerforatedCube False 2 1 else cube 2

  let crimsonOut = rgb 0.86 0.08 0.24 -- Crimson
      crimsonIn  = rgb 0.52 0.04 0.14 -- Crimson!60!black
      lightGray  = rgb 0.83 0.83 0.83 -- LightGray
      goldPen    = strokeSolid (rgb 1.00 0.84 0.00) 1.0

      flatMat col = defaultMaterial
        { matBaseColor      = col
        , matBackColor      = if control then Nothing else Just crimsonIn
        , matSpecular       = 0.0
        , matShading        = Faceted
        , matCreaseAngleDeg = 30.0
        }

      outerNode = meshNode outerCube |> material (flatMat crimsonOut) |> silhouette goldPen

      cam = defaultCamera
        { camEye    = eyePos
        , camTarget = (0.0, 0.0, -0.06)
        , camFovDeg = 30.5
        }

  inner <- if control then do
      g <- buildPerforatedCube True 1.988 1
      pure (meshNode g |> material (flatMat crimsonIn) |> silhouette goldPen)
    else pure mempty
  let scene =
        (outerNode <> inner)
        |> camera cam
        |> lighting (LightingSpec eyeDir 0.96 0.04)
        |> tuning (defaultTuning { tunPanelBorderWidthPt = 0.0 })

  diag <- renderWith defaultRender { bgColor = Just lightGray } (viewport (mm 120) (mm 120)) scene
  pure diag
