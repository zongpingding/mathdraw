module PantheonStage1Demo (buildScene) where

import MathDraw.Core

-- ---------------------------------------------------------------------------
-- Linear algebra & style helpers
-- ---------------------------------------------------------------------------

idMat4 :: Mat4
idMat4 =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , 0.0, 0.0, 0.0, 1.0
  ]

translateMat4 :: Double -> Double -> Double -> Mat4
translateMat4 tx ty tz =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  ,  tx,  ty,  tz, 1.0
  ]

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

inkStroke :: Double -> StrokeStyle
inkStroke w = StrokeStyle (rgb 0.16 0.14 0.12) w [] JoinMiter CapButt 4.0

archSil :: Double -> SilhouetteSpec
archSil w = SilhouetteSpec (Just (inkStroke w)) Nothing

matArch :: Color -> Double -> Double -> ShadingMode -> MaterialSpec
matArch col spec creaseDeg sh = MaterialSpec
  { matBaseColor      = col
  , matBackColor      = Nothing
  , matSpecular       = spec
  , matShininess      = 20.0
  , matCreaseAngleDeg = creaseDeg
  , matCelBands       = Nothing
  , matMeshEdge       = Nothing
  , matTransparency   = PerSheetGroup
  , matShading        = sh
  }

defaultBool :: BoolSpec
defaultBool = BoolSpec SolverAuto 28.0

-- ---------------------------------------------------------------------------
-- Primitive builders (box, X-extruded polygon)
-- ---------------------------------------------------------------------------

meshBox :: Double -> Double -> Double -> Double -> Double -> Double -> Draw Mesh3D
meshBox x0 x1 y0 y1 z0 z1 =
  let pts =
        [ (x0, y0, z0), (x1, y0, z0), (x1, y1, z0), (x0, y1, z0)
        , (x0, y0, z1), (x1, y0, z1), (x1, y1, z1), (x0, y1, z1)
        ]
      faces =
        [ [0, 3, 2, 1]
        , [4, 5, 6, 7]
        , [0, 1, 5, 4]
        , [2, 3, 7, 6]
        , [1, 2, 6, 5]
        , [3, 0, 4, 7]
        ]
  in meshPolyhedron pts faces

meshExtrudeX :: Double -> Double -> [(Double, Double)] -> Draw Mesh3D
meshExtrudeX x0 x1 yz =
  let n = length yz
      frontPts = [(x0, y, z) | (y, z) <- yz]
      backPts  = [(x1, y, z) | (y, z) <- yz]
      frontFace = reverse [0 .. n - 1]
      backFace  = [n .. 2 * n - 1]
      sideFace i =
        let j = (i + 1) `mod` n
        in [i, j, n + j, n + i]
      sides = map sideFace [0 .. n - 1]
  in meshPolyhedron (frontPts ++ backPts) (frontFace : backFace : sides)

-- ---------------------------------------------------------------------------
-- Stage 1 Pantheon geometry (exact meter coordinates from pantheon.glb)
-- ---------------------------------------------------------------------------

-- 1. Rotunda cylindrical drum with 3 projecting cornice moldings & attic parapet.
rotundaProfile :: [(Double, Double)]
rotundaProfile =
  [ (27.40, -22.80)
  , (27.40,  -9.97)
  -- Lower cornice molding
  , (28.00,  -9.53)
  , (28.90,  -9.09)
  , (28.90,  -8.87)
  , (27.40,  -8.87)
  -- Middle drum wall
  , (27.40,  -0.60)
  -- Middle cornice molding
  , (28.00,  -0.16)
  , (28.90,   0.28)
  , (28.90,   0.50)
  , (27.40,   0.50)
  -- Upper drum wall
  , (27.40,   7.83)
  -- Top grand cornice (ogee profile)
  , (27.80,   8.40)
  , (28.32,   8.87)
  , (29.00,   9.06)
  , (29.00,   9.20)
  , (27.40,   9.20)
  -- Attic parapet step
  , (24.60,   9.40)
  , (24.60,  11.10)
  , (21.20,  11.10)
  -- Inner wall down to floor
  , (21.20,   6.40)
  , (21.40,  -4.20)
  , (21.40, -21.80)
  , (26.20, -21.80)
  ]

