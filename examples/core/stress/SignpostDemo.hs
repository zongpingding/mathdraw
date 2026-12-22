module SignpostDemo
  ( buildScene
  , markerProof
  , panels
  ) where

import Data.List (foldl')
import MathDraw.Core
import MathDraw.Core.Tuning (TuningSpec (..))

-- =========================================================================
-- Signpost Statics & Mechanics Diagram (Paul Gessler's TikZ figure)
-- Pure MathDraw.Core v3:
--   - Left panel:  2D Cross-Section via Overlay2DLayer + Path2DItem + StampedAsset2D
--   - Right panel: True 3D solids (meshCylinder Fixed Support, meshCylinder Steel Post,
--                  meshRegion Signboard), exact dimetric2 orthographic CameraSpec,
--                  ConeMarker3D arrows (axes, loads, dimensions, 36 distributed load arrows),
--                  uniform natural-height LaTeX assetFormula labels.
-- =========================================================================

mm :: Double -> Double
mm x = x * (72.0 / 25.4)

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

strokeSolid :: Color -> Double -> StrokeStyle
strokeSolid c w = StrokeStyle c w [] JoinRound CapRound 4

strokeDashed :: Color -> Double -> Double -> Double -> StrokeStyle
strokeDashed c w on off = StrokeStyle c w [on, off] JoinRound CapRound 4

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

defaultLighting :: LightingSpec
defaultLighting = LightingSpec (0.4, -0.5, 1.0) 0.55 0.45

orthoCamera :: Pt3 -> Pt3 -> Double -> CameraSpec
orthoCamera eye tgt halfH = CameraSpec
  { camEye             = eye
  , camTarget          = tgt
  , camFovDeg          = 35.0
  , camOrthoHalfHeight = Just halfH
  , camNear            = Nothing
  , camFar             = Nothing
  }

curve3dNode :: StrokeStyle -> Maybe StrokeStyle -> Bool -> [CurveMarker] -> [Pt3] -> Scene3D
curve3dNode vis hid eng mks pts =
  mempty { sceneCurves = [CurveNode (Curve3D pts []) vis hid eng Nothing mks] }

poly3d :: StrokeStyle -> Maybe StrokeStyle -> [Pt3] -> Scene3D
poly3d vis hid = curve3dNode vis hid False []

circlePath2d :: Double -> Double -> Double -> Int -> [PathCmd]
circlePath2d cx cy r n =
  let pts = [ (cx + r * cos a, cy + r * sin a)
            | i <- [0 .. n]
            , let a = 2.0 * pi * fromIntegral i / fromIntegral n
            ]
  in case pts of
       []     -> []
       (p:ps) -> MoveTo p : map LineTo ps ++ [ClosePath]

arrowHead2d :: Pt2 -> Pt2 -> Double -> Double -> Color -> Path2DItem
arrowHead2d (x0, y0) (x1, y1) len halfW col =
  let dx = x1 - x0
      dy = y1 - y0
      d  = max 1.0e-9 (sqrt (dx * dx + dy * dy))
      ux = dx / d
      uy = dy / d
      px = -uy
      py =  ux
      bx = x1 - len * ux
      by = y1 - len * uy
      pL = (bx + halfW * px, by + halfW * py)
      pR = (bx - halfW * px, by - halfW * py)
  in Path2DItem [MoveTo (x1, y1), LineTo pL, LineTo pR, ClosePath] (Just col) FillNonZero Nothing

-- Center a stamped Asset2D at (cx, cy) using its natural pdflatex height * scale
stampNatural :: Double -> Double -> Double -> Color -> Asset2D -> StampedAsset2D
stampNatural cx cy scale col a =
  let (w0, h0) = assetSizePt a
      wPt = w0 * scale
      hPt = h0 * scale
  in StampedAsset2D (cx - 0.5 * wPt) (cy - 0.5 * hPt) wPt hPt a (Just col)

labelByReference :: Asset2D -> Double -> Pt3 -> Pt2 -> Maybe Color -> Asset2D -> Scene3D
labelByReference ref refHeightPt anchor off mCol a =
  let refH = max 1.0e-6 (snd (assetSizePt ref))
      scale = refHeightPt / refH
      (w0, h0) = assetSizePt a
  in mempty { sceneLabels = [Label3D anchor off a (w0 * scale) (h0 * scale) mCol] }

-- assetFormula scales the DVI outline bounds through the 96 dpi SVG viewport.
-- Convert those bounds back to the 10 pt Computer Modern baseline used by
-- the proof. Bearing and descent below come from dvisvgm --exact-bbox.
labelScale :: Double
labelScale = 1.15

externalMath :: Int -> Pt2 -> Pt2 -> String -> TexLabel
externalMath panel (x, y) (bearing, descent) formula =
  let scale = labelScale * 96.0 / 72.0
      baseline = (x - bearing * scale, y + descent * scale)
  in TexLabel panel baseline ("\\scalebox{" ++ show scale ++ "}{$" ++ formula ++ "$}")

buildLeftPanel :: Bool -> Draw (Box2D, TexLabel)
buildLeftPanel external = do
  let vpW = mm 62
      vpH = mm 115
      cx  = vpW * 0.50
      cy  = vpH * 0.34
      rO  = mm 16.5
      rI  = rO * 0.75

      blk = rgb 0.06 0.06 0.08
      stThin = strokeSolid blk 0.65
      fillRing = Color 0.92 0.92 0.93 1.0
      fillHole = Color 1.0 1.0 1.0 1.0

      outerDisk = Path2DItem (circlePath2d cx cy rO 96) (Just fillRing) FillNonZero (Just stThin)
      innerDisk = Path2DItem (circlePath2d cx cy rI 96) (Just fillHole) FillNonZero (Just stThin)

      diLine  = Path2DItem [MoveTo (cx - rI, cy), LineTo (cx + rI, cy)] Nothing FillNonZero (Just stThin)
      diHeadL = arrowHead2d (cx, cy) (cx - rI, cy) 5.0 1.8 blk
      diHeadR = arrowHead2d (cx, cy) (cx + rI, cy) 5.0 1.8 blk

      yDimO   = cy + rO * 1.25
      extL    = Path2DItem [MoveTo (cx - rO, cy + rO * 0.15), LineTo (cx - rO, cy + rO * 1.48)] Nothing FillNonZero (Just stThin)
      extR    = Path2DItem [MoveTo (cx + rO, cy + rO * 0.15), LineTo (cx + rO, cy + rO * 1.48)] Nothing FillNonZero (Just stThin)
      doLine  = Path2DItem [MoveTo (cx - rO, yDimO), LineTo (cx + rO, yDimO)] Nothing FillNonZero (Just stThin)
      doHeadL = arrowHead2d (cx, yDimO) (cx - rO, yDimO) 5.0 1.8 blk
      doHeadR = arrowHead2d (cx, yDimO) (cx + rO, yDimO) 5.0 1.8 blk

  diAsset  <- assetFormula FormulaLaTeX "$d_i$"
  doAsset  <- assetFormula FormulaLaTeX "$d_o$"
  capAsset <- assetFormula FormulaLaTeX "\\textrm{Signpost Cross Section}"

  let diY = cy + 8.0
      (diW, diH) = assetSizePt diAsset
      xy = (cx - 0.5 * labelScale * diW, diY - 0.5 * labelScale * diH)
      stamps =
        [stampNatural cx diY labelScale blk diAsset | not external] ++
        [ stampNatural cx (yDimO + 8.5) labelScale blk doAsset
        , stampNatural cx (cy - rO - 15.0) labelScale blk capAsset
        ]

      ov = Overlay2DLayer Nothing FillNonZero 1.0
             (map OverlayPath [outerDisk, innerDisk, diLine, diHeadL, diHeadR, extL, extR, doLine, doHeadL, doHeadR] ++ map OverlayStamp stamps)

      leftScene = mempty { sceneOverlays2d = [ov] }
      leftView = ViewSpec
        { viewCamera   = orthoCamera (0.0, 0.0, 5.0) (0.0, 0.0, 0.0) 1.0
        , viewLighting = defaultLighting
        , viewRender   = defaultRender
        , viewTuning   = Just noBorderTuning
        }

  diagram <- renderScene leftView (Viewport vpW vpH) leftScene
  pure (diagram, externalMath 0 xy (0.398505, 1.564119) "d_i")

buildRightPanel :: Bool -> Bool -> Draw (Box2D, TexLabel)
buildRightPanel engineering external = do
  -- 1. True 3D Solid Primitives (no manual 2D face splitting)
  fixedSupport <- meshCylinder CylinderSpec
    { cylCenter = (0.0, 0.0, 0.0)
    , cylRadius = 0.50
    , cylZMin   = -0.50
    , cylZMax   = 0.0
    , cylUSegs  = 48
    , cylVSegs  = 2
    , cylCapped = True
    }

  steelPost <- meshCylinder CylinderSpec
    { cylCenter = (0.0, 0.0, 0.0)
    , cylRadius = 0.20
    , cylZMin   = 0.0
    , cylZMax   = 4.0
    , cylUSegs  = 40
    , cylVSegs  = 4
    , cylCapped = True
    }

  signReg <- regionFromPath FillNonZero (AssetFlattenSpec 10)
    [MoveTo (-0.25, -0.25), LineTo (4.0, -0.25), LineTo (4.0, 0.25), LineTo (-0.25, 0.25), ClosePath]
  signRaw <- meshRegion (Just (ExtrudeSpec 1.0 1 True)) signReg

  let edgeSil = SilhouetteSpec (Just (strokeSolid (rgb 0.08 0.08 0.10) 0.55)) Nothing

      supportMat = MaterialSpec
        { matBaseColor      = rgb 0.78 0.79 0.80
        , matBackColor      = Nothing
        , matSpecular       = 0.04
        , matShininess      = 32.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerFacet
        , matShading        = Gouraud
        }
      postMat = MaterialSpec
        { matBaseColor      = rgb 0.96 0.96 0.97
        , matBackColor      = Nothing
        , matSpecular       = 0.04
        , matShininess      = 32.0
        , matCreaseAngleDeg = 35.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerFacet
        , matShading        = Gouraud
        }
      signMat = MaterialSpec
        { matBaseColor      = rgb 0.95 0.95 0.96
        , matBackColor      = Nothing
        , matSpecular       = 0.04
        , matShininess      = 32.0
        , matCreaseAngleDeg = 30.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerFacet
        , matShading        = Faceted
        }

      solidNodes = mempty
        { sceneMeshes =
            [ MeshNode fixedSupport matIdentity supportMat edgeSil
            , MeshNode steelPost    matIdentity postMat    edgeSil
            , MeshNode signRaw      (matTranslate (0.0, 0.0, 4.0)) signMat edgeSil
            ]
        }

  -- 2. Coordinate Axes (gray, with ConeMarker3D arrowheads)
  let axisCol  = rgb 0.45 0.45 0.45
      axisPen  = strokeSolid axisCol 0.55
      axisHead = CurveMarker 1.0 (ConeMarker3D 0.06 0.21 axisCol ConeAlignChord)

      xAxis = curve3dNode axisPen Nothing False [axisHead] [(0.0, 0.0, 0.0), (6.0, 0.0, 0.0)]
      yAxis = curve3dNode axisPen Nothing False [axisHead] [(0.0, 0.0, 0.0), (0.0, 6.0, 0.0)]
      zAxis = curve3dNode axisPen (Just (strokeDashed axisCol 0.55 3.0 2.5)) engineering [axisHead]
                [(0.0, 0.0, 0.0), (0.0, 0.0, 6.0)]

  -- 3. Point Loads F_z1 and F_y1 (ultra thick black arrows)
  let blk      = rgb 0.04 0.04 0.05
      loadPen  = strokeSolid blk 1.85
      loadHead = CurveMarker 1.0 (ConeMarker3D 0.095 0.30 blk ConeAlignChord)
      fz1Arrow = curve3dNode loadPen Nothing False [loadHead] [(0.0, -0.22, 4.0), (0.0, -0.22, 2.75)]
      fy1Arrow = curve3dNode loadPen Nothing False [loadHead] [(2.0, -2.45, 4.5), (2.0, -0.26, 4.5)]

  -- 4. Distributed Wind Load w_x (19 horizontal arrows, z = 0.50 .. 5.00 step 0.25)
  let thinPen  = strokeSolid blk 0.55
      smallHd  = CurveMarker 1.0 (ConeMarker3D 0.048 0.17 blk ConeAlignChord)
      wxEnv    = poly3d thinPen Nothing [(-0.20, 0.0, 0.0), (-2.20, 0.0, 5.0)]
      wxZs     = [0.5 + 0.25 * fromIntegral i | i <- [0 .. 18 :: Int]]
      wxArrows =
        [ let xEnd = if z >= 4.0 then -0.26 else -0.21
              xStart = -2.0 * z / 5.0 - 0.20
          in curve3dNode thinPen Nothing False [smallHd] [(xStart, 0.0, z), (xEnd, 0.0, z)]
        | z <- wxZs
        ]

  -- 5. Distributed Top Load w_z (17 vertical arrows, x = 0.00 .. 4.00 step 0.25)
  let wzEnv    = poly3d thinPen Nothing [(0.0, 0.0, 5.5), (4.0, 0.0, 5.5)]
      wzXs     = [0.25 * fromIntegral i | i <- [0 .. 16 :: Int]]
      wzArrows =
        [ curve3dNode thinPen Nothing False [smallHd] [(x, 0.0, 5.5), (x, 0.0, 5.0)]
        | x <- wzXs
        ]

  -- 6. Dimension Lines & Extension Lines (h_1, h_2, b_2, x_1, z_1)
  let dimHd = ConeMarker3D 0.048 0.17 blk ConeAlignChord
      dim2 a b = curve3dNode thinPen Nothing False [CurveMarker 0.0 dimHd, CurveMarker 1.0 dimHd] [a, b]

      extH1 = poly3d thinPen Nothing [(4.05, 0.0, 4.0), (5.05, 0.0, 4.0)]
      extH2 = poly3d thinPen Nothing [(4.05, 0.0, 5.0), (5.05, 0.0, 5.0)]
      dimH1 = dim2 (4.5, 0.0, 0.0) (4.5, 0.0, 4.0)
      dimH2 = dim2 (4.5, 0.0, 4.0) (4.5, 0.0, 5.0)

      extB2 = poly3d thinPen Nothing [(4.0, 0.0, 3.95), (4.0, 0.0, 2.95)]
      dimB2 = dim2 (0.0, -0.22, 3.4) (4.0, -0.22, 3.4)

      yf = -0.255
      tickZ = poly3d thinPen Nothing [(2.0, yf, 4.5), (2.0, yf, 4.75)]
      tickX = poly3d thinPen Nothing [(2.0, yf, 4.5), (2.25, yf, 4.5)]
      dimZ1 = dim2 (2.125, yf, 4.5) (2.125, yf, 4.02)
      dimX1 = dim2 (2.0, yf, 4.625) (0.0, yf, 4.625)

  -- 7. Uniform-scale LaTeX Labels (using natural assetHeightPt * 1.15)
  reference <- assetFormula FormulaLaTeX "$H$"
  let refH = snd (assetSizePt reference) * labelScale
      mkLbl anchor off col tex = do
        a <- assetFormula FormulaLaTeX tex
        pure (labelByReference reference refH anchor off (Just col) a)

  lblX   <- mkLbl (6.0, 0.0, 0.0)    (5.0, -3.0)   axisCol "$x$"
  lblY   <- mkLbl (0.0, 6.0, 0.0)    (5.0, 3.0)    axisCol "$y$"
  lblZ   <- mkLbl (0.0, 0.0, 6.0)    (-3.0, 5.0)   axisCol "$z$"
  lblFix <- mkLbl (0.46, 0.2, -0.5)  (8.0, -8.0)   blk     "Fixed Support"
  lblPst <- mkLbl (0.20, 0.1, 2.0)   (10.0, -3.0)  blk     "Steel Post"
  let fzAnchor = (0.0, -0.22, 2.75)
      fzOffset = (9.0, -3.0)
      fzFormula = "F_{z1}"
  lblFz1 <- if external then pure mempty else mkLbl fzAnchor fzOffset blk ("$" ++ fzFormula ++ "$")
  lblFy1 <- mkLbl (2.0, -2.45, 4.5)  (7.0, -4.0)   blk     "$F_{y1}$"
  lblH1  <- mkLbl (4.5, 0.0, 2.0)    (6.0, -3.0)   blk     "$h_1$"
  lblH2  <- mkLbl (4.5, 0.0, 4.5)    (6.0, -3.0)   blk     "$h_2$"
  lblB2  <- mkLbl (2.0, -0.22, 3.4)  (-4.0, -12.0) blk     "$b_2$"
  lblZ1  <- mkLbl (2.125, yf, 4.25)  (6.0, -3.0)   blk     "$z_1$"
  lblX1  <- mkLbl (1.0, yf, 4.625)   (-5.0, -11.0) blk     "$x_1$"
  lblWz  <- mkLbl (2.0, 0.0, 5.5)    (-5.0, 6.0)   blk     "$w_z$"
  lblWx  <- mkLbl (-2.2, 0.0, 5.0)   (-34.0, 8.0)  blk     "$w_x = \\frac{z}{h_1+h_2} w_0$"

  -- 8. Exact TikZ dimetric2 orthographic camera:
  --    v = (0.3338, -0.8817, 0.3335) matches x=(0.935,-0.118), y=(0.354,0.312), z=(0,0.943)
  let tgt = (1.65, 0.35, 2.75)
      eye = (1.65 + 24.0 * 0.3338, 0.35 - 24.0 * 0.8817, 2.75 + 24.0 * 0.3335)
      cam = orthoCamera eye tgt 4.15

      scene =
        solidNodes
        <> xAxis <> yAxis <> zAxis
        <> fz1Arrow <> fy1Arrow
        <> wxEnv <> foldl' (<>) mempty wxArrows
        <> wzEnv <> foldl' (<>) mempty wzArrows
        <> extH1 <> extH2 <> dimH1 <> dimH2
        <> extB2 <> dimB2 <> tickZ <> tickX <> dimZ1 <> dimX1
        <> lblX <> lblY <> lblZ <> lblFix <> lblPst
        <> lblFz1 <> lblFy1 <> lblH1 <> lblH2 <> lblB2
        <> lblZ1 <> lblX1 <> lblWz <> lblWx

      view = ViewSpec
        { viewCamera   = cam
        , viewLighting = LightingSpec (-0.30, -0.90, 0.55) 0.58 0.42
        , viewRender   = defaultRender
        , viewTuning   = Just noBorderTuning
        }

      vp = Viewport (mm 145) (mm 115)
  diagram <- renderScene view vp scene
  anchor <- projectPoint cam vp fzAnchor
  case anchor of
    Nothing -> drawError (DrawError "INVALID_LABEL" "Load anchor outside the view")
    Just (x, y) ->
      pure (diagram, externalMath 1 (x + fst fzOffset, y + snd fzOffset) (0.378580, 1.564119) fzFormula)

panels :: Bool -> Bool -> Draw (Box2D, [TexLabel])
panels engineering external = do
  (leftP, leftLabel) <- buildLeftPanel external
  (rightP, rightLabel) <- buildRightPanel engineering external
  pure (hcat [leftP, rightP], [leftLabel, rightLabel])

buildScene :: Bool -> Draw Box2D
buildScene engineering = fmap fst (panels engineering False)

mkLatexArrow :: Double -> Double -> Color -> Draw MarkerKind
mkLatexArrow wPt hPt col = do
  let item = Path2DItem
        { pathCmds   =
            [ MoveTo (0.0, 0.0)
            , LineTo (wPt, 0.5 * hPt)
            , LineTo (0.0, hPt)
            , LineTo (0.22 * wPt, 0.5 * hPt)
            , ClosePath
            ]
        , pathFill   = Just col
      , pathFillRule = FillNonZero
        , pathStroke = Nothing
        }
  a <- assetPath [item]
  pure (ArrowMarker a wPt hPt col)

adaptiveEndMarker
  :: CameraSpec
  -> Viewport
  -> Double
  -> (Pt3, Pt3)
  -> MarkerKind
  -> MarkerKind
  -> StrokeStyle
  -> [Pt3]
  -> Draw Scene3D
adaptiveEndMarker cam vp minPt (base, tip) normal fallback pen pts = do
  pBase <- projectPoint cam vp base
  pTip  <- projectPoint cam vp tip
  let chosen = case (pBase, pTip) of
        (Just (x0, y0), Just (x1, y1))
          | sqrt ((x1 - x0) * (x1 - x0) + (y1 - y0) * (y1 - y0)) >= minPt -> normal
        _ -> fallback
  pure (curve3dNode pen Nothing False [CurveMarker 1.0 chosen] pts)

-- Compare geometric cones with an opt-in projected-length fallback.
markerProof :: Draw Box2D
markerProof = do
  let cobalt = rgb 0.08 0.34 0.72
      black  = rgb 0.0 0.0 0.0
  fallback <- mkLatexArrow 10.0 7.0 cobalt
  let vp = Viewport 290.0 90.0
      cam = orthoCamera (0.0, 0.0, 6.0) (0.0, 0.0, 0.0) 0.8
      pen = strokeSolid cobalt 1.0
      normal = ConeMarker3D 0.08 0.22 cobalt ConeAlignChord
      sample (x, angle) =
        let start = (x, 0.38, 0.0)
            tip = (x + sin angle, 0.38, cos angle)
            base = (x + 0.78 * sin angle, 0.38, 0.78 * cos angle)
        in adaptiveEndMarker cam vp 4.0 (base, tip) normal fallback pen [start, tip]
      angles = [-0.55, -0.27, -0.08, 0.0, 0.08, 0.27, 0.55]
  heads <- mapM sample (zip [-1.8, -1.2 ..] angles)
  ref <- assetFormula FormulaLaTeX "$H$"
  let label (x, formula) = do
        a <- assetFormula FormulaLaTeX formula
        pure (labelByReference ref 10.0 (x, -0.36, 0.0) (0.0, 0.0) (Just black) a)
  labels <- mapM label (zip [-1.8, -0.9 ..] ["$x$", "$H$", "$x_1^2$", "$\\frac{x}{y}$", "$\\sqrt{x}$"])
  let view = ViewSpec
        { viewCamera   = cam
        , viewLighting = defaultLighting
        , viewRender   = defaultRender
        , viewTuning   = Nothing
        }
  renderScene view vp (mconcat (heads ++ labels))
