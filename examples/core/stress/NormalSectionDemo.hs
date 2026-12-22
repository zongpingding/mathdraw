module NormalSectionDemo
  ( buildScene
  ) where

import Data.List (foldl')
import MathDraw.Core
import MathDraw.Core.Dual (Dual, evalSurfaceWithNormal)
import MathDraw.Core.Tuning (TuningSpec (..))

-- =========================================================================
-- Normal Sections of the Hyperbolic Paraboloid z = x * y
-- Reproducing classic differential geometry figure using Core v3 API.
-- Strict constraints:
--   1. Zero manual segment/face splitting for occlusion (all resolved by engine).
--   2. Zero MathDraw.Std.* dependencies (strictly MathDraw.Core* only).
-- =========================================================================

mm :: Double -> Double
mm x = x * (72.0 / 25.4)

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

withAlpha :: Double -> Color -> Color
withAlpha a (Color r g b _) = Color r g b a

strokeSolid :: Color -> Double -> StrokeStyle
strokeSolid c w = StrokeStyle c w [] JoinRound CapRound 4

withAlphaStroke :: Double -> StrokeStyle -> StrokeStyle
withAlphaStroke a s = s { strokeColor = withAlpha a (strokeColor s) }

matIdentity :: Mat4
matIdentity =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , 0.0, 0.0, 0.0, 1.0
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

saddleFn :: Dual -> Dual -> (Dual, Dual, Dual)
saddleFn u v = (u, v, u * v)

vAdd :: Vec3 -> Vec3 -> Vec3
vAdd (a, b, c) (d, e, f) = (a + d, b + e, c + f)

vScale :: Double -> Vec3 -> Vec3
vScale s (a, b, c) = (s * a, s * b, s * c)

vCross :: Vec3 -> Vec3 -> Vec3
vCross (a, b, c) (d, e, f) = (b * f - c * e, c * d - a * f, a * e - b * d)

vNorm :: Vec3 -> Vec3
vNorm (a, b, c) =
  let len = sqrt (a * a + b * b + c * c)
  in if len > 1.0e-12 then (a / len, b / len, c / len) else (0.0, 0.0, 1.0)

curveScene :: StrokeStyle -> Maybe StrokeStyle -> [CurveMarker] -> Curve3D -> Scene3D
curveScene vis hid mks geom =
  mempty { sceneCurves = [CurveNode geom vis hid False Nothing mks] }

segment3d :: Pt3 -> Pt3 -> Curve3D
segment3d a b = Curve3D [a, b] []

-- Exact normal section curve C_k = Pi_k \cap {z = x * y} through p0.
normalSectionCurve :: Pt3 -> Vec3 -> Vec3 -> Curve3D
normalSectionCurve p0@(x0, y0, _) nVec tk =
  let (nx, ny, nz) = nVec
      (tx, ty, _) = tk
      aCoef = nx * ny
      b0 = x0 * ny + y0 * nx - nz
      b1 = tx * ny + ty * nx
      c2 = tx * ty
      evalS s =
        let bVal = b0 + b1 * s
            cVal = c2 * s * s
            disc = bVal * bVal - 4.0 * aCoef * cVal
        in if disc < 0.0
             then Nothing
             else
               let denom = (-bVal) + sqrt disc
                   t = if abs denom < 1.0e-12 then 0.0 else (2.0 * cVal) / denom
                   p@(px, py, pz) = vAdd p0 (vAdd (vScale s tk) (vScale t nVec))
               in if abs px <= 1.001 && abs py <= 1.001 && abs pz <= 1.001
                    then Just p
                    else Nothing
      step = 0.02
      march dir = go step []
        where
          go s acc = case evalS (dir * s) of
            Just pt -> go (s + step) (pt : acc)
            Nothing -> acc
      negPts = march (-1.0)
      posPts = reverse (march 1.0)
      allPts = negPts ++ [p0] ++ posPts
  in Curve3D allPts []

-- Bounding cube [-1, 1]^3 wireframe edges.
cubeEdges :: StrokeStyle -> Scene3D
cubeEdges st =
  let corners =
        [ ((-1,-1,-1), ( 1,-1,-1))
        , (( 1,-1,-1), ( 1, 1,-1))
        , (( 1, 1,-1), (-1, 1,-1))
        , ((-1, 1,-1), (-1,-1,-1))
        , ((-1,-1, 1), ( 1,-1, 1))
        , (( 1,-1, 1), ( 1, 1, 1))
        , (( 1, 1, 1), (-1, 1, 1))
        , ((-1, 1, 1), (-1,-1, 1))
        , ((-1,-1,-1), (-1,-1, 1))
        , (( 1,-1,-1), ( 1,-1, 1))
        , (( 1, 1,-1), ( 1, 1, 1))
        , ((-1, 1,-1), (-1, 1, 1))
        ]
      hid = withAlphaStroke 0.45 st
  in foldl' (<>) mempty [curveScene st (Just hid) [] (segment3d a b) | (a, b) <- corners]

-- Axis tick marks along the 3 labeled cube edges.
axisTicks :: StrokeStyle -> Scene3D
axisTicks st =
  let vals = [-0.8, -0.6, -0.4, -0.2, 0.0, 0.2, 0.4, 0.6, 0.8]
      lenFor v = if abs v < 1.0e-6 then 0.06 else 0.035
      yTicks = [segment3d (v, -1.0, -1.0) (v, -1.0 + lenFor v, -1.0) | v <- vals]
      xTicks = [segment3d (1.0, v, -1.0) (1.0 - lenFor v, v, -1.0) | v <- vals]
      zTicks = [segment3d (-1.0, -1.0, v) (-1.0 + lenFor v, -1.0, v) | v <- vals]
  in foldl' (<>) mempty [curveScene st Nothing [] seg | seg <- yTicks ++ xTicks ++ zTicks]

-- The UV support, ruling lines and border all use the same grid knots.
gridSegments :: Int
gridSegments = 24

gridCoord :: Int -> Double
gridCoord i = -1.0 + 2.0 * (fromIntegral i / fromIntegral gridSegments)

saddleGrid :: StrokeStyle -> Scene3D
saddleGrid st =
  let coords = map gridCoord [0 .. gridSegments]
      uLines = [segment3d (c, -1.0, -c) (c, 1.0, c) | c <- coords]
      vLines = [segment3d (-1.0, c, -c) (1.0, c, c) | c <- coords]
      hid = withAlphaStroke 0.18 st
  in foldl' (<>) mempty [curveScene st (Just hid) [] seg | seg <- uLines ++ vLines]

sampleDualSurface
  :: (Dual -> Dual -> (Dual, Dual, Dual))
  -> (Double, Double)
  -> (Double, Double)
  -> (Int, Int)
  -> (Bool, Bool)
  -> Draw Mesh3D
sampleDualSurface f (u0, u1) (v0, v1) (uSegs, vSegs) (uPer, vPer) =
  let uCount = uSegs + 1
      vCount = vSegs + 1
      us = [u0 + (u1 - u0) * fromIntegral i / fromIntegral uSegs | i <- [0 .. uSegs]]
      vs = [v0 + (v1 - v0) * fromIntegral j / fromIntegral vSegs | j <- [0 .. vSegs]]
      samples = [evalSurfaceWithNormal f u v | v <- vs, u <- us]
      pts = map fst samples
      nrms = map snd samples
  in meshParamSurface ParamGridSpec
       { paramUCount    = uCount
       , paramVCount    = vCount
       , paramURange    = (u0, u1)
       , paramVRange    = (v0, v1)
       , paramPoints    = pts
       , paramNormals   = nrms
       , paramUPeriodic = uPer
       , paramVPeriodic = vPer
       }

mkTexLabel :: Pt3 -> String -> Double -> Color -> Draw Scene3D
mkTexLabel pos tex hPt col = do
  a <- assetFormula FormulaLaTeX tex
  let (w0, h0) = assetSizePt a
      wPt = if h0 > 1.0e-6 then hPt * (w0 / h0) else hPt
  pure (mempty { sceneLabels = [Label3D pos (0.0, 0.0) a wPt hPt (Just col)] })

mkTextLabel :: Pt3 -> String -> Double -> Color -> Draw Scene3D
mkTextLabel pos txt hPt col = do
  a <- shapeText (defaultTextSpec { textSizePt = hPt }) txt >>= assetGlyphRun col
  let (w0, h0) = assetSizePt a
      wPt = if h0 > 1.0e-6 then hPt * (w0 / h0) else hPt
  pure (mempty { sceneLabels = [Label3D pos (0.0, 0.0) a wPt hPt (Just col)] })

-- Keep the view direction fixed. At a 90 degree vertical FOV the normalized
-- offsets give the tangents needed to fit these anchors into the viewport.
fitView :: CameraSpec -> Viewport -> [Pt3] -> Draw CameraSpec
fitView cam vp@(Viewport w h) anchors = do
  let probe = cam { camFovDeg = 90.0 }
      padding = 22.0
      extent (x, y) = max (abs (2.0 * x - w) / (w - 2.0 * padding)) (abs (2.0 * y - h) / (h - 2.0 * padding))
  projected <- mapM (projectPoint probe vp) anchors
  case sequence projected of
    Just pts@(_:_) -> pure cam { camFovDeg = 360.0 / pi * atan (maximum (map extent pts)) }
    _ -> drawError (DrawError "INVALID_CAMERA" "Cannot frame the saddle anchors")

buildScene :: Draw Box2D
buildScene = do
  -- 1. Hyperbolic paraboloid z = x * y (UV support only, no shaded interior)
  let borderCol = withAlpha 0.92 (rgb 0.65 0.78 0.96)
      interval i j = (gridCoord i, gridCoord j)
      inside = interval 1 (gridSegments - 1)
      whole = interval 0 gridSegments
      low = interval 0 1
      high = interval (gridSegments - 1) gridSegments
      mkRect (u0, u1) (v0, v1) = UVRect u0 u1 v0 v1
      rects = [mkRect low whole, mkRect high whole, mkRect inside low, mkRect inside high]
  surf <- sampleDualSurface saddleFn whole whole (gridSegments, gridSegments) (False, False)
  -- Ink belongs on the surface itself, including the reverse side of the fold.
  let band rect = wrapOnto surf rect (WrapSpec 0.0 0.25) (WrapStyle 1.0 Nothing ShowBack)
                    (WrapPolygon [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] borderCol)
  bands <- mapM band rects

  -- 2. Base point P0 on upper-right wing & unit normal n
  let x0 = 0.54
      y0 = 0.44
      p0 = (x0, y0, x0 * y0)
      nVec = vNorm (-y0, -x0, 1.0)
      e1 = vNorm (1.0, 0.0, y0)
      e2 = vCross nVec e1
      nPlanes = 6 :: Int
      angles = [fromIntegral k * pi / fromIntegral nPlanes | k <- [0 .. nPlanes - 1]]

  -- 3. Pencil of normal planes (complete unsplit opaque quads intersecting along n)
  let mkPlane theta =
        let tk = vAdd (vScale (cos theta) e1) (vScale (sin theta) e2)
            ctr = vAdd p0 (vScale 0.14 nVec)
            hw = 0.34
            hh = 0.28
            q0 = vAdd ctr (vAdd (vScale (-hw) tk) (vScale (-hh) nVec))
            q1 = vAdd ctr (vAdd (vScale   hw  tk) (vScale (-hh) nVec))
            q2 = vAdd ctr (vAdd (vScale   hw  tk) (vScale   hh  nVec))
            q3 = vAdd ctr (vAdd (vScale (-hw) tk) (vScale   hh  nVec))
        in meshPolyhedron (PolyhedronSpec Nothing) [q0, q1, q2, q3] [[0, 1, 2, 3]]
  planes <- mapM mkPlane angles

  -- 4. Normal-section curves C_k (complete unsplit curves on z = x * y)
  let magStyle = strokeSolid (rgb 0.78 0.0 0.78) 1.7
      secCurves =
        [ let tk = vAdd (vScale (cos theta) e1) (vScale (sin theta) e2)
          in curveScene magStyle Nothing [] (normalSectionCurve p0 nVec tk)
        | theta <- angles
        ]

  -- 5. Normal vector line + arrowhead (complete unsplit segment passing through surface & planes)
  let nBot = vAdd p0 (vScale (-0.82) nVec)
      nTop = vAdd p0 (vScale   0.85  nVec)
      nStyle = strokeSolid (rgb 0.04 0.04 0.05) 2.2
      nMarker = CurveMarker 1.0 (ConeMarker3D 0.036 0.14 (rgb 0.04 0.04 0.05) ConeAlignChord)
      nCurve = curveScene nStyle Nothing [nMarker] (segment3d nBot nTop)

  -- 6. Labels (LaTeX math symbols & tick labels)
  lblN  <- mkTexLabel (vAdd nTop (0.14, 0.0, -0.06)) "$\\mathbf{n}$" 14.0 (rgb 0.05 0.05 0.06)
  lblX  <- mkTexLabel (1.06, 0.56, -0.82) "$x$" 13.0 (rgb 0.05 0.05 0.06)
  lblY  <- mkTexLabel (-0.72, -1.04, -0.80) "$y$" 13.0 (rgb 0.05 0.05 0.06)
  lblZ  <- mkTexLabel (-0.86, 0.90, 0.88) "$z$" 13.0 (rgb 0.05 0.05 0.06)
  lblA  <- mkTexLabel (0.04, -1.08, -1.36) "$\\mathrm{a}$" 16.0 (rgb 0.05 0.05 0.06)

  tY0   <- mkTextLabel (0.0, -1.08, -1.16) "0" 10.5 (rgb 0.08 0.08 0.10)
  tYm1  <- mkTextLabel (-1.0, -1.08, -1.12) "-1" 10.5 (rgb 0.08 0.08 0.10)
  tYp1  <- mkTextLabel (0.96, -1.08, -1.18) "1" 10.5 (rgb 0.08 0.08 0.10)
  tX0   <- mkTextLabel (1.16, 0.0, -1.08) "0" 10.5 (rgb 0.08 0.08 0.10)
  tXm1  <- mkTextLabel (1.12, -1.0, -1.10) "-1" 10.5 (rgb 0.08 0.08 0.10)
  tXp1  <- mkTextLabel (1.16, 1.0, -1.02) "1" 10.5 (rgb 0.08 0.08 0.10)
  tZ0   <- mkTextLabel (-1.18, -1.0, 0.0) "0" 10.5 (rgb 0.08 0.08 0.10)
  tZm1  <- mkTextLabel (-1.18, -1.0, -0.84) "-1" 10.5 (rgb 0.08 0.08 0.10)
  tZp1  <- mkTextLabel (-1.18, -1.0, 1.0) "1" 10.5 (rgb 0.08 0.08 0.10)

  -- 7. Assemble complete scene
  let planeMat = MaterialSpec
        { matBaseColor      = rgb 0.95 0.80 0.97
        , matBackColor      = Nothing
        , matSpecular       = 0.0
        , matShininess      = 32.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerFacet
        , matShading        = Faceted
        }
      planeSil  = SilhouetteSpec (Just (strokeSolid (rgb 0.42 0.32 0.45) 0.45)) Nothing
      gridStyle = strokeSolid (rgb 0.14 0.15 0.17) 0.38
      boxStyle  = strokeSolid (rgb 0.20 0.20 0.22) 0.50

      planeNodes = mempty { sceneMeshes = [MeshNode pl matIdentity planeMat planeSil | pl <- planes] }
      borderNodes = mempty { sceneWrapped = bands }
      curveNodes = foldl' (<>) mempty secCurves
      labelNodes = foldl' (<>) mempty
        [lblN, lblX, lblY, lblZ, lblA, tY0, tYm1, tYp1, tX0, tXm1, tXp1, tZ0, tZm1, tZp1]

      vp = Viewport (mm 155) (mm 175)
      corners = [(x, y, z) | x <- [-1.0, 1.0], y <- [-1.0, 1.0], z <- [-1.0, 1.0]]
      anchors = [(-1.18, -1.0, 1.0), (1.16, -1.0, -1.1), (0.04, -1.08, -1.36), nTop] ++ corners
      baseCam = CameraSpec
        { camEye             = (2.4, -6.75, 2.0)
        , camTarget          = (-0.10, 0.0, -0.26)
        , camFovDeg          = 35.0
        , camOrthoHalfHeight = Nothing
        , camNear            = Nothing
        , camFar             = Nothing
        }
  cam <- fitView baseCam vp anchors
  let scene =
        borderNodes
        <> saddleGrid gridStyle
        <> planeNodes
        <> curveNodes
        <> nCurve
        <> cubeEdges boxStyle
        <> axisTicks boxStyle
        <> labelNodes
      view = ViewSpec
        { viewCamera   = cam
        , viewLighting = LightingSpec (0.3, -0.6, 1.0) 0.82 0.18
        , viewRender   = defaultRender
        , viewTuning   = Just noBorderTuning
        }

  renderScene view vp scene
