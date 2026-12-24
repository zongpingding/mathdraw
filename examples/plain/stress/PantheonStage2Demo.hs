module PantheonStage2Demo (buildScene, buildUnsplitScene) where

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

rgba :: Double -> Double -> Double -> Double -> Color
rgba = Color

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
defaultBool = BoolSpec SolverAuto 26.0

deg2rad :: Double -> Double
deg2rad d = d * pi / 180.0

-- ---------------------------------------------------------------------------
-- Primitive builders
-- ---------------------------------------------------------------------------

meshBox :: Double -> Double -> Double -> Double -> Double -> Double -> Draw Mesh3D
meshBox x0 x1 y0 y1 z0 z1 =
  let pts =
        [ (x0, y0, z0), (x1, y0, z0), (x1, y1, z0), (x0, y1, z0)
        , (x0, y0, z1), (x1, y0, z1), (x1, y1, z1), (x0, y1, z1)
        ]
      faces =
        [ [0, 3, 2, 1], [4, 5, 6, 7]
        , [0, 1, 5, 4], [2, 3, 7, 6]
        , [1, 2, 6, 5], [3, 0, 4, 7]
        ]
  in meshPolyhedron pts faces

meshExtrudeX :: Double -> Double -> [(Double, Double)] -> Draw Mesh3D
meshExtrudeX x0 x1 yz =
  let n = length yz
      frontPts = [(x0, y, z) | (y, z) <- yz]
      backPts  = [(x1, y, z) | (y, z) <- yz]
      frontFace = reverse [0 .. n - 1]
      backFace  = [n .. 2 * n - 1]
      sideFace i = let j = (i + 1) `mod` n in [i, j, n + j, n + i]
  in meshPolyhedron (frontPts ++ backPts) (frontFace : backFace : map sideFace [0 .. n - 1])

-- ---------------------------------------------------------------------------
-- True 180-deg Architectural Half-Section along the exact symmetry plane y = 0
-- (keep y >= 0, remove y < 0). Zero concave wrap-around -> fast pure-DAG order!
-- ---------------------------------------------------------------------------

rotundaCutProfile :: [(Double, Double)]
rotundaCutProfile =
  [ (27.40, -22.80)
  , (27.40,  -9.97)
  , (28.00,  -9.53), (28.90,  -9.09), (28.90,  -8.87), (27.40,  -8.87)
  , (27.40,  -0.60)
  , (28.00,  -0.16), (28.90,   0.28), (28.90,   0.50), (27.40,   0.50)
  , (27.40,   7.83)
  , (27.80,   8.40), (28.32,   8.87), (29.00,   9.06), (29.00,   9.20), (27.40,   9.20)
  , (24.60,   9.40), (24.60,  11.10)
  -- Inner wall backs the coffered vault (strictly outside R_back = 22.65)
  , (19.72,  11.10), (20.90,   8.60), (21.95,   5.50), (22.65,   1.80), (22.70,   0.40)
  -- Interior attic cornice at dome springing line (z = -0.20)
  , (21.25,   0.10), (21.25,  -0.45), (21.65,  -0.75)
  -- Interior attic wall
  , (21.65,  -8.40)
  -- Interior main order cornice
  , (21.15,  -8.60), (21.15,  -9.20), (21.65,  -9.50)
  -- Interior ground wall down to floor
  , (21.65, -21.80)
  , (21.65, -22.80)
  ]

carveInteriorNiches :: Mesh3D -> [(Double, Bool)] -> Draw Mesh3D
carveInteriorNiches m [] = pure m
carveInteriorNiches m ((angDeg, isRound):rest) = do
  let a = deg2rad angDeg
      cx = 21.80 * cos a
      cy = 21.80 * sin a
  cutter <- if isRound
    then meshCylinder (CylinderSpec (cx, cy, 0.0) 3.40 (-21.75) (-9.60) 20 1 True)
    else meshCylinder (CylinderSpec (cx, cy, 0.0) 3.90 (-21.75) (-9.60) 4 1 True)
  m' <- meshBool defaultBool BoolDifference m cutter
  carveInteriorNiches m' rest

