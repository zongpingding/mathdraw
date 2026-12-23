module MollySpiralDemo
  ( buildScene
  , reliefScene
  ) where

import MathDraw.Plain

-- =========================================================================
-- Molly Bloom's Monologue Spiral Wall (PSTricks pst-solides3d reproduction)
-- MathDraw.Plain API:
--   - Planar floor with 16x16 red grid + 2 wrapped floor titles
--   - 16-segment clockwise spiral ribbon wall:
--       * Inner-facing (back/left) walls: yellow + normal text
--       * Outer-facing (front/right) walls: pink + mirrored text (back view)
--   - Strong perspective camera from front-right-above matching reference
-- =========================================================================

wallHeight :: Double
wallHeight = 1.45

textInk :: Color
textInk = rgb 0.04 0.04 0.05

data WallSeg = WallSeg Pt2 Pt2 Color Bool String

spiralWalls :: [WallSeg]
spiralWalls =
  let yel = rgb 0.99 0.97 0.56
      pnk = rgb 0.99 0.77 0.79
  in [ -- Ring 1 (outermost): back & left face front-right camera (yellow, normal);
       -- front & right oriented away from camera (pink, mirrored text viewed from the back)
       WallSeg (-8,  8) ( 8,  8) yel False "O cet effrayant torrent tout au fond O et la mer \233carlate"
     , WallSeg ( 8, -8) ( 8,  8) pnk True  "et jeune fille quand j'\233tais \224 Gibraltar"
     , WallSeg (-8, -8) ( 8, -8) pnk True  "les figuiers dans les jardins de l'Alameda et toutes"
     , WallSeg (-8, -8) (-8,  6) yel False "les ruelles bizarres les maisons roses et bleues et jaunes"
       -- Ring 2
     , WallSeg (-8,  6) ( 6,  6) yel False "et les roseraies et les jasmins et les g\233raniums"
     , WallSeg ( 6, -6) ( 6,  6) pnk True  "et les cactus et Gibraltar quand j'\233tais"
     , WallSeg (-6, -6) ( 6, -6) pnk True  "et une Fleur de la montagne oui"
     , WallSeg (-6, -6) (-6,  4) yel False "quand j'ai mis la rose dans mes cheveux"
       -- Ring 3
     , WallSeg (-6,  4) ( 4,  4) yel False "comme les filles Andalouses"
     , WallSeg ( 4, -4) ( 4,  4) pnk True  "ou en ai-je mis une rouge oui"
     , WallSeg (-4, -4) ( 4, -4) pnk True  "et comme il m'a embrass\233e"
     , WallSeg (-4, -4) (-4,  2) yel False "sous le mur mauresque"
       -- Ring 4 (innermost)
     , WallSeg (-4,  2) ( 2,  2) yel False "je me suis dit apr\232s"
     , WallSeg ( 2, -2) ( 2,  2) pnk True  "tout aussi bien"
     , WallSeg (-2, -2) ( 2, -2) pnk True  "lui qu'un autre"
     , WallSeg (-2, -2) (-2,  0) yel False "et alors je"
     ]

buildWallNode :: Bool -> WallSeg -> Draw Scene3D
buildWallNode reverseU (WallSeg (x0, y0) (x1, y1) col mirrored txt) = do
  let segLen = sqrt ((x1 - x0) ^ (2 :: Int) + (y1 - y0) ^ (2 :: Int))
      along u = if mirrored then 1.0 - u else u
      dx = x1 - x0
      dy = y1 - y0

  -- Follow the spiral clockwise, even on the two back-facing sides.
  wallMesh <- sampleSurfaceNum
    (\u v -> (x0 + along u * dx, y0 + along u * dy, v))
    (0.0, 1.0)
    (0.0, wallHeight)
    (1, 1)
    (False, False)

  txtAsset <- assetText (defaultTextSpec { textSizePt = 14.0 }) textInk txt
  let (w0, h0) = assetSizePt txtAsset
      asp = w0 / max 1.0 h0
      maxU = segLen * 0.90
      targetH = min (wallHeight * 0.62) (maxU / max 0.5 asp)
      usedLen = targetH * asp
      uPad = max 0.04 (0.5 * (segLen - usedLen) / segLen)
      vPad = 0.5 * (wallHeight - targetH)
      (uMin, uMax) = if reverseU then (1.0 - uPad, uPad) else (uPad, 1.0 - uPad)
      rect = UVRect uMin uMax vPad (wallHeight - vPad)

  wrapped <- wrapOnto
    wallMesh
    rect
    (WrapSpec 0.02 0.25)
    (WrapStyle 1.0 (Just textInk) ShowBack)
    (WrapAsset txtAsset)

  let wallMat =
        defaultMaterial { matShininess = 32.0, matCreaseAngleDeg = 45.0 }
          |> withBaseColor (if mirrored then rgb 0.99 0.97 0.56 else col)
          |> withBackColor (Just (if mirrored then col else rgb 0.99 0.77 0.79))
          |> withSpecular 0.0
          |> withTransparency PerFacet
      edgeSil = silSolid (strokeSolid (rgb 0.05 0.05 0.06) 0.75)

  pure (meshNode wallMesh wallMat edgeSil <> wrappedNode wrapped)