buildRotundaDrum :: Draw Mesh3D
buildRotundaDrum =
  meshRevolve (RevolveSpec True True False) rotundaProfile (0.0, 2.0 * pi) 64

-- 2. Seven-stepped dome exterior + smooth upper bronze cap + 9.0 m oculus collar.
domeProfile :: [(Double, Double)]
domeProfile =
  [ (24.60, 11.14)
  , (25.00, 11.40)
  , (25.00, 11.65)
  -- 7 stepped exterior rings
  , (23.25, 11.65), (23.25, 12.25)
  , (22.30, 12.25), (22.30, 13.00)
  , (21.10, 13.00), (21.10, 13.70)
  , (20.00, 13.70), (19.95, 14.60)
  , (18.80, 14.60), (18.80, 15.55)
  , (17.75, 15.55), (17.75, 16.75)
  , (16.30, 16.75)
  -- Smooth upper dome cap
  , (15.13, 17.66)
  , (14.23, 18.32)
  , (13.18, 19.01)
  , (12.05, 19.69)
  , (10.89, 20.33)
  , ( 9.78, 20.90)
  , ( 8.76, 21.36)
  , ( 5.95, 22.50)
  -- Oculus rim (9.00 m clear diameter)
  , ( 5.95, 23.00)
  , ( 4.50, 23.00)
  , ( 4.50, 21.40)
  -- Inner dome soffit returning to base
  , ( 9.00, 20.10)
  , (13.50, 17.60)
  , (17.50, 14.20)
  , (21.20, 11.14)
  ]

buildSteppedDome :: Draw Mesh3D
buildSteppedDome =
  meshRevolve (RevolveSpec True True False) domeProfile (0.0, 2.0 * pi) 64

-- 3. Classical column prototype (Attic base + tapered shaft + Corinthian-profile capital).
columnProfile :: [(Double, Double)]
columnProfile =
  [ (0.001, -21.78)
  -- Attic plinth & torus moldings
  , (0.98, -21.78)
  , (0.98, -21.55)
  , (0.86, -21.42)
  , (0.88, -21.26)
  , (0.76, -21.12)
  -- Gently tapering monolithic granite shaft
  , (0.72, -21.10)
  , (0.69, -15.00)
  , (0.63,  -8.65)
  -- Astragal ring & flaring Corinthian kalathos + abacus
  , (0.70,  -8.55)
  , (0.66,  -8.45)
  , (0.82,  -7.95)
  , (0.98,  -7.60)
  , (1.06,  -7.55)
  , (1.06,  -7.42)
  , (0.001, -7.42)
  ]

columnCoords :: [(Double, Double)]
columnCoords =
  let frontX = -46.82
      midX   = -42.28
      backX  = -37.75
      ys8    = [-15.51, -11.07, -6.64, -2.21, 2.22, 6.65, 11.08, 15.51]
      ys4    = [-15.51, -6.64, 6.65, 15.51]
  in [(frontX, y) | y <- ys8] ++ [(midX, y) | y <- ys4] ++ [(backX, y) | y <- ys4]

buildColumns :: Draw Mesh3D
buildColumns = do
  proto <- meshRevolve (RevolveSpec True True False) columnProfile (0.0, 2.0 * pi) 16
  let insts = [(translateMat4 x y 0.0, Nothing) | (x, y) <- columnCoords]
  meshInstanced proto insts

-- 4. Intermediate transitional block cleanly mated to the outer rotunda cylinder.
buildIntermediateBlock :: Mesh3D -> Draw Mesh3D
buildIntermediateBlock drumCutter = do
  body <- meshBox (-34.00) (-21.00) (-16.60) 16.60 (-21.78) (-0.22)
  portalCut <- meshBox (-34.50) (-29.30) (-5.40) 5.40 (-21.45) (-7.45)
  nicheL <- meshCylinder (CylinderSpec (-34.00, -12.54, 0.0) 3.50 (-21.45) (-10.80) 24 1 True)
  nicheDomeL <- meshSphere (SphereSpec (-34.00, -12.54, -10.80) 3.50 24 12)
  nicheR <- meshCylinder (CylinderSpec (-34.00, 12.54, 0.0) 3.50 (-21.45) (-10.80) 24 1 True)
  nicheDomeR <- meshSphere (SphereSpec (-34.00, 12.54, -10.80) 3.50 24 12)
  b0 <- meshBool defaultBool BoolDifference body drumCutter
  b1 <- meshBool defaultBool BoolDifference b0 portalCut
  b2 <- meshBool defaultBool BoolDifference b1 nicheL
  b3 <- meshBool defaultBool BoolDifference b2 nicheDomeL
  b4 <- meshBool defaultBool BoolDifference b3 nicheR
  meshBool defaultBool BoolDifference b4 nicheDomeR