buildHalfRotunda :: Mesh3D -> Draw Mesh3D
buildHalfRotunda halfCut = do
  fullDrum <- meshRevolve (RevolveSpec True True False) rotundaCutProfile (0.0, 2.0 * pi) 36
  -- 3 iconic interior exedrae in the y >= 0 half: 45 deg (round), 90 deg (rect), 135 deg (round)
  carved <- carveInteriorNiches fullDrum [(45.0, True), (90.0, False), (135.0, True)]
  meshBool defaultBool BoolDifference carved halfCut

domeShellProfile :: [(Double, Double)]
domeShellProfile =
  [ (24.60, 11.14)
  , (25.00, 11.40), (25.00, 11.65)
  , (23.25, 11.65), (23.25, 12.25)
  , (22.30, 12.25), (22.30, 13.00)
  , (21.10, 13.00), (21.10, 13.70)
  , (20.00, 13.70), (19.95, 14.60)
  , (18.80, 14.60), (18.80, 15.55)
  , (17.75, 15.55), (17.75, 16.75)
  , (16.30, 16.75)
  , (15.13, 17.66), (14.23, 18.32), (13.18, 19.01), (12.05, 19.69)
  , (10.89, 20.33), ( 9.78, 20.90), ( 8.76, 21.36), ( 5.95, 22.50)
  , ( 5.95, 23.00), ( 4.50, 23.00), ( 4.50, 21.40)
  , ( 5.40, 21.40), ( 7.80, 21.12), (11.35, 19.46), (14.60, 17.18), (17.40, 14.38)
  , (19.72, 11.14)
  ]

buildHalfDome :: Mesh3D -> Draw Mesh3D
buildHalfDome halfCut = do
  fullDome <- meshRevolve (RevolveSpec True True False) domeShellProfile (0.0, 2.0 * pi) 36
  meshBool defaultBool BoolDifference fullDome halfCut

-- ---------------------------------------------------------------------------
-- Parametric 28 x 5 Stepped Coffered Inner Dome (14 sectors in [0, 180 deg] = 70 coffers!)
-- ---------------------------------------------------------------------------

sphPt :: Double -> Double -> Double -> Pt3
sphPt r theta phi =
  let z0 = -0.20
      cp = cos phi
  in (r * cp * cos theta, r * cp * sin theta, z0 + r * sin phi)

cofferCell :: Double -> Double -> Double -> Double -> Int -> ([Pt3], [[Int]])
cofferCell t0 t1 p0 p1 baseIdx =
  let r0 = 21.55
      r2 = 22.34
      dt = t1 - t0
      dp = p1 - p0
      ring r f =
        [ sphPt r (t0 + f * dt) (p0 + f * dp)
        , sphPt r (t1 - f * dt) (p0 + f * dp)
        , sphPt r (t1 - f * dt) (p1 - f * dp)
        , sphPt r (t0 + f * dt) (p1 - f * dp)
        ]
      pts = ring r0 0.00 ++ ring r0 0.16 ++ ring r2 0.24
      connect a b =
        [ [baseIdx + a + i, baseIdx + b + i, baseIdx + b + j, baseIdx + a + j]
        | i <- [0 .. 3]
        , let j = (i + 1) `mod` 4
        ]
      backQuad = [[baseIdx + 8, baseIdx + 11, baseIdx + 10, baseIdx + 9]]
  in (pts, connect 0 4 ++ connect 4 8 ++ backQuad)

