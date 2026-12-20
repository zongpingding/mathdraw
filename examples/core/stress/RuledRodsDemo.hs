module RuledRodsDemo
  ( buildScene
  ) where

import Data.List (foldl')
import MathDraw.Core

-- =========================================================================
-- Doubly Ruled Hyperbolic Paraboloid Rod Model (z = 0.85 * u * v)
-- White ruling rods pierce directly through the center axis of the 3 dark
-- guide rods (dz = 0), using pure MathDraw.Core v3 primitives (SolverManifold
-- BoolDifference for clean rod-rod piercing, configurable shading mode).
-- =========================================================================

mm :: Double -> Double
mm x = x * (72.0 / 25.4)

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

strokeSolid :: Color -> Double -> StrokeStyle
strokeSolid c w = StrokeStyle c w [] JoinRound CapRound 4

matIdentity :: Mat4
matIdentity =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , 0.0, 0.0, 0.0, 1.0
  ]

hpPt :: Double -> Double -> Pt3
hpPt u v = (u, v, 0.85 * u * v)

circleProfile :: Double -> Int -> Profile2D
circleProfile radius sides =
  ClosedProfile
    [ (radius * cos a, radius * sin a)
    | i <- [0 .. sides - 1]
    , let a = 2.0 * pi * fromIntegral i / fromIntegral sides
    ]

buildRod :: Double -> Int -> Pt3 -> Pt3 -> Draw Mesh3D
buildRod radius sides (ax, ay, az) (bx, by, bz) =
  let segs = 24 :: Int
      pts =
        [ (ax + t * (bx - ax), ay + t * (by - ay), az + t * (bz - az))
        | i <- [0 .. segs]
        , let t = fromIntegral i / fromIntegral segs
        ]
      spine = Curve3D pts []
      opts = SweepSpec
        { sweepCap        = True
        , sweepClosed     = Nothing
        , sweepClosureEps = 1.0e-4
        }
  in meshSweep opts (circleProfile radius sides) spine

buildScene :: ShadingMode -> Draw Box2D
buildScene mode = do
  let rDark  = 0.038
      rWhite = 0.022

      -- 3 dark guide rods along v = -1, 0, +1 (u in [-1.14, 1.14])
      vRails = [-1.0, 0.0, 1.0]
      darkEndpoints = [(hpPt (-1.14) v, hpPt 1.14 v) | v <- vRails]

      -- 9 white ruling rods along u = -1 + 2i/8 (v in [-1.18, 1.18]),
      -- piercing straight through the center axis of all 3 dark rods (dz = 0)
      nWhite = 9 :: Int
      uRulings = [-1.0 + 2.0 * fromIntegral i / fromIntegral (nWhite - 1) | i <- [0 .. nWhite - 1]]
      whiteEndpoints = [(hpPt u (-1.18), hpPt u 1.18) | u <- uRulings]

  darkRods <- mapM (\(a, b) -> buildRod rDark 12 a b) darkEndpoints
  whiteRaw <- mapM (\(a, b) -> buildRod rWhite 8 a b) whiteEndpoints

  -- Exact CSG subtraction (white rod minus the 3 dark rails) via SolverManifold
  -- so the white rods pierce cleanly through the center axis of the dark rods
  -- without manual segment splitting.
  let diffSpec = BoolSpec
        { boolSolver         = SolverManifold
        , boolCreaseAngleDeg = 35.0
        }
      subtractRails w =
        foldl' (\acc rail -> acc >>= \cur -> meshBool diffSpec BoolDifference cur rail)
               (pure w)
               darkRods
  whiteRods <- mapM subtractRails whiteRaw

  let darkSil  = SilhouetteSpec (Just (strokeSolid (rgb 0.04 0.04 0.05) 0.55)) Nothing
      whiteSil = SilhouetteSpec (Just (strokeSolid (rgb 0.10 0.10 0.12) 0.50)) Nothing

      darkMat = MaterialSpec
        { matBaseColor      = rgb 0.24 0.25 0.27
        , matBackColor      = Nothing
        , matSpecular       = 0.10
        , matShininess      = 20.0
        , matCreaseAngleDeg = 22.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerFacet
        , matShading        = mode
        }
      whiteMat = MaterialSpec
        { matBaseColor      = rgb 0.97 0.97 0.98
        , matBackColor      = Nothing
        , matSpecular       = 0.0
        , matShininess      = 32.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerFacet
        , matShading        = mode
        }

      darkNodes  = [MeshNode r matIdentity darkMat darkSil | r <- darkRods]
      whiteNodes = [MeshNode r matIdentity whiteMat whiteSil | r <- whiteRods]

      -- Oblique front-right-above camera matching reference spatial perspective
      cam = CameraSpec
        { camEye             = (1.92, -4.55, 2.82)
        , camTarget          = (0.06, -0.18, -0.24)
        , camFovDeg          = 34.0
        , camOrthoHalfHeight = Nothing
        , camNear            = Nothing
        , camFar             = Nothing
        }

      scene = mempty { sceneMeshes = darkNodes ++ whiteNodes }
      view = ViewSpec
        { viewCamera   = cam
        , viewLighting = LightingSpec (0.4, -0.5, 1.0) 0.72 0.28
        , viewRender   = RenderSpec HiddenLine OpaqueOnly Nothing Nothing
        , viewTuning   = Nothing
        }

  renderScene view (Viewport (mm 180) (mm 135)) scene
