module NormalSectionDemo
  ( buildScene
  ) where

import MathDraw.Plain

-- =========================================================================
-- Normal Sections of the Hyperbolic Paraboloid z = x * y
-- Reproducing classic differential geometry figure using MathDraw.Plain.
-- Strict constraints:
--   1. Zero manual segment/face splitting for occlusion (all resolved by engine).
--   2. Pure MathDraw.Plain API.
-- =========================================================================

withAlphaStroke :: Double -> StrokeStyle -> StrokeStyle
withAlphaStroke a s = s { strokeColor = withAlpha a (strokeColor s) }

saddleFn :: Dual -> Dual -> (Dual, Dual, Dual)
saddleFn u v = (u, v, u * v)

curveScene :: StrokeStyle -> Maybe StrokeStyle -> [CurveMarker] -> Curve3D -> Scene3D
curveScene vis hid mks geom =
  mempty { sceneCurves = [CurveNode geom vis hid False Nothing mks] }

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
            Just p  -> go (s + step) (p : acc)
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
  in mconcat [seg3d st (Just hid) a b | (a, b) <- corners]

-- Axis tick marks along the 3 labeled cube edges.
axisTicks :: StrokeStyle -> Scene3D
axisTicks st =
  let vals = [-0.8, -0.6, -0.4, -0.2, 0.0, 0.2, 0.4, 0.6, 0.8]
      lenFor v = if abs v < 1.0e-6 then 0.06 else 0.035
      yTicks = [((v, -1.0, -1.0), (v, -1.0 + lenFor v, -1.0)) | v <- vals]
      xTicks = [((1.0, v, -1.0), (1.0 - lenFor v, v, -1.0)) | v <- vals]
      zTicks = [((-1.0, -1.0, v), (-1.0 + lenFor v, -1.0, v)) | v <- vals]
  in mconcat [seg3d st Nothing a b | (a, b) <- yTicks ++ xTicks ++ zTicks]

-- The UV support, ruling lines and border all use the same grid knots.
gridSegments :: Int
gridSegments = 24

gridCoord :: Int -> Double
gridCoord i = -1.0 + 2.0 * (fromIntegral i / fromIntegral gridSegments)

saddleGrid :: StrokeStyle -> Scene3D
saddleGrid st =
  let coords = map gridCoord [0 .. gridSegments]
      uLines = [((c, -1.0, -c), (c, 1.0, c)) | c <- coords]
      vLines = [((-1.0, c, -c), (1.0, c, c)) | c <- coords]
      hid = withAlphaStroke 0.18 st
  in mconcat [seg3d st (Just hid) a b | (a, b) <- uLines ++ vLines]

mkTexLabel :: Pt3 -> String -> Double -> Color -> Draw Scene3D
mkTexLabel pos tex hPt col = do
  a <- assetFormula FormulaLaTeX tex
  let (w0, h0) = assetSizePt a
      wPt = if h0 > 1.0e-6 then hPt * (w0 / h0) else hPt
  pure (labelNode (Label3D pos (0.0, 0.0) a wPt hPt (Just col)))

mkTextLabel :: Pt3 -> String -> Double -> Color -> Draw Scene3D
mkTextLabel pos txt hPt col = do
  a <- assetText (defaultTextSpec { textSizePt = hPt }) col txt
  let (w0, h0) = assetSizePt a
      wPt = if h0 > 1.0e-6 then hPt * (w0 / h0) else hPt
  pure (labelNode (Label3D pos (0.0, 0.0) a wPt hPt (Just col)))

-- Keep the view direction fixed. At a 90 degree vertical FOV the normalized
-- offsets give the tangents needed to fit these anchors into the viewport.
fitAnchorFov :: CameraSpec -> Viewport -> [Pt3] -> Draw CameraSpec
fitAnchorFov cam vp@(Viewport w h) anchors = do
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
  surf <- sampleSurface saddleFn whole whole (gridSegments, gridSegments) (False, False)
  -- Ink belongs on the surface itself, including the reverse side of the fold.
  let band rect = wrapOnto surf rect (WrapSpec 0.0 0.25) (WrapStyle 1.0 Nothing ShowBack)
                    (WrapPolygon [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] borderCol)
  bands <- mapM band rects

  -- 2. Base point P0 on upper-right wing & unit normal n
  let x0 = 0.54
      y0 = 0.44
      p0 = (x0, y0, x0 * y0)
      nVec = vUnit (-y0, -x0, 1.0)
      e1 = vUnit (1.0, 0.0, y0)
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
        in meshPolyhedron defaultPolyhedron [q0, q1, q2, q3] [[0, 1, 2, 3]]
  planes <- mapM mkPlane angles

  -- 4. Normal-section curves C_k (complete unsplit curves on z = x * y)
  let magStyle = strokeSolid (rgb 0.78 0.0 0.78) 1.7
      secCurves =
        [ let tk = vAdd (vScale (cos theta) e1) (vScale (sin theta) e2)
          in curveNode (normalSectionCurve p0 nVec tk) magStyle Nothing
        | theta <- angles
        ]

  -- 5. Normal vector line + arrowhead (complete unsplit segment passing through surface & planes)
  let nBot = vAdd p0 (vScale (-0.82) nVec)
      nTop = vAdd p0 (vScale   0.85  nVec)
      nStyle = strokeSolid (rgb 0.04 0.04 0.05) 2.2
      nMarker = CurveMarker 1.0 (ConeMarker3D 0.036 0.14 (rgb 0.04 0.04 0.05) ConeAlignChord)
      nCurve = curveScene nStyle Nothing [nMarker] (Curve3D [nBot, nTop] [])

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
  let planeMat =
        defaultMaterial { matShininess = 32.0, matCreaseAngleDeg = 35.0 }
          |> withBaseColor (rgb 0.95 0.80 0.97)
          |> withSpecular 0.0
          |> withTransparency PerFacet
      planeSil  = silSolid (strokeSolid (rgb 0.42 0.32 0.45) 0.45)
      gridStyle = strokeSolid (rgb 0.14 0.15 0.17) 0.38
      boxStyle  = strokeSolid (rgb 0.20 0.20 0.22) 0.50

      planeNodes = mconcat [meshNode pl planeMat planeSil | pl <- planes]
      borderNodes = mconcat (map wrappedNode bands)
      labelNodes = mconcat
        [lblN, lblX, lblY, lblZ, lblA, tY0, tYm1, tYp1, tX0, tXm1, tXp1, tZ0, tZm1, tZp1]

      vp = Viewport (mm 155) (mm 175)
      corners = [(x, y, z) | x <- [-1.0, 1.0], y <- [-1.0, 1.0], z <- [-1.0, 1.0]]
      anchors = [(-1.18, -1.0, 1.0), (1.16, -1.0, -1.1), (0.04, -1.08, -1.36), nTop] ++ corners
      baseCam = defaultCamera
        { camEye    = (2.4, -6.75, 2.0)
        , camTarget = (-0.10, 0.0, -0.26)
        }
  cam <- fitAnchorFov baseCam vp anchors
  let scene =
        borderNodes
        <> saddleGrid gridStyle
        <> planeNodes
        <> mconcat secCurves
        <> nCurve
        <> cubeEdges boxStyle
        <> axisTicks boxStyle
        <> labelNodes
      view =
        defaultView
          |> withCamera cam
          |> withLighting (LightingSpec (0.3, -0.6, 1.0) 0.82 0.18)
          |> withTuning (Just (defaultTuning { tunPanelBorderWidthPt = 0.0 }))

  renderScene view vp scene