buildHalfCofferNodes :: MaterialSpec -> SilhouetteSpec -> Draw [MeshNode]
buildHalfCofferNodes mat sil =
  let nSec = 28 :: Int
      dTheta = 2.0 * pi / fromIntegral nSec
      rowBoundsDeg = [(5.0, 17.5), (17.5, 29.5), (29.5, 40.5), (40.5, 50.5), (50.5, 59.5)]
      clampT k i =
        let raw = fromIntegral (k + i) * dTheta
        in max 0.003 (min (pi - 0.003) raw)
      phiBand = map deg2rad [59.5, 65.0, 71.0, 76.8]
      nB = length phiBand
      buildCells [] _ accV accF = (concat (reverse accV), concat (reverse accF))
      buildCells ((t0, t1, p0, p1):xs) idx accV accF =
        let (vs, fs) = cofferCell t0 t1 p0 p1 idx
        in buildCells xs (idx + length vs) (vs : accV) (fs : accF)
      buildSector k = do
        let t0 = clampT k 0
            t1 = clampT k 1
            cells = [(t0, t1, deg2rad a, deg2rad b) | (a, b) <- rowBoundsDeg]
            (cVerts, cFaces) = buildCells cells 0 [] []
            baseU = length cVerts
            uVerts = [sphPt 21.55 t p | t <- [t0, t1], p <- phiBand]
            uFaces =
              [ let i0 = baseU + j
                    i1 = baseU + nB + j
                in [i0, i0 + 1, i1 + 1, i1]
              | j <- [0 .. nB - 2]
              ]
        m <- meshPolyhedron (cVerts ++ uVerts) (cFaces ++ uFaces)
        pure (MeshNode m idMat4 mat sil)
  in mapM buildSector ([0 .. 13] :: [Int])

buildHalfCofferMerged :: MaterialSpec -> SilhouetteSpec -> Draw [MeshNode]
buildHalfCofferMerged mat sil =
  let nSec = 28 :: Int
      dTheta = 2.0 * pi / fromIntegral nSec
      rowBoundsDeg = [(5.0, 17.5), (17.5, 29.5), (29.5, 40.5), (40.5, 50.5), (50.5, 59.5)]
      clampT k i =
        let raw = fromIntegral (k + i) * dTheta
        in max 0.003 (min (pi - 0.003) raw)
      phiBand = map deg2rad [59.5, 65.0, 71.0, 76.8]
      nB = length phiBand
      buildCells [] idx accV accF = (idx, concat (reverse accV), concat (reverse accF))
      buildCells ((t0, t1, p0, p1):xs) idx accV accF =
        let (vs, fs) = cofferCell t0 t1 p0 p1 idx
        in buildCells xs (idx + length vs) (vs : accV) (fs : accF)
      buildAll [] _ accV accF = (concat (reverse accV), concat (reverse accF))
      buildAll (k:ks) idx accV accF =
        let t0 = clampT k 0
            t1 = clampT k 1
            cells = [(t0, t1, deg2rad a, deg2rad b) | (a, b) <- rowBoundsDeg]
            (baseU, cVerts, cFaces) = buildCells cells idx [] []
            uVerts = [sphPt 21.55 t p | t <- [t0, t1], p <- phiBand]
            uFaces =
              [ let i0 = baseU + j
                    i1 = baseU + nB + j
                in [i0, i0 + 1, i1 + 1, i1]
              | j <- [0 .. nB - 2]
              ]
            nextIdx = baseU + length uVerts
        in buildAll ks nextIdx ((cVerts ++ uVerts) : accV) ((cFaces ++ uFaces) : accF)
      (allV, allF) = buildAll ([0 .. 13] :: [Int]) (0 :: Int) [] []
  in do
    m <- meshPolyhedron allV allF
    pure [MeshNode m idMat4 mat sil]

-- ---------------------------------------------------------------------------
-- Interior floor & paired marble columns (y >= 0 half)
-- ---------------------------------------------------------------------------

buildHalfFloor :: Mesh3D -> Draw Mesh3D
buildHalfFloor halfCut = do
  disc <- meshCylinder (CylinderSpec (0.0, 0.0, 0.0) 21.55 (-22.60) (-21.82) 32 1 True)
  meshBool defaultBool BoolDifference disc halfCut

interiorColProfile :: [(Double, Double)]
interiorColProfile =
  [ (0.001, -21.78)
  , (0.72, -21.78), (0.72, -21.50), (0.58, -21.30)
  , (0.54, -21.25), (0.48, -10.30)
  , (0.55, -10.15), (0.76,  -9.65), (0.80,  -9.52)
  , (0.001, -9.52)
  ]