buildScene :: Bool -> Draw Box2D
buildScene reverseU = do
  -- 1. Floor slab at z = 0 with red 16x16 grid lines
  floorMesh <- sampleSurfaceNum (\x y -> (x, y, 0.0)) (-8.0, 8.0) (-8.0, 8.0) (1, 1) (False, False)

  let floorMat =
        defaultMaterial { matShininess = 32.0, matCreaseAngleDeg = 45.0 }
          |> withBaseColor (rgb 0.74 0.74 0.75)
          |> withSpecular 0.0
          |> withTransparency PerFacet
      floorSil  = silSolid (strokeSolid (rgb 0.06 0.06 0.07) 0.90)
      floorNode = meshNode floorMesh floorMat floorSil

      gridPen = strokeSolid (rgb 0.88 0.14 0.12) 0.55
      gridVals = [-8.0 + fromIntegral i | i <- [0 .. 16 :: Int]]
      gridX = [seg3d gridPen Nothing (-8.0, y, 0.008) (8.0, y, 0.008) | y <- gridVals]
      gridY = [seg3d gridPen Nothing (x, -8.0, 0.008) (x, 8.0, 0.008) | x <- gridVals]

  -- 2. Two floor titles wrapped flat onto the floor corridors
  mollyAsset <- assetText (defaultTextSpec { textSizePt = 16.0 }) textInk "le monologue de Molly"
  let (mW0, mH0) = assetSizePt mollyAsset
      mAsp = mW0 / max 1.0 mH0
      mH   = 0.90
      mW   = min 9.0 (mH * mAsp)
  mollyWrap <- wrapOnto
    floorMesh
    (UVRect (-4.5) (-4.5 + mW) (-5.00) (-5.00 + mH))
    (WrapSpec 0.02 0.25)
    (WrapStyle 1.0 (Just textInk) HideBack)
    (WrapAsset mollyAsset)

  -- Right corridor vertical title ("dans Ulysse de James Joyce") running along +y
  ulyssePatch <- sampleSurfaceNum (\u v -> (5.1 - v, u, 0.0)) (-4.2, 5.4) (-0.7, 0.7) (1, 1) (False, False)
  ulysseAsset <- assetText (defaultTextSpec { textSizePt = 16.0 }) textInk "dans Ulysse de James Joyce"
  let (uW0, uH0) = assetSizePt ulysseAsset
      uAsp = uW0 / max 1.0 uH0
      uH   = 0.90
      uW   = min 10.5 (uH * uAsp)
  ulysseWrap <- wrapOnto
    ulyssePatch
    (UVRect (-0.5 * uW) (0.5 * uW) (-0.5 * uH) (0.5 * uH))
    (WrapSpec 0.02 0.25)
    (WrapStyle 1.0 (Just textInk) HideBack)
    (WrapAsset ulysseAsset)

  -- 3. All 16 spiral wall segments with wrapped text
  wallNodes <- mapM (buildWallNode reverseU) spiralWalls

  -- 4. Strong perspective camera from front-right-above matching reference
  let cam = defaultCamera
        { camEye    = (9.4, -21.0, 15.2)
        , camTarget = (-0.4, -0.3, -0.2)
        , camFovDeg = 38.0
        }

      scene = mconcat
        ( [floorNode]
          ++ gridX
          ++ gridY
          ++ [wrappedNode mollyWrap, wrappedNode ulysseWrap]
          ++ wallNodes
        )

      view =
        defaultView
          |> withCamera cam
          |> withLighting (LightingSpec (0.35, -0.70, 0.90) 0.85 0.15)

  renderScene view (Viewport (mm 210) (mm 120)) scene

-- A close-up of the first inscription. Keep the raised solids and the wall
-- separate so the GLB can be inspected edge-on and recolored independently.
reliefScene :: Draw (Scene3D, ViewSpec)
reliefScene = do
  asset <- assetText (defaultTextSpec { textSizePt = 36.0 }) textInk "la mer \233carlate"
  let (w0, h0) = assetSizePt asset
      width = w0 / h0
      x = width / 2.0 + 0.38
      y = 0.82
      depth = 0.22
      face col =
        defaultMaterial { matShininess = 32.0, matCreaseAngleDeg = 35.0 }
          |> withBaseColor col
          |> withSpecular 0.0
          |> withTransparency PerFacet
      cam =
        defaultCamera { camEye = (2.5, -9.0, 6.5), camTarget = (0.0, 0.0, 0.0) }
          |> withOrtho (max (0.43 * x) (0.17 * x + 0.8))
  panelReg <- regionRect (-x, -y) (x, y)
  wall <- meshRegion (Just (defaultExtrude { extrudeHeight = depth })) panelReg
  letters <- extrudeAsset (defaultExtrude { extrudeHeight = 0.18 }) 1.0 asset
  let scene =
        meshNodeAt (matTranslate (0.0, 0.0, -depth)) wall (face (rgb 0.99 0.77 0.79)) noSilhouette
          <> meshNodeAt (matTranslate (-width / 2.0, -0.5, 0.0)) letters (face (rgb 0.84 0.50 0.14)) noSilhouette
      view =
        defaultView
          |> withCamera cam
          |> withLighting (LightingSpec (-0.55, 0.35, 1.0) 0.23 0.91)
          |> withTuning (Just (defaultTuning { tunPanelBorderWidthPt = 0.0 }))
  pure (scene, view)
