module Main (main, renderPreview) where

import MathDraw.Plain
import System.Directory (createDirectoryIfMissing)

segWithMarkers :: StrokeStyle -> Maybe StrokeStyle -> [CurveMarker] -> Pt3 -> Pt3 -> Scene3D
segWithMarkers vis hid ms p q =
  mempty { sceneCurves = [CurveNode (Curve3D [p, q] []) vis hid False Nothing ms] }

mkTexLabel3d :: Pt3 -> String -> Double -> Color -> Draw Scene3D
mkTexLabel3d anchor tex heightPt col = do
  a <- assetFormula FormulaLaTeX tex
  let (aw, ah) = assetSizePt a
      w = heightPt * aw / max 1.0e-6 ah
  pure (labelNode (Label3D anchor (0.0, 0.0) a w heightPt (Just col)))

-- Parametric torus centered at Origin with major radius rMaj, minor radius rMin.
torusSurf :: Double -> Double -> Dual -> Dual -> (Dual, Dual, Dual)
torusSurf rMaj rMin u v =
  let rad = constD rMaj + constD rMin * cos v
  in (rad * cos u, rad * sin u, constD rMin * sin v)

-- Plane quad from center + u*e1 + v*e2.
planeQuadCenter :: Pt3 -> Vec3 -> Vec3 -> (Double, Double) -> (Double, Double) -> Int -> Int -> Draw Mesh3D
planeQuadCenter (ox, oy, oz) (ux, uy, uz) (vx, vy, vz) (u0, u1) (v0, v1) nu nv =
  let f :: Dual -> Dual -> (Dual, Dual, Dual)
      f u v =
        ( constD ox + constD ux * u + constD vx * v
        , constD oy + constD uy * u + constD vy * v
        , constD oz + constD uz * u + constD vz * v
        )
  in sampleSurface f (u0, u1) (v0, v1) (nu, nv) (False, False)

-- 3D circle with center c, radius rad, orthonormal in-plane basis (e1, e2).
circleInPlane :: Pt3 -> Double -> Vec3 -> Vec3 -> Int -> Curve3D
circleInPlane (cx, cy, cz) rad (e1x, e1y, e1z) (e2x, e2y, e2z) n =
  let f :: Dual -> (Dual, Dual, Dual)
      f t =
        let ct = cos t
            st = sin t
        in ( constD cx + constD rad * (constD e1x * ct + constD e2x * st)
           , constD cy + constD rad * (constD e1y * ct + constD e2y * st)
           , constD cz + constD rad * (constD e1z * ct + constD e2z * st)
           )
  in sampleCurve f (0.0, 2.0 * pi) n