buildInteriorColumnNodes :: MaterialSpec -> SilhouetteSpec -> Draw [MeshNode]
buildInteriorColumnNodes mat sil = do
  proto <- meshRevolve (RevolveSpec True True False) interiorColProfile (0.0, 2.0 * pi) 12
  let nicheAngles = [45.0, 90.0, 135.0]
      colAngles = concatMap (\a -> [a - 6.0, a + 6.0]) nicheAngles
      rCol = 20.65
  pure
    [ MeshNode proto (translateMat4 (rCol * cos (deg2rad a)) (rCol * sin (deg2rad a)) 0.0) mat sil
    | a <- colAngles
    ]

-- ---------------------------------------------------------------------------
-- Half-section Portico & Intermediate Block (y >= 0 half, 8 columns intact)
-- ---------------------------------------------------------------------------

columnProfile :: [(Double, Double)]
columnProfile =
  [ (0.001, -21.78)
  , (0.98, -21.78), (0.98, -21.55), (0.86, -21.42), (0.88, -21.26), (0.76, -21.12)
  , (0.72, -21.10), (0.69, -15.00), (0.63,  -8.65)
  , (0.70,  -8.55), (0.66,  -8.45), (0.82,  -7.95), (0.98,  -7.60), (1.06,  -7.55), (1.06,  -7.42)
  , (0.001, -7.42)
  ]

buildHalfPorticoColumns :: MaterialSpec -> SilhouetteSpec -> Draw [MeshNode]
buildHalfPorticoColumns mat sil = do
  proto <- meshRevolve (RevolveSpec True True False) columnProfile (0.0, 2.0 * pi) 12
  let ys4 = [2.22, 6.65, 11.08, 15.51]
      ys2 = [6.65, 15.51]
      coords = [(-46.82, y) | y <- ys4] ++ [(-42.28, y) | y <- ys2] ++ [(-37.75, y) | y <- ys2]
  pure [MeshNode proto (translateMat4 x y 0.0) mat sil | (x, y) <- coords]

buildHalfIntermediate :: Mesh3D -> Draw Mesh3D
buildHalfIntermediate drumCutter = do
  body <- meshBox (-34.00) (-21.00) 0.02 16.60 (-21.78) (-0.22)
  portalCut <- meshBox (-34.50) (-29.30) (-0.50) 5.40 (-21.45) (-7.45)
  nicheR <- meshCylinder (CylinderSpec (-34.00, 12.54, 0.0) 3.50 (-21.45) (-10.80) 20 1 True)
  nicheDomeR <- meshSphere (SphereSpec (-34.00, 12.54, -10.80) 3.50 20 10)
  b0 <- meshBool defaultBool BoolDifference body drumCutter
  b1 <- meshBool defaultBool BoolDifference b0 portalCut
  b2 <- meshBool defaultBool BoolDifference b1 nicheR
  meshBool defaultBool BoolDifference b2 nicheDomeR

buildHalfRearPediment :: Mesh3D -> Draw (Mesh3D, Mesh3D)
buildHalfRearPediment drumCutter = do
  let atticYZ = [(0.02, -0.20), (16.60, -0.20), (16.60, 4.20), (0.02, 6.85)]
  backRaw <- meshExtrudeX (-31.95) (-21.00) atticYZ
  backBlock <- meshBool defaultBool BoolDifference backRaw drumCutter
  let pedOuterYZ = [(0.02, -0.20), (17.70, -0.20), (0.02, 7.30)]
  pedFrame <- meshExtrudeX (-33.37) (-31.97) pedOuterYZ
  pure (backBlock, pedFrame)