-- 5. Upper rear pediment (timpano_2) and transitional gable block mated to drum.
buildRearPediment :: Mesh3D -> Draw (Mesh3D, Mesh3D)
buildRearPediment drumCutter = do
  -- Upper intermediate attic block (pentagonal profile: vertical side walls up to z=4.20 + gable)
  let atticYZ = [(-16.60, -0.20), (16.60, -0.20), (16.60, 4.20), (0.0, 6.85), (-16.60, 4.20)]
  backRaw <- meshExtrudeX (-31.95) (-21.00) atticYZ
  backBlock <- meshBool defaultBool BoolDifference backRaw drumCutter
  let pedOuterYZ = [(-17.70, -0.20), (17.70, -0.20), (0.0, 7.30)]
  pedFrame <- meshExtrudeX (-33.37) (-31.97) pedOuterYZ
  pure (backBlock, pedFrame)

-- 6. Portico entablature, recessed front pediment, and pitched terracotta roof.
buildPorticoSuperstructure :: Draw (Mesh3D, Mesh3D, Mesh3D, Mesh3D)
buildPorticoSuperstructure = do
  frieze  <- meshBox (-48.20) (-34.02) (-17.40) 17.40 (-7.40) (-4.82)
  cornice <- meshBox (-48.97) (-34.02) (-18.10) 18.10 (-4.80) (-4.42)
  let pedOuter = [(-20.05, -4.40), (20.05, -4.40), (0.0, 3.10)]
      pedInner = [(-16.60, -3.55), (16.60, -3.55), (0.0, 2.15)]
  pedSolid <- meshExtrudeX (-49.17) (-47.77) pedOuter
  pedCut   <- meshExtrudeX (-49.30) (-48.35) pedInner
  pediment <- meshBool defaultBool BoolDifference pedSolid pedCut
  -- Roof sits strictly behind the front pediment and strictly in front of the rear pediment
  let roofYZ =
        [ (-20.25, -4.38), (-20.25, -3.95), (0.0, 3.55)
        , ( 20.25, -3.95), ( 20.25, -4.38), (0.0, 3.05)
        ]
  roof <- meshExtrudeX (-47.75) (-33.39) roofYZ
  pure (frieze, cornice, pediment, roof)

-- 7. Details: podium floor (mated to drum), bronze doors, side windows.
buildDetails :: Mesh3D -> Draw (Mesh3D, Mesh3D, Mesh3D, Mesh3D)
buildDetails drumCutter = do
  podiumRaw <- meshBox (-48.20) (-21.00) (-16.68) 16.68 (-22.80) (-21.80)
  podium <- meshBool defaultBool BoolDifference podiumRaw drumCutter
  door   <- meshBox (-29.70) (-29.32) (-4.80) 4.80 (-21.43) (-7.47)
  winL   <- meshBox (-30.00) (-28.40) (-16.82) (-16.62) 0.50 2.70
  winR   <- meshBox (-30.00) (-28.40) 16.62 16.82 0.50 2.70
  pure (podium, door, winL, winR)

-- ---------------------------------------------------------------------------
-- Assemble scene & render multi-view architectural plate
-- ---------------------------------------------------------------------------

