module MollySpiralDemo
  ( buildScene
  , reliefScene
  ) where

import Data.List (foldl')
import MathDraw.Core
import MathDraw.Core.Tuning (TuningSpec (..))

-- =========================================================================
-- Molly Bloom's Monologue Spiral Wall (PSTricks pst-solides3d reproduction)
-- Pure MathDraw.Core v3 API:
--   - Planar floor with 16x16 red grid + 2 wrapped floor titles
--   - 16-segment clockwise spiral ribbon wall:
--       * Inner-facing (back/left) walls: yellow + normal text
--       * Outer-facing (front/right) walls: pink + mirrored text (back view)
--   - Strong perspective camera from front-right-above matching reference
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

matTranslate :: Vec3 -> Mat4
matTranslate (tx, ty, tz) =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , tx,  ty,  tz,  1.0
  ]

noBorderTuning :: TuningSpec
noBorderTuning = TuningSpec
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
  , tunPanelBorderWidthPt = 0.0
  }

defaultRender :: RenderSpec
defaultRender = RenderSpec
  { curveVisibility   = HiddenLine
  , outlineVisibility = OpaqueOnly
  , bgColor           = Nothing
  , renderFog         = Nothing
  }

defaultTextSpec :: TextSpec
defaultTextSpec = TextSpec (FontSpec BundledFont 0 []) (ShapingSpec [] Nothing Nothing Nothing) 10

poly3d :: StrokeStyle -> Maybe StrokeStyle -> [Pt3] -> Scene3D
poly3d vis hid pts =
  mempty { sceneCurves = [CurveNode (Curve3D pts []) vis hid False Nothing []] }

sampleNumSurface
  :: (Double -> Double -> Pt3)
  -> (Double, Double)
  -> (Double, Double)
  -> (Int, Int)
  -> (Bool, Bool)
  -> Draw Mesh3D
sampleNumSurface f (u0, u1) (v0, v1) (uSegs, vSegs) (uPer, vPer) =
  let uCount = uSegs + 1
      vCount = vSegs + 1
      us = [u0 + (u1 - u0) * fromIntegral i / fromIntegral uSegs | i <- [0 .. uSegs]]
      vs = [v0 + (v1 - v0) * fromIntegral j / fromIntegral vSegs | j <- [0 .. vSegs]]
      pts = [f u v | v <- vs, u <- us]
  in meshParamSurface ParamGridSpec
       { paramUCount    = uCount
       , paramVCount    = vCount
       , paramURange    = (u0, u1)
       , paramVRange    = (v0, v1)
       , paramPoints    = pts
       , paramNormals   = []
       , paramUPeriodic = uPer
       , paramVPeriodic = vPer
       }

wallHeight :: Double
wallHeight = 1.45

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
  wallMesh <- sampleNumSurface
    (\u v -> (x0 + along u * dx, y0 + along u * dy, v))
    (0.0, 1.0)
    (0.0, wallHeight)
    (1, 1)
    (False, False)

  let ink = rgb 0.04 0.04 0.05
  txtAsset <- shapeText (defaultTextSpec { textSizePt = 14.0 }) txt >>= assetGlyphRun ink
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
    (WrapStyle 1.0 (Just ink) ShowBack)
    (WrapAsset txtAsset)

  let wallMat = MaterialSpec
        { matBaseColor      = if mirrored then rgb 0.99 0.97 0.56 else col
        , matBackColor      = Just (if mirrored then col else rgb 0.99 0.77 0.79)
        , matSpecular       = 0.0
        , matShininess      = 32.0
        , matCreaseAngleDeg = 45.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerFacet
        , matShading        = Faceted
        }
      edgeSil = SilhouetteSpec (Just (strokeSolid (rgb 0.05 0.05 0.06) 0.75)) Nothing

  pure mempty
    { sceneMeshes  = [MeshNode wallMesh matIdentity wallMat edgeSil]
    , sceneWrapped = [wrapped]
    }

