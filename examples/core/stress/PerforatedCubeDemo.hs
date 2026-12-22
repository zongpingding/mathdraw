module PerforatedCubeDemo where

import Data.List (foldl')
import MathDraw.Core
import MathDraw.Core.Tuning

mm :: Double -> Double
mm x = x * 72.0 / 25.4

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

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

-- Six copies of one flat polygon with an actual through-hole.
cube :: Double -> Draw Mesh3D
cube r = do
  let square = [(r, -r), (r, r), (-r, r), (-r, -r)]
      hole = [(cos a, sin a) | k <- [0 .. 5 :: Int], let a = fromIntegral k * pi / 3.0]
      frames =
        [ ((0.0, -r, 0.0), (0.0, 0.0, 1.0), (-1.0, 0.0, 0.0))
        , ((0.0,  r, 0.0), (0.0, 0.0, 1.0), ( 1.0, 0.0, 0.0))
        , ((0.0, 0.0,  r), (1.0, 0.0, 0.0), (0.0,  1.0, 0.0))
        , ((0.0, 0.0, -r), (1.0, 0.0, 0.0), (0.0, -1.0, 0.0))
        , (( r, 0.0, 0.0), (0.0, 0.0, 1.0), (0.0, -1.0, 0.0))
        , ((-r, 0.0, 0.0), (0.0, 0.0, 1.0), (0.0,  1.0, 0.0))
        ]
      frame ((x, y, z), (a, b, c), (u, v, w)) =
        ([a, b, c, 0.0, u, v, w, 0.0, b * w - c * v, c * u - a * w, a * v - b * u, 0.0, x, y, z, 1.0], Nothing)
  let ringCmds [] = []; ringCmds (p:ps) = MoveTo p : map LineTo ps ++ [ClosePath]
  faceReg <- regionFromPath FillEvenOdd (AssetFlattenSpec 10) (ringCmds square ++ ringCmds hole)
  face <- meshRegion Nothing faceReg
  meshInstanced face (map frame frames)

-- Control: the original ten triangles and inner shell, without the backdrop mesh.
vAdd :: Vec3 -> Vec3 -> Vec3
vAdd (x1, y1, z1) (x2, y2, z2) = (x1 + x2, y1 + y2, z1 + z2)

sMul :: Double -> Vec3 -> Vec3
sMul s (x, y, z) = (s * x, s * y, s * z)

-- Build 6 perforated square faces (each with a regular hexagonal hole of radius rHole)
-- `flipWinding = True` builds the inward-facing dark Crimson interior lining.
buildPerforatedCube :: Bool -> Double -> Double -> Draw Mesh3D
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
        [ ((0.0, -halfS, 0.0), (0.0, 0.0, 1.0), (-1.0, 0.0, 0.0)) -- Front (-Y)
        , ((0.0,  halfS, 0.0), (0.0, 0.0, 1.0), ( 1.0, 0.0, 0.0)) -- Back  (+Y)
        , ((0.0, 0.0,  halfS), (1.0, 0.0, 0.0), (0.0,  1.0, 0.0)) -- Top   (+Z)
        , ((0.0, 0.0, -halfS), (1.0, 0.0, 0.0), (0.0, -1.0, 0.0)) -- Bot   (-Z)
        , (( halfS, 0.0, 0.0), (0.0, 0.0, 1.0), (0.0, -1.0, 0.0)) -- Right (+X)
        , ((-halfS, 0.0, 0.0), (0.0, 0.0, 1.0), (0.0,  1.0, 0.0)) -- Left  (-X)
        ]

      addFace (accV, accF) (c, u, v) =
        let base = length accV
            verts3d = [vAdd c (vAdd (sMul pu u) (sMul pv v)) | (pu, pv) <- pts2d]
            faces3d =
              [ let f = map (+ base) tri
                in if flipWinding then reverse f else f
              | tri <- tris2d
              ]
        in (accV ++ verts3d, accF ++ faces3d)

      (allV, allF) = foldl' addFace ([], []) faceFrames
  meshPolyhedron (PolyhedronSpec Nothing) allV allF

buildScene :: Bool -> Draw Box2D
buildScene control = do
  -- viewdir = {"central", 20, 60}
  let th = 20.0 * pi / 180.0
      ph = 60.0 * pi / 180.0
      eyeDir = (sin th * sin ph, -cos th * sin ph, cos ph)
      (dx, dy, dz) = eyeDir
      eyePos = (13.0 * dx, 13.0 * dy, 13.0 * dz)

  outerCube <- if control then buildPerforatedCube False 2.0 1.0 else cube 2.0

  let crimsonOut = rgb 0.86 0.08 0.24 -- Crimson
      crimsonIn  = rgb 0.52 0.04 0.14 -- Crimson!60!black
      lightGray  = rgb 0.83 0.83 0.83 -- LightGray
      goldPen    = StrokeStyle (rgb 1.00 0.84 0.00) 1.0 [] JoinRound CapRound 4
      goldSil    = SilhouetteSpec (Just goldPen) Nothing

      flatMat col = MaterialSpec
        { matBaseColor      = col
        , matBackColor      = if control then Nothing else Just crimsonIn
        , matSpecular       = 0.0
        , matShininess      = 32.0
        , matCreaseAngleDeg = 30.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerFacet
        , matShading        = Faceted
        }

      outerNode = MeshNode outerCube identityMat4 (flatMat crimsonOut) goldSil

      cam = CameraSpec
        { camEye             = eyePos
        , camTarget          = (0.0, 0.0, -0.06)
        , camFovDeg          = 30.5
        , camOrthoHalfHeight = Nothing
        , camNear            = Nothing
        , camFar             = Nothing
        }

  innerNodes <- if control then do
      g <- buildPerforatedCube True 1.988 1.0
      pure [MeshNode g identityMat4 (flatMat crimsonIn) goldSil]
    else pure []

  let scene = mempty { sceneMeshes = outerNode : innerNodes }
      view = ViewSpec
        { viewCamera   = cam
        , viewLighting = LightingSpec eyeDir 0.96 0.04
        , viewRender   = RenderSpec HiddenLine OpaqueOnly (Just lightGray) Nothing
        , viewTuning   = Just (baseTuning { tunPanelBorderWidthPt = 0.0 })
        }

  renderScene view (Viewport (mm 120.0) (mm 120.0)) scene
