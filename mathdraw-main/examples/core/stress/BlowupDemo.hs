module BlowupDemo
  ( buildScene
  ) where

import Data.List (foldl')
import MathDraw.Core

-- =========================================================================
-- Blow-up of P^2 at a point (reproducing Charles Staats's Asymptote figure)
-- Pure MathDraw.Core v3 API: single unified meshParamSurface (no manual
-- sBack/sFront split), orthographic CameraSpec, automatic HLR on UV isolines
-- and exceptional divisor, LaTeX assetFormula for \pi_1, and planar wrapOnto
-- for \mathbb{P}^2.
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

rMax :: Double
rMax = 8.0

scaleFactor :: Double
scaleFactor = 6.0

resN :: Int
resN = 10

vMin, vMax :: Double
vMin = -pi / 2.0
vMax =  pi / 2.0

-- Exact singularity-free equivalent of factor * atan(tan(theta) / factor) on [-pi/2, pi/2]
scaleTheta :: Double -> Double
scaleTheta th = scaleFactor * atan2 (sin th) (scaleFactor * cos th)

blowupPt :: Double -> Double -> Pt3
blowupPt r v =
  let th = 2.0 * atan (v * 2.0 / pi)
  in (r * cos th, r * sin th, scaleTheta th)

baseZ :: Double
baseZ = 2.0 * scaleTheta vMin  -- = -6 * pi

planeRadius :: Double
planeRadius = rMax + 1.0

projPt :: Double -> Double -> Pt3
projPt r v =
  let (x, y, _) = blowupPt r v
  in (x, y, baseZ)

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

mkOpenTexArrow :: Double -> Double -> Color -> Draw MarkerKind
mkOpenTexArrow wPt hPt col = do
  let item = Path2DItem
        { pathCmds   =
            [ MoveTo (0.0, 0.0)
            , QuadTo (0.55 * wPt, 0.42 * hPt) (wPt, 0.5 * hPt)
            , QuadTo (0.55 * wPt, 0.58 * hPt) (0.0, hPt)
            ]
        , pathFill   = Nothing
      , pathFillRule = FillNonZero
        , pathStroke = Just (strokeSolid col 1.05)
        }
  a <- assetPath [item]
  pure (ArrowMarker a wPt hPt col)

label3dAt :: Pt3 -> Pt2 -> Double -> Maybe Color -> Asset2D -> Scene3D
label3dAt pos off hPt mCol a =
  let (w0, h0) = assetSizePt a
      wPt = if h0 > 1.0e-6 then hPt * (w0 / h0) else hPt
  in mempty { sceneLabels = [Label3D pos off a wPt hPt mCol] }

buildScene :: Bool -> Draw Box2D
buildScene native = do
  -- 1. Single unified semi-transparent blow-up surface (NO manual sBack/sFront split)
  surfMesh <- sampleNumSurface
    blowupPt
    (-rMax, rMax)
    (vMin, vMax)
    (32, 48)
    (False, False)

  let surfMat = MaterialSpec
        { matBaseColor      = Color 0.91 0.91 0.93 0.48
        , matBackColor      = Nothing
        , matSpecular       = 0.14
        , matShininess      = 18.0
        , matCreaseAngleDeg = 60.0
        , matCelBands       = Nothing
        , matMeshEdge       = if native
                                then Just (ParameterGrid (strokeSolid (rgb 0.24 0.24 0.26) 0.34))
                                else Nothing
        , matTransparency   = PerFacet
        , matShading        = Gouraud
        }

      surfNode = mempty { sceneMeshes = [MeshNode surfMesh matIdentity surfMat (SilhouetteSpec Nothing Nothing)] }

  -- 2. Surface UV mesh isolines (exact Asymptote nu=10 per half => 20 u-intervals, 20 v-intervals)
  let meshVis = strokeSolid (rgb 0.24 0.24 0.26) 0.34
      meshHid = strokeSolid (Color 0.24 0.24 0.26 0.42) 0.28

      uVals = [-rMax + 2.0 * rMax * fromIntegral i / fromIntegral (2 * resN) | i <- [0 .. 2 * resN]]
      vVals = [vMin + (vMax - vMin) * fromIntegral j / fromIntegral (2 * resN) | j <- [0 .. 2 * resN]]

      -- Constant-u curves (skip u = 0 which is drawn separately as the thick exceptional divisor)
      uCurves =
        [ let pts = [blowupPt u (vMin + (vMax - vMin) * fromIntegral k / 64.0) | k <- [0 .. 64 :: Int]]
          in poly3d meshVis (Just meshHid) pts
        | u <- uVals, abs u > 1.0e-6
        ]
      -- Constant-v rulings (straight lines in 3D, exactly on the surface)
      vCurves =
        [ let pts = [blowupPt (-rMax + 2.0 * rMax * fromIntegral k / 32.0) v | k <- [0 .. 32 :: Int]]
          in poly3d meshVis (Just meshHid) pts
        | v <- vVals
        ]

  -- 3. Exceptional divisor along u = 0 (single unified segment, no manual split)
  let excPts = [blowupPt 0.0 (vMin + (vMax - vMin) * fromIntegral k / 48.0) | k <- [0 .. 48 :: Int]]
      excNode = poly3d (strokeSolid (rgb 0.16 0.16 0.18) 1.05)
                       (Just (strokeSolid (Color 0.16 0.16 0.18 0.55) 1.05))
                       excPts

  -- 4. Projection arrow \pi_1 from bottomPoint - 0.6*Z down to planeCenter + 0.6*Z
  let zTop = scaleTheta vMin - 0.6
      zBot = baseZ + 0.6
      arrowPen = strokeSolid (rgb 0.04 0.04 0.05) 1.05
  arrow <- mkOpenTexArrow 9.0 8.0 (strokeColor arrowPen)
  let arrowNode = mempty
        { sceneCurves =
            [ CurveNode
                (Curve3D [(0.0, 0.0, zTop), (0.0, 0.0, zBot)] [])
                arrowPen
                Nothing
                False
                Nothing
                [CurveMarker 1.0 arrow]
            ]
        }

  -- 5. Bottom plane P^2: square outline, 10 concentric circles, 20 radial lines
  let planePen = strokeSolid (rgb 0.08 0.08 0.10) 0.36
      pr = planeRadius
      planeOutline = poly3d planePen Nothing
        [ (-pr, -pr, baseZ), (-pr, pr, baseZ), (pr, pr, baseZ), (pr, -pr, baseZ), (-pr, -pr, baseZ) ]

      circleNodes =
        [ let rad = rMax * fromIntegral i / fromIntegral resN
              pts = [ (rad * cos a, rad * sin a, baseZ)
                    | k <- [0 .. 96 :: Int]
                    , let a = 2.0 * pi * fromIntegral k / 96.0
                    ]
          in poly3d planePen Nothing pts
        | i <- [1 .. resN]
        ]

      radialNodes =
        [ let v = vMin + (vMax - vMin) * fromIntegral j / fromIntegral (2 * resN)
          in poly3d planePen Nothing [projPt (-rMax) v, projPt rMax v]
        | j <- [0 .. 2 * resN - 1]
        ]

  -- 6. Labels: \pi_1 beside arrow (screen-facing Label3D) and \mathbb{P}^2 embedded flat on the plane
  piAsset <- assetFormula FormulaLaTeX "$\\pi_1$"
  let piLabel = label3dAt (0.0, 0.0, 0.5 * (zTop + zBot)) (-19.0, -3.0) 10.5 (Just (rgb 0.04 0.04 0.05)) piAsset

  p2Asset <- assetFormula FormulaLaTeX "$\\mathbb{P}^2$"
  planePatch <- sampleNumSurface
    (\x y -> (x, y, baseZ))
    (-pr, pr)
    (-pr, pr)
    (2, 2)
    (False, False)
  let (p2W0, p2H0) = assetSizePt p2Asset
      p2Aspect = p2W0 / max 1.0 p2H0
      p2H = 1.45
      p2W = p2H * p2Aspect
      cx = pr - 1.65
      cy = pr - 1.55
      p2Rect = UVRect (cx - 0.5 * p2W) (cx + 0.5 * p2W) (cy - 0.5 * p2H) (cy + 0.5 * p2H)
  p2Wrapped <- wrapOnto planePatch p2Rect (WrapSpec 0.02 0.25) (WrapStyle 1.0 (Just (rgb 0.06 0.06 0.08)) HideBack) (WrapAsset p2Asset)
  let p2Node = mempty { sceneWrapped = [p2Wrapped] }

  -- 7. Orthographic camera matching Asymptote's orthographic(5, -10, 4)
  let targetZ = -5.45
      cam = CameraSpec
        { camEye             = (25.0, -50.0, targetZ + 20.0)
        , camTarget          = (0.0, 0.0, targetZ)
        , camFovDeg          = 35.0
        , camOrthoHalfHeight = Just 17.8
        , camNear            = Nothing
        , camFar             = Nothing
        }

      scene =
        surfNode
        <> (if native then mempty else mconcat (uCurves ++ vCurves))
        <> excNode
        <> arrowNode
        <> planeOutline
        <> foldl' (<>) mempty circleNodes
        <> foldl' (<>) mempty radialNodes
        <> piLabel
        <> p2Node

      view = ViewSpec
        { viewCamera   = cam
        , viewLighting = LightingSpec (0.45, -0.85, 0.55) 0.62 0.38
        , viewRender   = RenderSpec HiddenLine OpaqueOnly Nothing Nothing
        , viewTuning   = Nothing
        }

  renderScene view (Viewport (mm 135) (mm 188)) scene
