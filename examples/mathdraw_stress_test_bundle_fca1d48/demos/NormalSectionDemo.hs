module NormalSectionDemo where

import Data.List (foldl')
import MathDraw.Core
import MathDraw.Core.Dual (Dual)

-- =========================================================================
-- Normal Sections of the Hyperbolic Paraboloid z = x * y
-- Reproducing classic differential geometry figure using pure MathDraw API.
-- Strict constraints:
--   1. Zero manual segment/face splitting for occlusion (all resolved by engine).
--   2. Zero internal primitive hacks (only public MathDraw.Core API).
-- =========================================================================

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
  in if len > 1.0e-12 then (a / len, b / len, c / len) else (0, 0, 1)

-- Exact normal section curve C_k = Pi_k \cap {z = x * y} through p0.
normalSectionCurve :: Pt3 -> Vec3 -> Vec3 -> Curve3DData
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
  in curve3dFromPts allPts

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
  in foldl' (<>) mempty [stroke3d st (Just hid) (segment3d a b) | (a, b) <- corners]

-- Axis tick marks along the 3 labeled cube edges.
axisTicks :: StrokeStyle -> Scene3D
axisTicks st =
  let vals = [-0.8, -0.6, -0.4, -0.2, 0.0, 0.2, 0.4, 0.6, 0.8]
      lenFor v = if abs v < 1.0e-6 then 0.06 else 0.035
      yTicks = [segment3d (v, -1.0, -1.0) (v, -1.0 + lenFor v, -1.0) | v <- vals]
      xTicks = [segment3d (1.0, v, -1.0) (1.0 - lenFor v, v, -1.0) | v <- vals]
      zTicks = [segment3d (-1.0, -1.0, v) (-1.0 + lenFor v, -1.0, v) | v <- vals]
  in foldl' (<>) mempty [stroke3d st Nothing seg | seg <- yTicks ++ xTicks ++ zTicks]

-- The UV support, ruling lines and border all use the same grid knots.
gridSegments :: Int
gridSegments = 24

gridCoord :: Int -> Double
gridCoord i = -1 + 2 * (fromIntegral i / fromIntegral gridSegments)

saddleGrid :: StrokeStyle -> Scene3D
saddleGrid st =
  let coords = map gridCoord [0 .. gridSegments]
      uLines = [segment3d (c, -1.0, -c) (c, 1.0, c) | c <- coords]
      vLines = [segment3d (-1.0, c, -c) (1.0, c, c) | c <- coords]
      hid = withAlphaStroke 0.18 st
  in foldl' (<>) mempty [stroke3d st (Just hid) seg | seg <- uLines ++ vLines]

-- Keep the view direction fixed. At a 90 degree vertical FOV the normalized
-- offsets give the tangents needed to fit these anchors into the viewport.
fitView :: CameraSpec -> Viewport -> [Pt3] -> Draw CameraSpec
fitView cam vp@(Viewport w h) anchors = do
  let probe = cam { camFovDeg = 90 }
      padding = 22
      extent (x,y) = max (abs (2*x-w) / (w-2*padding)) (abs (2*y-h) / (h-2*padding))
  projected <- mapM (projectPoint probe vp) anchors
  case sequence projected of
    Just pts@(_:_) -> pure cam { camFovDeg = 360 / pi * atan (maximum (map extent pts)) }
    _ -> drawError (DrawError "INVALID_CAMERA" "Cannot frame the saddle anchors")

buildScene :: Draw Diagram2D
buildScene = do
  -- 1. Hyperbolic paraboloid z = x * y (UV support only, no shaded interior)
  let borderCol = withAlpha 0.92 (rgb 0.65 0.78 0.96)
      interval i j = (gridCoord i, gridCoord j)
      inside = interval 1 (gridSegments - 1)
      whole = interval 0 gridSegments
      low = interval 0 1
      high = interval (gridSegments - 1) gridSegments
      rects = [uvRect low whole, uvRect high whole, uvRect inside low, uvRect inside high]
  surf <- paramSurface saddleFn whole whole (gridSegments, gridSegments) (False, False)
  -- Ink belongs on the surface itself, including the reverse side of the fold.
  let band rect = wrapWith surf rect defaultWrap { wrapLift = 0 } defaultWrapStyle { wrapBack = ShowBack }
                    (WrapPolygon [(0,0), (1,0), (1,1), (0,1)] borderCol)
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
        in polyhedron [q0, q1, q2, q3] [[0, 1, 2, 3]]
  planes <- mapM mkPlane angles

  -- 4. Normal-section curves C_k (complete unsplit curves on z = x * y)
  let magStyle = strokeSolid (rgb 0.78 0.0 0.78) 1.7
      secCurves =
        [ let tk = vAdd (vScale (cos theta) e1) (vScale (sin theta) e2)
          in stroke3d magStyle Nothing (normalSectionCurve p0 nVec tk)
        | theta <- angles
        ]

  -- 5. Normal vector line + arrowhead (complete unsplit segment passing through surface & planes)
  let nBot = vAdd p0 (vScale (-0.82) nVec)
      nTop = vAdd p0 (vScale   0.85  nVec)
      nStyle = strokeSolid (rgb 0.04 0.04 0.05) 2.2
      nCurve = stroke3d nStyle Nothing (segment3d nBot nTop)
                 |> endMarker (ConeMarker3D 0.036 0.14 (rgb 0.04 0.04 0.05))

  -- 6. Labels (LaTeX math symbols & tick labels)
  lblN  <- texLabel3d (vAdd nTop (0.14, 0.0, -0.06)) "\\mathbf{n}" 14.0 (rgb 0.05 0.05 0.06)
  lblX  <- texLabel3d (1.06, 0.56, -0.82) "x" 13.0 (rgb 0.05 0.05 0.06)
  lblY  <- texLabel3d (-0.72, -1.04, -0.80) "y" 13.0 (rgb 0.05 0.05 0.06)
  lblZ  <- texLabel3d (-0.86, 0.90, 0.88) "z" 13.0 (rgb 0.05 0.05 0.06)
  lblA  <- texLabel3d (0.04, -1.08, -1.36) "\\mathrm{a}" 16.0 (rgb 0.05 0.05 0.06)

  tY0   <- textLabel3d (0.0, -1.08, -1.16) "0" 10.5 (rgb 0.08 0.08 0.10)
  tYm1  <- textLabel3d (-1.0, -1.08, -1.12) "-1" 10.5 (rgb 0.08 0.08 0.10)
  tYp1  <- textLabel3d (0.96, -1.08, -1.18) "1" 10.5 (rgb 0.08 0.08 0.10)
  tX0   <- textLabel3d (1.16, 0.0, -1.08) "0" 10.5 (rgb 0.08 0.08 0.10)
  tXm1  <- textLabel3d (1.12, -1.0, -1.10) "-1" 10.5 (rgb 0.08 0.08 0.10)
  tXp1  <- textLabel3d (1.16, 1.0, -1.02) "1" 10.5 (rgb 0.08 0.08 0.10)
  tZ0   <- textLabel3d (-1.18, -1.0, 0.0) "0" 10.5 (rgb 0.08 0.08 0.10)
  tZm1  <- textLabel3d (-1.18, -1.0, -0.84) "-1" 10.5 (rgb 0.08 0.08 0.10)
  tZp1  <- textLabel3d (-1.18, -1.0, 1.0) "1" 10.5 (rgb 0.08 0.08 0.10)

  -- 7. Assemble complete scene
  let planeMat = defaultMaterial
        { matBaseColor = rgb 0.95 0.80 0.97
        , matSpecular  = 0.0
        , matShading   = Faceted
        }
      planeEdge = strokeSolid (rgb 0.42 0.32 0.45) 0.45
      gridStyle = strokeSolid (rgb 0.14 0.15 0.17) 0.38
      boxStyle  = strokeSolid (rgb 0.20 0.20 0.22) 0.50

      planeNodes = foldl' (<>) mempty
        [ meshNode pl |> material planeMat |> silhouette planeEdge
        | pl <- planes
        ]
      borderNodes = foldMap wrappedNode bands
      curveNodes = foldl' (<>) mempty secCurves
      labelNodes = foldl' (<>) mempty
        [lblN, lblX, lblY, lblZ, lblA, tY0, tYm1, tYp1, tX0, tXm1, tXp1, tZ0, tZm1, tZp1]

      vp = viewport (mm 155) (mm 175)
      corners = [(x,y,z) | x <- [-1,1], y <- [-1,1], z <- [-1,1]]
      anchors = [(-1.18,-1,1), (1.16,-1,-1.1), (0.04,-1.08,-1.36), nTop] ++ corners
  cam <- fitView defaultCamera { camEye = (2.4,-6.75,2), camTarget = (-0.10,0,-0.26) } vp anchors
  let scene =
        ( borderNodes
        <> saddleGrid gridStyle
        <> planeNodes
        <> curveNodes
        <> nCurve
        <> cubeEdges boxStyle
        <> axisTicks boxStyle
        <> labelNodes
        )
        |> camera cam
        |> lighting (LightingSpec (0.3, -0.6, 1.0) 0.82 0.18)
        |> tuning defaultTuning { tunPanelBorderWidthPt = 0 }

  renderWith defaultRender vp scene