buildPantheonScene :: Draw Scene3D
buildPantheonScene = do
  drum       <- buildRotundaDrum
  drumCutter <- meshCylinder (CylinderSpec (0.0, 0.0, 0.0) 29.02 (-23.50) 12.00 64 1 True)
  dome       <- buildSteppedDome
  cols       <- buildColumns
  interm     <- buildIntermediateBlock drumCutter
  (rearBack, rearPed) <- buildRearPediment drumCutter
  (frieze, cornice, frontPed, roof) <- buildPorticoSuperstructure
  (podium, door, winL, winR) <- buildDetails drumCutter
  let travertine = matArch (rgb 0.85 0.79 0.69) 0.08 26.0 Gouraud
      stoneFlat  = matArch (rgb 0.87 0.82 0.73) 0.06 26.0 Faceted
      podiumMat  = matArch (rgb 0.68 0.65 0.60) 0.05 30.0 Faceted
      granite    = matArch (rgb 0.69 0.67 0.64) 0.14 28.0 Gouraud
      bronzeDome = matArch (rgb 0.55 0.60 0.57) 0.16 20.0 Gouraud
      terracotta = matArch (rgb 0.73 0.44 0.30) 0.08 26.0 Faceted
      doorMat    = matArch (rgb 0.34 0.25 0.19) 0.12 30.0 Faceted
      winMat     = matArch (rgb 0.22 0.25 0.28) 0.05 30.0 Faceted
      sMain      = archSil 0.32
      sFine      = archSil 0.24
  pure (mempty
    { sceneMeshes =
        [ MeshNode drum     idMat4 travertine sMain
        , MeshNode dome     idMat4 bronzeDome sMain
        , MeshNode interm   idMat4 stoneFlat  sMain
        , MeshNode rearBack idMat4 stoneFlat  sMain
        , MeshNode rearPed  idMat4 stoneFlat  sMain
        , MeshNode frieze   idMat4 stoneFlat  sFine
        , MeshNode cornice  idMat4 stoneFlat  sFine
        , MeshNode frontPed idMat4 stoneFlat  sMain
        , MeshNode roof     idMat4 terracotta sMain
        , MeshNode cols     idMat4 granite    sFine
        , MeshNode podium   idMat4 podiumMat  sFine
        , MeshNode door     idMat4 doorMat    sFine
        , MeshNode winL     idMat4 winMat     sFine
        , MeshNode winR     idMat4 winMat     sFine
        ]
    })

defaultTextSpec :: TextSpec
defaultTextSpec = TextSpec (FontSpec BundledFont 0 []) (ShapingSpec [] Nothing Nothing Nothing) 9.0

panelLabel :: Double -> Double -> String -> Draw Scene3D
panelLabel w h txt = do
  let ink = rgb 0.14 0.13 0.12
  a <- shapeText defaultTextSpec txt >>= assetGlyphRun ink
  let (aw, ah) = assetSizePt a
      tw = 9.0 * aw / max 1.0e-6 ah
      stamp = StampedAsset2D ((w - tw) / 2.0) (h - 15.0) tw 9.0 a (Just ink)
  pure (mempty { sceneOverlays2d = [Overlay2DLayer Nothing FillNonZero 1.0 [OverlayStamp stamp]] })

renderPanel :: Scene3D -> Double -> Double -> CameraSpec -> String -> Draw Box2D
renderPanel scene w h cam titleTxt = do
  lbl <- panelLabel w h titleTxt
  let light = LightingSpec (-0.65, -0.55, 0.90) 0.36 0.64
      rend  = RenderSpec HiddenLine OpaqueOnly Nothing Nothing
      view  = ViewSpec cam light rend Nothing
  renderScene view (Viewport w h) (scene <> lbl)

buildScene :: Draw Box2D
buildScene = do
  scene <- buildPantheonScene
  let target = (-10.0, 0.0, -2.0)
      camFront34 = CameraSpec (-118.0, -96.0, 56.0) target 26.0 (Just 36.0) Nothing Nothing
      camRear34  = CameraSpec (92.0, 88.0, 62.0)   (-4.0, 0.0, 0.0) 26.0 (Just 36.0) Nothing Nothing
      camPortico = CameraSpec (-138.0, -36.0, 10.0) (-18.0, 0.0, -1.5) 26.0 (Just 37.0) Nothing Nothing
  p1 <- renderPanel scene 360.0 260.0 camFront34 "Pantheon (Stage 1) - Front-Left 3/4 Exterior"
  p2 <- renderPanel scene 240.0 200.0 camRear34  "Rear-Right 3/4 (Rotunda & 7-Step Dome)"
  p3 <- renderPanel scene 240.0 200.0 camPortico "Portico & Double Pediment"
  let bottomRow = hcat [p2, strutX 10.0, p3]
  pure (vcat [p1, strutY 10.0, bottomRow])