buildScene :: Bool -> Draw Box2D
buildScene reverseU = do
  -- 1. Floor slab at z = 0 with red 16x16 grid lines
  floorMesh <- sampleNumSurface
    (\x y -> (x, y, 0.0))
    (-8.0, 8.0)
    (-8.0, 8.0)
    (1, 1)
    (False, False)

  let floorMat = MaterialSpec
        { matBaseColor      = rgb 0.74 0.74 0.75
        , matBackColor      = Nothing
        , matSpecular       = 0.0
        , matShininess      = 32.0
        , matCreaseAngleDeg = 45.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerFacet
        , matShading        = Faceted
        }
      floorSil  = SilhouetteSpec (Just (strokeSolid (rgb 0.06 0.06 0.07) 0.90)) Nothing
      floorNode = mempty { sceneMeshes = [MeshNode floorMesh matIdentity floorMat floorSil] }

      gridPen = strokeSolid (rgb 0.88 0.14 0.12) 0.55
      gridVals = [-8.0 + fromIntegral i | i <- [0 .. 16 :: Int]]
      gridX = [poly3d gridPen Nothing [(-8.0, y, 0.008), (8.0, y, 0.008)] | y <- gridVals]
      gridY = [poly3d gridPen Nothing [(x, -8.0, 0.008), (x, 8.0, 0.008)] | x <- gridVals]

  -- 2. Two floor titles wrapped flat onto the floor corridors
  let ink = rgb 0.04 0.04 0.05
  mollyAsset <- shapeText (defaultTextSpec { textSizePt = 16.0 }) "le monologue de Molly" >>= assetGlyphRun ink
  let (mW0, mH0) = assetSizePt mollyAsset
      mAsp = mW0 / max 1.0 mH0
      mH   = 0.90
      mW   = min 9.0 (mH * mAsp)
  mollyWrap <- wrapOnto
    floorMesh
    (UVRect (-4.5) (-4.5 + mW) (-5.00) (-5.00 + mH))
    (WrapSpec 0.02 0.25)
    (WrapStyle 1.0 (Just ink) HideBack)
    (WrapAsset mollyAsset)

  -- Right corridor vertical title ("dans Ulysse de James Joyce") running along +y
  ulyssePatch <- sampleNumSurface
    (\u v -> (5.1 - v, u, 0.0))
    (-4.2, 5.4)
    (-0.7, 0.7)
    (1, 1)
    (False, False)
  ulysseAsset <- shapeText (defaultTextSpec { textSizePt = 16.0 }) "dans Ulysse de James Joyce" >>= assetGlyphRun ink
  let (uW0, uH0) = assetSizePt ulysseAsset
      uAsp = uW0 / max 1.0 uH0
      uH   = 0.90
      uW   = min 10.5 (uH * uAsp)
  ulysseWrap <- wrapOnto
    ulyssePatch
    (UVRect (-0.5 * uW) (0.5 * uW) (-0.5 * uH) (0.5 * uH))
    (WrapSpec 0.02 0.25)
    (WrapStyle 1.0 (Just ink) HideBack)
    (WrapAsset ulysseAsset)

  -- 3. All 16 spiral wall segments with wrapped text
  wallNodes <- mapM (buildWallNode reverseU) spiralWalls

  -- 4. Strong perspective camera from front-right-above matching reference
  let cam = CameraSpec
        { camEye             = (9.4, -21.0, 15.2)
        , camTarget          = (-0.4, -0.3, -0.2)
        , camFovDeg          = 38.0
        , camOrthoHalfHeight = Nothing
        , camNear            = Nothing
        , camFar             = Nothing
        }

      scene =
        floorNode
        <> foldl' (<>) mempty gridX
        <> foldl' (<>) mempty gridY
        <> mempty { sceneWrapped = [mollyWrap, ulysseWrap] }
        <> foldl' (<>) mempty wallNodes

      view = ViewSpec
        { viewCamera   = cam
        , viewLighting = LightingSpec (0.35, -0.70, 0.90) 0.85 0.15
        , viewRender   = defaultRender
        , viewTuning   = Nothing
        }

  renderScene view (Viewport (mm 210) (mm 120)) scene

-- A close-up of the first inscription. Keep the raised solids and the wall
-- separate so the GLB can be inspected edge-on and recolored independently.
reliefScene :: Draw (Scene3D, ViewSpec)
reliefScene = do
  let ink = rgb 0.04 0.04 0.05
  asset <- shapeText (defaultTextSpec { textSizePt = 36.0 }) "la mer \233carlate" >>= assetGlyphRun ink
  let (w0, h0) = assetSizePt asset
      width = w0 / h0
      x = width / 2.0 + 0.38
      y = 0.82
      panelCmds = [MoveTo (-x, -y), LineTo (x, -y), LineTo (x, y), LineTo (-x, y), ClosePath]
      depth = 0.22
      face col = MaterialSpec
        { matBaseColor      = col
        , matBackColor      = Nothing
        , matSpecular       = 0.0
        , matShininess      = 32.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerFacet
        , matShading        = Faceted
        }
      noSil = SilhouetteSpec Nothing Nothing
      cam = CameraSpec
        { camEye             = (2.5, -9.0, 6.5)
        , camTarget          = (0.0, 0.0, 0.0)
        , camFovDeg          = 35.0
        , camOrthoHalfHeight = Just (max (0.43 * x) (0.17 * x + 0.8))
        , camNear            = Nothing
        , camFar             = Nothing
        }
  panelReg <- regionFromPath FillNonZero (AssetFlattenSpec 10) panelCmds
  wall <- meshRegion (Just (ExtrudeSpec depth 1 True)) panelReg
  lettersReg <- regionFromAsset 1.0 asset
  letters <- meshRegion (Just (ExtrudeSpec 0.18 1 True)) lettersReg
  let scene = mempty
        { sceneMeshes =
            [ MeshNode wall    (matTranslate (0.0, 0.0, -depth))  (face (rgb 0.99 0.77 0.79)) noSil
            , MeshNode letters (matTranslate (-width / 2.0, -0.5, 0.0)) (face (rgb 0.84 0.50 0.14)) noSil
            ]
        }
      view = ViewSpec
        { viewCamera   = cam
        , viewLighting = LightingSpec (-0.55, 0.35, 1.0) 0.23 0.91
        , viewRender   = defaultRender
        , viewTuning   = Just noBorderTuning
        }
  pure (scene, view)