buildHalfPorticoSuper :: Draw (Mesh3D, Mesh3D, Mesh3D, Mesh3D)
buildHalfPorticoSuper = do
  frieze  <- meshBox (-48.20) (-34.02) 0.02 17.40 (-7.40) (-4.82)
  cornice <- meshBox (-48.97) (-34.02) 0.02 18.10 (-4.80) (-4.42)
  let pedOuter = [(0.02, -4.40), (20.05, -4.40), (0.02, 3.10)]
      pedInner = [(0.02, -3.55), (16.60, -3.55), (0.02, 2.15)]
  pedSolid <- meshExtrudeX (-49.17) (-47.77) pedOuter
  pedCut   <- meshExtrudeX (-49.30) (-48.35) pedInner
  pediment <- meshBool defaultBool BoolDifference pedSolid pedCut
  let roofYZ = [(0.02, 3.05), (20.25, -4.38), (20.25, -3.95), (0.02, 3.55)]
  roof <- meshExtrudeX (-47.75) (-33.39) roofYZ
  pure (frieze, cornice, pediment, roof)

buildHalfDetails :: Mesh3D -> Draw (Mesh3D, Mesh3D, Mesh3D)
buildHalfDetails drumCutter = do
  podiumRaw <- meshBox (-48.20) (-21.00) 0.02 16.68 (-22.80) (-21.80)
  podium <- meshBool defaultBool BoolDifference podiumRaw drumCutter
  door   <- meshBox (-29.70) (-29.32) 0.02 4.80 (-21.43) (-7.47)
  winR   <- meshBox (-30.00) (-28.40) 16.62 16.82 0.50 2.70
  pure (podium, door, winR)

-- ---------------------------------------------------------------------------
-- Assemble True Half-Section Scene + Translucent 43.2m Inscribed Sphere
-- ---------------------------------------------------------------------------

buildHalfSectionScene :: Bool -> Draw (Scene3D, Mesh3D)
buildHalfSectionScene splitDrum = do
  halfCut    <- meshBox (-55.0) 35.0 (-35.0) 0.0 (-25.0) 26.0
  cutPosX    <- meshBox 0.002 35.0 (-35.0) 35.0 (-25.0) 26.0
  cutNegX    <- meshBox (-55.0) (-0.002) (-35.0) 35.0 (-25.0) 26.0
  drumCutter <- meshCylinder (CylinderSpec (0.0, 0.0, 0.0) 29.02 (-23.50) 12.00 36 1 True)
  drumFull   <- buildHalfRotunda halfCut
  drumParts  <- if splitDrum
                  then do
                    drumL <- meshBool defaultBool BoolDifference drumFull cutPosX
                    drumR <- meshBool defaultBool BoolDifference drumFull cutNegX
                    pure [drumL, drumR]
                  else pure [drumFull]
  domeFull   <- buildHalfDome halfCut
  domeParts  <- if splitDrum
                  then do
                    domeL <- meshBool defaultBool BoolDifference domeFull cutPosX
                    domeR <- meshBool defaultBool BoolDifference domeFull cutNegX
                    pure [domeL, domeR]
                  else pure [domeFull]
  inFloor    <- buildHalfFloor halfCut
  interm     <- buildHalfIntermediate drumCutter
  (rearBack, rearPed) <- buildHalfRearPediment drumCutter
  (frieze, cornice, frontPed, roof) <- buildHalfPorticoSuper
  (podium, door, winR) <- buildHalfDetails drumCutter
  -- Inscribed reference sphere (R = 19.80 inside the 20.65m interior columns, tangent-like visual)
  inscribedSph <- meshSphere (SphereSpec (0.0, 0.0, -0.20) 19.85 32 16)
  let travertine = matArch (rgb 0.85 0.79 0.69) 0.08 26.0 Gouraud
      cofferMat  = matArch (rgb 0.89 0.82 0.69) 0.06 20.0 Faceted
      stoneFlat  = matArch (rgb 0.87 0.82 0.73) 0.06 26.0 Faceted
      podiumMat  = matArch (rgb 0.68 0.65 0.60) 0.05 30.0 Faceted
      floorMat   = matArch (rgb 0.78 0.75 0.70) 0.08 30.0 Faceted
      granite    = matArch (rgb 0.69 0.67 0.64) 0.14 28.0 Gouraud
      marbleCol  = matArch (rgb 0.82 0.74 0.60) 0.16 28.0 Gouraud
      bronzeDome = matArch (rgb 0.55 0.60 0.57) 0.16 20.0 Gouraud
      terracotta = matArch (rgb 0.73 0.44 0.30) 0.08 26.0 Faceted
      doorMat    = matArch (rgb 0.34 0.25 0.19) 0.12 30.0 Faceted
      winMat     = matArch (rgb 0.22 0.25 0.28) 0.05 30.0 Faceted
      sMain      = archSil 0.30
      sFine      = archSil 0.20
      sCoffer    = archSil 0.16
  cofferNodes <- if splitDrum
                   then buildHalfCofferNodes cofferMat sCoffer
                   else buildHalfCofferMerged cofferMat sCoffer
  inColNodes  <- buildInteriorColumnNodes marbleCol sFine
  extColNodes <- buildHalfPorticoColumns granite sFine
  let baseScene = mempty
        { sceneMeshes =
            [ MeshNode m idMat4 travertine sMain | m <- drumParts ]
            ++ [ MeshNode m idMat4 bronzeDome sMain | m <- domeParts ]
            ++ [
              MeshNode inFloor  idMat4 floorMat   sFine
            , MeshNode interm   idMat4 stoneFlat  sMain
            , MeshNode rearBack idMat4 stoneFlat  sMain
            , MeshNode rearPed  idMat4 stoneFlat  sMain
            , MeshNode frieze   idMat4 stoneFlat  sFine
            , MeshNode cornice  idMat4 stoneFlat  sFine
            , MeshNode frontPed idMat4 stoneFlat  sMain
            , MeshNode roof     idMat4 terracotta sMain
            , MeshNode podium   idMat4 podiumMat  sFine
            , MeshNode door     idMat4 doorMat    sFine
            , MeshNode winR     idMat4 winMat     sFine
            ] ++ cofferNodes ++ inColNodes ++ extColNodes
        }
  pure (baseScene, inscribedSph)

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
  let light = LightingSpec (-0.35, -0.80, 0.72) 0.38 0.62
      rend  = RenderSpec HiddenLine OpaqueOnly Nothing Nothing
      view  = ViewSpec cam light rend Nothing
  renderScene view (Viewport w h) (scene <> lbl)