buildVillarceau :: Draw ()
buildVillarceau = do
  let rMaj = 3.0
      rMin = 1.0
      alpha = asin (rMin / rMaj)
      sa = sin alpha
      ca = cos alpha

      -- Normal N = rotate3d(vecK, asin(r/R), {Origin, vecJ}) = (sin alpha, 0, cos alpha)
      nVec = (sa, 0.0, ca)
      -- Orthonormal in-plane basis: e1 along +x tilted down, e2 along +y
      e1 = (ca, 0.0, -sa)
      e2 = (0.0, 1.0, 0.0)

  -- 1. Torus clipped by bitangent plane P = {Origin, -N} (keeps x . N <= 0)
  torusFull <- sampleSurface (torusSurf rMaj rMin) (0.0, 2.0 * pi) (0.0, 2.0 * pi) (96, 48) (True, True)
  cutRes <- meshSplit defaultSplit (PlaneCutter (sa, 0.0, ca, 0.0) (defaultPlaneCut { planeCutCap = False })) torusFull
  let torusClipped = splitNegative cutRes

      -- 2. Bitangent plane (SeaGreen, opacity 0.4, edge=true)
      uMin = -4.55
      uMax = 4.55
      vMin = -5.05
      vMax = 5.05
      pOff = vScale 0.004 nVec
  planeMesh <- planeQuadCenter pOff e1 e2 (uMin, uMax) (vMin, vMax) 2 2

  -- Planar strip along front edge of the bitangent plane for wrapped label
  let lblStripCenter = vAdd (vScale 0.016 nVec) (vScale 4.05 e1)
  lblHost <- planeQuadCenter lblStripCenter e2 (vScale (-1.0) e1) (-3.6, 3.6) (-0.36, 0.36) 2 2
  planeTextAsset <- assetFormula FormulaLaTeX "\\textrm{bitangent plane to the torus}"
  planeTextWrapped <- wrapOnto
    lblHost
    (UVRect (-3.45) 3.45 (-0.32) 0.32)
    (defaultWrap { wrapSubdivMax = 0.05 })
    (defaultWrapStyle { wrapTint = Just (rgb 0.08 0.10 0.10) })
    (WrapAsset planeTextAsset)

  -- 3. Stealth arrows (for 2D dimension bars) & dot markers
  stealthBlackFwd <- assetPath
    [ Path2DItem
        [ MoveTo (0.0, 0.16)
        , LineTo (1.0, 0.50)
        , LineTo (0.0, 0.84)
        , CubicTo (0.28, 0.62) (0.28, 0.38) (0.0, 0.16)
        , ClosePath
        ]
        (Just (rgb 0.08 0.08 0.08))
        FillNonZero
        Nothing
    ]
  stealthBlackRev <- assetPath
    [ Path2DItem
        [ MoveTo (1.0, 0.16)
        , LineTo (0.0, 0.50)
        , LineTo (1.0, 0.84)
        , CubicTo (0.72, 0.62) (0.72, 0.38) (1.0, 0.16)
        , ClosePath
        ]
        (Just (rgb 0.08 0.08 0.08))
        FillNonZero
        Nothing
    ]
  dotAsset <- assetSvgPath
    defaultFlatten
    "M10 1 A9 9 0 1 0 10 19 A9 9 0 1 0 10 1 Z"
    (Just (rgb 0.06 0.06 0.06))
    Nothing

  -- 4. Two Crimson Villarceau circles (lifted slightly along +N above the plane)
  let cOff = vScale 0.018 nVec
      circle1 = circleInPlane (vAdd (0.0, rMin, 0.0) cOff) rMaj e1 e2 160
      circle2 = circleInPlane (vAdd (0.0, -rMin, 0.0) cOff) rMaj e1 e2 160
      crimsonVis = strokeSolid (rgb 0.88 0.10 0.28) 2.4
      crimsonHid = Just (strokeSolid (withAlpha 0.45 (rgb 0.88 0.10 0.28)) 1.7)

      -- 5. Bitangent plane border edges
      pC0 = vAdd pOff (vAdd (vScale uMin e1) (vScale vMin e2))
      pC1 = vAdd pOff (vAdd (vScale uMax e1) (vScale vMin e2))
      pC2 = vAdd pOff (vAdd (vScale uMax e1) (vScale vMax e2))
      pC3 = vAdd pOff (vAdd (vScale uMin e1) (vScale vMax e2))
      planeEdgeStyle = strokeSolid (rgb 0.16 0.22 0.20) 0.85
      planeEdges = mconcat
        [ seg3d planeEdgeStyle Nothing p q
        | (p, q) <- [(pC0, pC1), (pC1, pC2), (pC2, pC3), (pC3, pC0)]
        ]

      -- 6. Extended 3D Gold axes with genuine 3D ConeMarker3D arrowheads
      goldCol = rgb 0.88 0.76 0.10
      goldVis = strokeSolid goldCol 1.05
      goldHid = Just (strokeSolid (withAlpha 0.55 (rgb 0.82 0.72 0.16)) 0.90)
      goldCone = CurveMarker 1.0 (ConeMarker3D 0.13 0.42 goldCol ConeAlignChord)
      axesCurves = mconcat
        [ segWithMarkers goldVis goldHid [goldCone] (-5.6, 0.0, 0.0) (4.65, 0.0, 0.0)
        , segWithMarkers goldVis goldHid [goldCone] (0.0, -5.8, 0.0) (0.0, 6.0, 0.0)
        , segWithMarkers goldVis goldHid [goldCone] (0.0, 0.0, -4.4) (0.0, 0.0, 5.2)
        ]

      -- 6b. Fourth gray double-ended axis along e1 (passing through the two Villarceau circle intersections)
      grayCol = rgb 0.55 0.58 0.60
      grayVis = strokeSolid (withAlpha 0.60 grayCol) 0.85
      grayHid = Just (strokeSolid (withAlpha 0.50 grayCol) 0.80)
      grayCone = CurveMarker 1.0 (ConeMarker3D 0.11 0.34 (withAlpha 0.65 grayCol) ConeAlignChord)
      auxBase = vScale (-0.025) nVec
      auxPos  = vAdd auxBase (vScale 3.55 e1)
      auxNeg  = vAdd auxBase (vScale (-4.25) e1)
      auxAxisCurves = mconcat
        [ segWithMarkers grayVis grayHid [grayCone] auxBase auxPos
        , segWithMarkers grayVis grayHid [grayCone] auxBase auxNeg
        ]

      -- 7. Dimension lines & double-ended stealth arrows
      dimStroke = strokeSolid (rgb 0.10 0.10 0.10) 0.85
      dimArrowEnd   = CurveMarker 1.0 (ScreenMarker stealthBlackFwd 6.2 4.6 Nothing)
      dimArrowStart = CurveMarker 0.0 (ScreenMarker stealthBlackRev 6.2 4.6 Nothing)
      dimCurves = mconcat
        [ seg3d dimStroke Nothing (0.0, -rMin, 0.0) (0.0, -rMin, 1.0)
        , seg3d dimStroke Nothing (0.0, -(rMaj + rMin), 0.0) (0.0, -(rMaj + rMin), 1.0)
        , seg3d dimStroke Nothing (0.0, rMin, 0.0) (0.0, rMin, 1.0)
        , seg3d dimStroke Nothing (0.0, rMaj + rMin, 0.0) (0.0, rMaj + rMin, 1.0)
        , segWithMarkers dimStroke Nothing [dimArrowStart, dimArrowEnd] (0.0, -(rMin + 0.125), 1.0) (0.0, -(rMaj + rMin - 0.125), 1.0)
        , segWithMarkers dimStroke Nothing [dimArrowStart, dimArrowEnd] (0.0, rMin + 0.125, 1.0) (0.0, rMaj + rMin - 0.125, 1.0)
        ]

      -- 8. Dots at Origin, -r*vecJ, r*vecJ
      dotMarkers = mconcat
        [ marker3dNode (Marker3D (0.0, 0.0, 0.0)   dotAsset 5.4 5.4 Nothing False)
        , marker3dNode (Marker3D (0.0, -rMin, 0.0) dotAsset 3.6 3.6 Nothing False)
        , marker3dNode (Marker3D (0.0, rMin, 0.0)  dotAsset 3.6 3.6 Nothing False)
        ]

  -- 9. 3D TeX labels
  let lblCol = rgb 0.08 0.08 0.10
  lblX  <- mkTexLabel3d (4.85, -0.52, -0.22) "$x$" 6.8 lblCol
  lblY  <- mkTexLabel3d (0.15, 6.28, -0.32) "$y$" 7.8 lblCol
  lblZ  <- mkTexLabel3d (0.0, -0.10, 5.55) "$z$" 6.8 lblCol
  lblR1 <- mkTexLabel3d (0.0, -(rMaj / 2.0 + rMin) - 0.10, 1.24) "$R$" 9.2 lblCol
  lblR2 <- mkTexLabel3d (0.0, (rMaj / 2.0 + rMin) - 0.08, 1.24) "$R$" 9.2 lblCol
  lblMr <- mkTexLabel3d (0.48, -rMin - 0.45, -0.62) "$-r$" 6.8 lblCol
  lblPr <- mkTexLabel3d (0.48, rMin - 0.08, -0.60) "$r$" 6.8 lblCol

  let torusMat = defaultMaterial { matShininess = 28.0, matCreaseAngleDeg = 30.0 }
        |> withBaseColor (withAlpha 0.65 (rgb 0.24 0.56 0.62))
        |> withSpecular 0.36
        |> withShading Gouraud
      torusSil = silBoth
        (strokeSolid (withAlpha 0.60 (rgb 0.12 0.32 0.38)) 0.55)
        (strokeDashed (withAlpha 0.30 (rgb 0.14 0.34 0.40)) 0.45 2.4 2.0)

      planeMat = defaultMaterial { matCreaseAngleDeg = 30.0 }
        |> withBaseColor (withAlpha 0.40 (rgb 0.46 0.72 0.58))
        |> withSpecular 0.06
        |> withShading Gouraud

      -- viewdir = {20, 65}
      az = 20.0 * pi / 180.0
      polar = 65.0 * pi / 180.0
      dist = 25.0
      eyePos = (dist * sin polar * cos az, dist * sin polar * sin az, dist * cos polar)
      cam = CameraSpec eyePos (0.0, 0.0, 0.35) 28.5 Nothing Nothing Nothing
      lit = LightingSpec (0.42, 0.30, 0.85) 0.42 0.58
      view = defaultView
        |> withCamera cam
        |> withLighting lit
        |> withTuning (Just (defaultTuning { tunPanelBorderWidthPt = 0.0 }))

      scene = mconcat
        [ meshNode torusClipped torusMat torusSil
        , meshNode planeMesh    planeMat noSilhouette
        , planeEdges
        , curveNode circle1 crimsonVis crimsonHid
        , curveNode circle2 crimsonVis crimsonHid
        , axesCurves
        , auxAxisCurves
        , dimCurves
        , wrappedNode planeTextWrapped
        , dotMarkers
        , lblX, lblY, lblZ, lblR1, lblR2, lblMr, lblPr
        ]

  diag <- renderScene view (Viewport 340.0 275.0) scene
  pdf "review/luadraw_villarceau.pdf" diag
  shipoutSvg "review/luadraw_villarceau.svg" diag

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  runMathDrawDefault buildVillarceau >>= either (error . show) pure

main :: IO ()
main = renderPreview
