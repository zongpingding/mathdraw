-- GyroidHeatExchangerDemo.hs
-- Self-contained pure Haskell2010 MathDraw.Plain showcase:
--   * 2x2x2 unit-cell thickened solid Gyroid TPMS heat-exchanger core
--     (|G(x,y,z)| <= t) with 1/4 front-right quadrant cutaway (x > 0, y < 0),
--     constructed via MathDraw's native `meshFromImplicit` + `FieldCapBox`.
--   * High-resolution highlighted copper-gold cross-section caps flush on both
--     cutaway planes (X = 0, y <= 0 and Y = 0, x >= 0), exposing the metallic
--     wall's continuous double-labyrinth cross-section.
--   * Dual disjoint counter-flow internal fluid channels emerging from the
--     opened 1/4 cutaway quadrant:
--       - Hot channel  (G(x,y,z) >= +0.30): glossy warm crimson-coral
--       - Cold channel (G(x,y,z) <= -0.30): glossy cool cobalt-ice-blue
--     demonstrating the bicontinuous non-intersecting topology of TPMS heat
--     exchangers.
--
-- Compile & run:
--   cabal exec -- ghc -O2 -Wall -Werror -package mathdraw \
--       GyroidHeatExchangerDemo.hs -o gyroid_heat_exchanger
--   ./gyroid_heat_exchanger [output.pdf]
module GyroidHeatExchangerDemo (buildScene) where

import MathDraw.Plain

buildScene :: Draw Box2D
buildScene = do
  let limXY = 5.90
      limZ  = 6.10

      -- Thickened Gyroid wall: G(x,y,z)^2 - t^2 <= 0 (t = 0.24, t^2 = 0.0576)
      gExpr  = "(sin(x)*cos(y) + sin(y)*cos(z) + sin(z)*cos(x))"
      wallEq = ImplicitEq (gExpr ++ " * " ++ gExpr ++ " - 0.0576")

      -- 1. 3/4 metallic Gyroid core (removing the front-right quadrant x > 0, y < 0):
      --    leftHalf  : [-limXY, 0] x [-limXY, limXY] x [-limZ, limZ]
      --    backRight : [0, limXY]  x [0, limXY]      x [-limZ, limZ]
      leftSpec = Field3Spec
        { field3Nx  = 34
        , field3Ny  = 64
        , field3Nz  = 66
        , field3Min = (-limXY, -limXY, -limZ)
        , field3Max = ( -0.01,  limXY,  limZ)
        }
      backRightSpec = Field3Spec
        { field3Nx  = 34
        , field3Ny  = 34
        , field3Nz  = 66
        , field3Min = ( 0.01,  0.01, -limZ)
        , field3Max = (limXY, limXY,  limZ)
        }
  leftHalf  <- meshFromImplicit leftSpec      0.0 FieldCapBox 2 wallEq
  backRight <- meshFromImplicit backRightSpec 0.0 FieldCapBox 2 wallEq

  -- 2. Highlighted copper-gold cross-section caps flush on the two cutaway planes:
  --    capX on X = 0 (y <= 0), capY on Y = 0 (x >= 0)
  let capXSpec = Field3Spec
        { field3Nx  = 3
        , field3Ny  = 36
        , field3Nz  = 54
        , field3Min = ( 0.005, -limXY, -limZ)
        , field3Max = ( 0.075, -0.01,  limZ)
        }
      capYSpec = Field3Spec
        { field3Nx  = 36
        , field3Ny  = 3
        , field3Nz  = 54
        , field3Min = ( 0.01, -0.075, -limZ)
        , field3Max = (limXY, -0.005,  limZ)
        }
  capX <- meshFromImplicit capXSpec 0.0 FieldCapBox 1 wallEq
  capY <- meshFromImplicit capYSpec 0.0 FieldCapBox 1 wallEq

  -- 3. Dual disjoint counter-flow fluid channels inside the opened 1/4 quadrant
  --    Offset t_f = 0.30 (> 0.24 wall half-thickness) ensures crisp clearance
  --    from the metallic Gyroid wall and zero overlap between hot & cold.
  let
      fluidSpec = Field3Spec
        { field3Nx  = 36
        , field3Ny  = 36
        , field3Nz  = 54
        , field3Min = (0.14, -(limXY - 0.12), -(limZ - 0.12))
        , field3Max = (limXY - 0.12, -0.14, limZ - 0.12)
        }
      -- Hot channel:  G(x,y,z) >= +0.30  <=>  0.30 - G(x,y,z) <= 0
      hotEq  = ImplicitEq ("0.72 - " ++ gExpr)
      -- Cold channel: G(x,y,z) <= -0.30  <=>  G(x,y,z) + 0.30 <= 0
      coldEq = ImplicitEq (gExpr ++ " + 0.72")

  hotChannel  <- meshFromImplicit fluidSpec 0.0 FieldCapBox 2 hotEq
  coldChannel <- meshFromImplicit fluidSpec 0.0 FieldCapBox 2 coldEq

  -- 4. Materials: sintered titanium wall, copper-gold cut sections, warm red & ice blue fluids
  let wallMat = defaultMaterial
        { matBaseColor      = rgb 0.64 0.65 0.66
        , matBackColor      = Nothing
        , matSpecular       = 0.34
        , matShininess      = 15.0
        , matCreaseAngleDeg = 46.0
        , matShading        = Gouraud
        }
      sectionCapMat = defaultMaterial
        { matBaseColor      = rgb 0.95 0.66 0.16 -- bright engineering copper-gold section highlight
        , matBackColor      = Nothing
        , matSpecular       = 0.38
        , matShininess      = 20.0
        , matCreaseAngleDeg = 40.0
        , matShading        = Gouraud
        }
      hotMat = defaultMaterial
        { matBaseColor      = rgb 0.90 0.24 0.18 -- warm crimson-coral hot fluid
        , matBackColor      = Nothing
        , matSpecular       = 0.56
        , matShininess      = 28.0
        , matCreaseAngleDeg = 45.0
        , matShading        = Gouraud
        }
      coldMat = defaultMaterial
        { matBaseColor      = rgb 0.16 0.54 0.90 -- crisp cobalt-ice blue cold fluid
        , matBackColor      = Nothing
        , matSpecular       = 0.56
        , matShininess      = 28.0
        , matCreaseAngleDeg = 45.0
        , matShading        = Gouraud
        }

      capSil   = noSilhouette
      fluidSil = noSilhouette

  -- 5. Camera looking directly into the opened 1/4 cutaway quadrant (x > 0, y < 0, z > 0)
  let cam = defaultCamera
        { camEye    = (24.5, -27.5, 14.5)
        , camTarget = (0.0, 0.0, -0.20)
        , camFovDeg = 28.5
        }
      lit = LightingSpec (0.46, -0.56, 0.69) 0.28 0.72
      ren = defaultRender { bgColor = Just (rgb 1.0 1.0 1.0) }
      vw  = defaultView { viewCamera = cam, viewLighting = lit, viewRender = ren }
      scene = mconcat
        [ meshNode leftHalf    wallMat       noSilhouette
        , meshNode backRight   wallMat       noSilhouette
        , meshNode capX        sectionCapMat capSil
        , meshNode capY        sectionCapMat capSil
        , meshNode hotChannel  hotMat        fluidSil
        , meshNode coldChannel coldMat       fluidSil
        ]

  renderScene vw (Viewport 440.0 440.0) scene