buildPlateBox :: Bool -> Draw Box2D
buildPlateBox splitDrum = do
  (baseScene, sph) <- buildHalfSectionScene splitDrum
  let sphMat = (matArch (rgba 0.16 0.54 0.85 0.24) 0.25 35.0 Gouraud)
                 { matTransparency = PerFacet }
      sphSil = SilhouetteSpec (Just (StrokeStyle (rgba 0.10 0.42 0.74 0.75) 0.45 [3.0, 2.0] JoinRound CapRound 4.0)) Nothing
      sceneWithSph = baseScene <> mempty { sceneMeshes = [MeshNode sph idMat4 sphMat sphSil] }
      camHero    = CameraSpec (-28.0, -155.0, 22.0) (-10.0, 2.0, -1.0) 26.0 (Just 35.0) Nothing Nothing
      camSection = CameraSpec (-11.0, -185.0,  1.5) (-11.0, 0.0, 0.0)  25.0 (Just 40.0) Nothing Nothing
      camVault   = CameraSpec ( 16.0, -110.0, -10.0) (-1.0, 5.0, 3.0)  28.0 (Just 28.0) Nothing Nothing
  p1 <- renderPanel baseScene    480.0 300.0 camHero    "Pantheon (Stage 2) - 180 deg Architectural Half-Section & 28x5 Coffered Dome"
  p2 <- renderPanel sceneWithSph 235.0 210.0 camSection "Cross-Section & Inscribed Sphere (PerFacet)"
  p3 <- renderPanel baseScene    235.0 210.0 camVault   "Coffered Vault, Oculus & Interior Exedrae"
  let bottomRow = hcat [p2, strutX 10.0, p3]
  pure (vcat [p1, strutY 10.0, bottomRow])

buildScene :: Draw Box2D
buildScene = buildPlateBox True

buildUnsplitScene :: Draw Box2D
buildUnsplitScene = buildPlateBox False
