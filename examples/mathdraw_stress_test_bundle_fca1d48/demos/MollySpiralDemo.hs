module MollySpiralDemo where

import Data.List (foldl')
import MathDraw.Core

-- =========================================================================
-- Molly Bloom's Monologue Spiral Wall (PSTricks pst-solides3d reproduction)
-- Pure MathDraw.Core API:
--   - Planar floor with 16x16 red grid + 2 wrapped floor titles
--   - 16-segment clockwise spiral ribbon wall:
--       * Inner-facing (back/left) walls: yellow + normal text
--       * Outer-facing (front/right) walls: pink + mirrored text (back view)
--   - Strong perspective camera from front-right-above matching reference
-- =========================================================================

poly3d :: StrokeStyle -> Maybe StrokeStyle -> [Pt3] -> Scene3D
poly3d vis hid pts = stroke3d vis hid (Curve3DData pts [])

wallHeight :: Double
wallHeight = 1.45

data WallSeg = WallSeg
  { wsStart    :: Pt2
  , wsEnd      :: Pt2
  , wsColor    :: Color
  , wsMirrored :: Bool
  , wsText     :: String
  }

spiralWalls :: [WallSeg]
spiralWalls =
  let yel = rgb 0.99 0.97 0.56
      pnk = rgb 0.99 0.77 0.79
  in [ -- Ring 1 (outermost): back & left face front-right camera (yellow, normal);
       -- front & right oriented away from camera (pink, mirrored text viewed from the back)
       WallSeg (-8,  8) ( 8,  8) yel False "O cet effrayant torrent tout au fond O et la mer écarlate"
     , WallSeg ( 8, -8) ( 8,  8) pnk True  "et jeune fille quand j'étais à Gibraltar"
     , WallSeg (-8, -8) ( 8, -8) pnk True  "les figuiers dans les jardins de l'Alameda et toutes"
     , WallSeg (-8, -8) (-8,  6) yel False "les ruelles bizarres les maisons roses et bleues et jaunes"
       -- Ring 2
     , WallSeg (-8,  6) ( 6,  6) yel False "et les roseraies et les jasmins et les géraniums"
     , WallSeg ( 6, -6) ( 6,  6) pnk True  "et les cactus et Gibraltar quand j'étais"
     , WallSeg (-6, -6) ( 6, -6) pnk True  "et une Fleur de la montagne oui"
     , WallSeg (-6, -6) (-6,  4) yel False "quand j'ai mis la rose dans mes cheveux"
       -- Ring 3
     , WallSeg (-6,  4) ( 4,  4) yel False "comme les filles Andalouses"
     , WallSeg ( 4, -4) ( 4,  4) pnk True  "ou en ai-je mis une rouge oui"
     , WallSeg (-4, -4) ( 4, -4) pnk True  "et comme il m'a embrassée"
     , WallSeg (-4, -4) (-4,  2) yel False "sous le mur mauresque"
       -- Ring 4 (innermost)
     , WallSeg (-4,  2) ( 2,  2) yel False "je me suis dit après"
     , WallSeg ( 2, -2) ( 2,  2) pnk True  "tout aussi bien"
     , WallSeg (-2, -2) ( 2, -2) pnk True  "lui qu'un autre"
     , WallSeg (-2, -2) (-2,  0) yel False "et alors je"
     ]

buildWallNode :: Bool -> WallSeg -> Draw Scene3D
buildWallNode reverseU (WallSeg (x0, y0) (x1, y1) col mirrored txt) = do
  let segLen = sqrt ((x1 - x0) ^ (2 :: Int) + (y1 - y0) ^ (2 :: Int))
      along u = if mirrored then 1 - u else u
      dx = x1 - x0
      dy = y1 - y0

  -- Follow the spiral clockwise, even on the two back-facing sides.
  wallMesh <- paramSurfaceNum
    (\u v -> (x0 + along u * dx, y0 + along u * dy, v))
    (0.0, 1.0)
    (0.0, wallHeight)
    (1, 1)
    (False, False)

  txtAsset <- textLayout txt 14.0
  let asp = assetWidthPt txtAsset / max 1.0 (assetHeightPt txtAsset)
      maxU = segLen * 0.90
      targetH = min (wallHeight * 0.62) (maxU / max 0.5 asp)
      usedLen = targetH * asp
      uPad = max 0.04 (0.5 * (segLen - usedLen) / segLen)
      vPad = 0.5 * (wallHeight - targetH)
      rect = uvRect (if reverseU then (1.0 - uPad,uPad) else (uPad, 1.0 - uPad)) (vPad, wallHeight - vPad)

  wrapped <- wrapWith
    wallMesh
    rect
    (WrapSpec 0.02 0.25)
    (WrapStyle 1.0 (Just (rgb 0.04 0.04 0.05)) ShowBack)
    (WrapAsset txtAsset)

  let wallMat = defaultMaterial
        { matBaseColor      = if mirrored then rgb 0.99 0.97 0.56 else col
        , matBackColor      = Just (if mirrored then col else rgb 0.99 0.77 0.79)
        , matSpecular       = 0.0
        , matShading        = Faceted
        , matCreaseAngleDeg = 45.0
        }
      edgePen = strokeSolid (rgb 0.05 0.05 0.06) 0.75

  pure $ (meshNode wallMesh |> material wallMat |> silhouette edgePen)
      <> wrappedNode wrapped

buildScene :: Bool -> Draw Diagram2D
buildScene reverseU = do
  -- 1. Floor slab at z = 0 with red 16x16 grid lines
  floorMesh <- paramSurfaceNum
    (\x y -> (x, y, 0.0))
    (-8.0, 8.0)
    (-8.0, 8.0)
    (1, 1)
    (False, False)

  let floorMat = defaultMaterial
        { matBaseColor      = rgb 0.74 0.74 0.75
        , matSpecular       = 0.0
        , matShading        = Faceted
        , matCreaseAngleDeg = 45.0
        }
      floorNode = meshNode floorMesh |> material floorMat
                    |> silhouette (strokeSolid (rgb 0.06 0.06 0.07) 0.90)

      gridPen = strokeSolid (rgb 0.88 0.14 0.12) 0.55
      gridVals = [-8.0 + fromIntegral i | i <- [0 .. 16 :: Int]]
      gridX = [poly3d gridPen Nothing [(-8.0, y, 0.008), (8.0, y, 0.008)] | y <- gridVals]
      gridY = [poly3d gridPen Nothing [(x, -8.0, 0.008), (x, 8.0, 0.008)] | x <- gridVals]

  -- 2. Two floor titles wrapped flat onto the floor corridors
  mollyAsset <- textLayout "le monologue de Molly" 16.0
  let mAsp = assetWidthPt mollyAsset / max 1.0 (assetHeightPt mollyAsset)
      mH   = 0.90
      mW   = min 9.0 (mH * mAsp)
  mollyWrap <- wrapWith
    floorMesh
    (uvRect (-4.5, -4.5 + mW) (-5.00, -5.00 + mH))
    (WrapSpec 0.02 0.25)
    (WrapStyle 1.0 (Just (rgb 0.04 0.04 0.05)) HideBack)
    (WrapAsset mollyAsset)

  -- Right corridor vertical title ("dans Ulysse de James Joyce") running along +y
  ulyssePatch <- paramSurfaceNum
    (\u v -> (5.1 - v, u, 0.0))
    (-4.2, 5.4)
    (-0.7, 0.7)
    (1, 1)
    (False, False)
  ulysseAsset <- textLayout "dans Ulysse de James Joyce" 16.0
  let uAsp = assetWidthPt ulysseAsset / max 1.0 (assetHeightPt ulysseAsset)
      uH   = 0.90
      uW   = min 10.5 (uH * uAsp)
  ulysseWrap <- wrapWith
    ulyssePatch
    (uvRect (-0.5 * uW, 0.5 * uW) (-0.5 * uH, 0.5 * uH))
    (WrapSpec 0.02 0.25)
    (WrapStyle 1.0 (Just (rgb 0.04 0.04 0.05)) HideBack)
    (WrapAsset ulysseAsset)

  -- 3. All 16 spiral wall segments with wrapped text
  wallNodes <- mapM (buildWallNode reverseU) spiralWalls

  -- 4. Strong perspective camera from front-right-above matching reference
  let cam = defaultCamera
        { camEye    = (9.4, -21.0, 15.2)
        , camTarget = (-0.4, -0.3, -0.2)
        , camFovDeg = 38.0
        }

      scene =
        ( floorNode
        <> foldl' (<>) mempty gridX
        <> foldl' (<>) mempty gridY
        <> wrappedNode mollyWrap
        <> wrappedNode ulysseWrap
        <> foldl' (<>) mempty wallNodes
        )
        |> camera cam
        |> lighting (LightingSpec (0.35, -0.70, 0.90) 0.85 0.15)

  diag <- renderWith defaultRender (viewport (mm 210) (mm 120)) scene
  pure diag

-- A close-up of the first inscription. Keep the raised solids and the wall
-- separate so the GLB can be inspected edge-on and recolored independently.
reliefScene :: Draw Scene3D
reliefScene = do
  asset <- textLayout "la mer écarlate" 36
  let width = assetWidthPt asset / assetHeightPt asset
      x = width / 2 + 0.38
      y = 0.82
      panel = ProfileRegion [(-x,-y),(x,-y),(x,y),(-x,y)] []
      depth = 0.22
      face col = defaultMaterial { matBaseColor = col, matShading = Faceted, matSpecular = 0 }
      cam = orthoCamera (2.5,-9,6.5) (0,0,0) (max (0.43*x) (0.17*x + 0.8))
  wall <- extrude defaultExtrude { extrudeHeight = depth } panel
  letters <- extrudeAsset defaultExtrude { extrudeHeight = 0.18 } 1 asset
  let backing = meshNode (translate3d (0,0,-depth) wall) |> material (face (rgb 0.99 0.77 0.79))
      relief = meshNode (translate3d (-width/2,-0.5,0) letters) |> material (face (rgb 0.84 0.50 0.14))
  pure $ (backing <> relief)
      |> camera cam
      |> lighting (LightingSpec (-0.55,0.35,1) 0.23 0.91)
      |> tuning defaultTuning { tunPanelBorderWidthPt = 0 }
