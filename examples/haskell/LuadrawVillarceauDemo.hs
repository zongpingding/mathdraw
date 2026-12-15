module Main (main, renderPreview) where

import MathDraw.Core
import MathDraw.Core.Dual (Dual, constD)

-- Parametric torus centered at Origin with major radius rMaj, minor radius rMin.
torusSurf :: Double -> Double -> Dual -> Dual -> (Dual, Dual, Dual)
torusSurf rMaj rMin u v =
  let rad = constD rMaj + constD rMin * cos v
  in (rad * cos u, rad * sin u, constD rMin * sin v)

-- Plane quad from center + u*e1 + v*e2.
planeQuadCenter :: Pt3 -> Vec3 -> Vec3 -> (Double, Double) -> (Double, Double) -> Int -> Int -> Draw Geometry3D
planeQuadCenter (ox, oy, oz) (ux, uy, uz) (vx, vy, vz) (u0, u1) (v0, v1) nu nv =
  let f :: Dual -> Dual -> (Dual, Dual, Dual)
      f u v =
        ( constD ox + constD ux * u + constD vx * v
        , constD oy + constD uy * u + constD vy * v
        , constD oz + constD uz * u + constD vz * v
        )
  in paramSurface f (u0, u1) (v0, v1) (nu, nv) (False, False)

-- 3D circle with center c, radius rad, orthonormal in-plane basis (e1, e2).
circleInPlane :: Pt3 -> Double -> Vec3 -> Vec3 -> Int -> Curve3DData
circleInPlane (cx, cy, cz) rad (e1x, e1y, e1z) (e2x, e2y, e2z) n =
  let f :: Dual -> (Dual, Dual, Dual)
      f t =
        let ct = cos t
            st = sin t
        in ( constD cx + constD rad * (constD e1x * ct + constD e2x * st)
           , constD cy + constD rad * (constD e1y * ct + constD e2y * st)
           , constD cz + constD rad * (constD e1z * ct + constD e2z * st)
           )
  in curve3d f (0.0, 2.0 * pi) n

addV :: Pt3 -> Vec3 -> Pt3
addV (x, y, z) (dx, dy, dz) = (x + dx, y + dy, z + dz)

scaleV :: Double -> Vec3 -> Vec3
scaleV s (x, y, z) = (s * x, s * y, s * z)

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
  torusFull <- paramSurface (torusSurf rMaj rMin) (0.0, 2.0 * pi) (0.0, 2.0 * pi) (96, 48) (True, True)
  cutRes <- cutByPlane (sa, 0.0, ca, 0.0) (defaultCut { cutCap = False }) torusFull
  let torusClipped = cutLower cutRes

      -- 2. Bitangent plane (SeaGreen, opacity 0.4, edge=true)
      uMin = -4.55
      uMax = 4.55
      vMin = -5.05
      vMax = 5.05
      pOff = scaleV 0.004 nVec
  planeMesh <- planeQuadCenter pOff e1 e2 (uMin, uMax) (vMin, vMax) 2 2

  -- Planar strip along front edge of the bitangent plane for wrapped label
  let lblStripCenter = addV (scaleV 0.016 nVec) (scaleV 4.05 e1)
  lblHost <- planeQuadCenter lblStripCenter e2 (scaleV (-1.0) e1) (-3.6, 3.6) (-0.36, 0.36) 2 2
  planeTextAsset <- texAsset "\\textrm{bitangent plane to the torus}"
  planeTextWrapped <- wrapWith
    lblHost
    (uvRect (-3.45, 3.45) (-0.32, 0.32))
    defaultWrap
    (defaultWrapStyle { wrapTint = (Just (rgb 0.08 0.10 0.10)) })
    (WrapAsset planeTextAsset)

  -- 3. Stealth arrows (for 2D dimension bars) & dot markers
  stealthBlackFwd <- path2d
    [ path2dItem
        [ moveTo (0.0, 0.16)
        , lineTo (1.0, 0.50)
        , lineTo (0.0, 0.84)
        , cubicTo (0.28, 0.62) (0.28, 0.38) (0.0, 0.16)
        , closePath
        ]
        (Just (rgb 0.08 0.08 0.08))
        Nothing
    ]
  stealthBlackRev <- path2d
    [ path2dItem
        [ moveTo (1.0, 0.16)
        , lineTo (0.0, 0.50)
        , lineTo (1.0, 0.84)
        , cubicTo (0.72, 0.62) (0.72, 0.38) (1.0, 0.16)
        , closePath
        ]
        (Just (rgb 0.08 0.08 0.08))
        Nothing
    ]
  dotAsset <- svgPath
    "M10 1 A9 9 0 1 0 10 19 A9 9 0 1 0 10 1 Z"
    (Just (rgb 0.06 0.06 0.06))
    Nothing

  -- 4. Two Crimson Villarceau circles (lifted slightly along +N above the plane)
  let cOff = scaleV 0.018 nVec
      circle1 = circleInPlane (addV (0.0, rMin, 0.0) cOff) rMaj e1 e2 160
      circle2 = circleInPlane (addV (0.0, -rMin, 0.0) cOff) rMaj e1 e2 160
      crimsonVis = strokeSolid (rgb 0.88 0.10 0.28) 2.4
      crimsonHid = Just (strokeSolid (rgb 0.88 0.10 0.28 |> withAlpha 0.45) 1.7)

      -- 5. Bitangent plane border edges
      pC0 = addV pOff (addV (scaleV uMin e1) (scaleV vMin e2))
      pC1 = addV pOff (addV (scaleV uMax e1) (scaleV vMin e2))
      pC2 = addV pOff (addV (scaleV uMax e1) (scaleV vMax e2))
      pC3 = addV pOff (addV (scaleV uMin e1) (scaleV vMax e2))
      planeEdgeStyle = strokeSolid (rgb 0.16 0.22 0.20) 0.85
      planeEdges = mconcat
        [ stroke3d planeEdgeStyle Nothing (segment3d p q)
        | (p, q) <- [(pC0, pC1), (pC1, pC2), (pC2, pC3), (pC3, pC0)]
        ]

      -- 6. Extended 3D Gold axes with genuine 3D ConeMarker3D arrowheads
      goldCol = rgb 0.88 0.76 0.10
      goldVis = strokeSolid goldCol 1.05
      goldHid = Just (strokeSolid (rgb 0.82 0.72 0.16 |> withAlpha 0.55) 0.90)
      goldCone = ConeMarker3D 0.13 0.42 goldCol
      axesNodes =
        (stroke3d goldVis goldHid (segment3d (-5.6, 0.0, 0.0) (4.65, 0.0, 0.0)) |> endMarker goldCone)
        <> (stroke3d goldVis goldHid (segment3d (0.0, -5.8, 0.0) (0.0, 6.0, 0.0)) |> endMarker goldCone)
        <> (stroke3d goldVis goldHid (segment3d (0.0, 0.0, -4.4) (0.0, 0.0, 5.2)) |> endMarker goldCone)

      -- 6b. Fourth gray double-ended axis along e1 (passing through the two Villarceau circle intersections)
      grayCol = rgb 0.55 0.58 0.60
      grayVis = strokeSolid (grayCol |> withAlpha 0.60) 0.85
      grayHid = Just (strokeSolid (grayCol |> withAlpha 0.50) 0.80)
      grayCone = ConeMarker3D 0.11 0.34 (grayCol |> withAlpha 0.65)
      auxBase = scaleV (-0.025) nVec
      auxPos  = addV auxBase (scaleV 3.55 e1)
      auxNeg  = addV auxBase (scaleV (-4.25) e1)
      auxAxisNodes =
        (stroke3d grayVis grayHid (segment3d auxBase auxPos) |> endMarker grayCone)
        <> (stroke3d grayVis grayHid (segment3d auxBase auxNeg) |> endMarker grayCone)

      -- 7. Dimension lines & double-ended stealth arrows
      dimStroke = strokeSolid (rgb 0.10 0.10 0.10) 0.85
      dimArrowEnd   = ScreenMarker stealthBlackFwd 6.2 4.6 Nothing
      dimArrowStart = ScreenMarker stealthBlackRev 6.2 4.6 Nothing
      dimNodes =
        stroke3d dimStroke Nothing (segment3d (0.0, -rMin, 0.0) (0.0, -rMin, 1.0))
        <> stroke3d dimStroke Nothing (segment3d (0.0, -(rMaj + rMin), 0.0) (0.0, -(rMaj + rMin), 1.0))
        <> stroke3d dimStroke Nothing (segment3d (0.0, rMin, 0.0) (0.0, rMin, 1.0))
        <> stroke3d dimStroke Nothing (segment3d (0.0, rMaj + rMin, 0.0) (0.0, rMaj + rMin, 1.0))
        <> (stroke3d dimStroke Nothing (segment3d (0.0, -rMin, 1.0) (0.0, -(rMaj + rMin), 1.0))
              |> startMarker dimArrowStart |> endMarker dimArrowEnd)
        <> (stroke3d dimStroke Nothing (segment3d (0.0, rMin, 1.0) (0.0, rMaj + rMin, 1.0))
              |> startMarker dimArrowStart |> endMarker dimArrowEnd)

      -- 8. Dots at Origin, -r*vecJ, r*vecJ
      dotNodes =
        marker3d (0.0, 0.0, 0.0) dotAsset 5.4 5.4 Nothing False
        <> marker3d (0.0, -rMin, 0.0) dotAsset 3.6 3.6 Nothing False
        <> marker3d (0.0, rMin, 0.0) dotAsset 3.6 3.6 Nothing False

  -- 9. 3D TeX labels
  let lblCol = rgb 0.08 0.08 0.10
  lblX  <- texLabel3d (4.85, -0.52, -0.22) "$x$" 6.8 lblCol
  lblY  <- texLabel3d (0.15, 6.28, -0.32) "$y$" 7.8 lblCol
  lblZ  <- texLabel3d (0.0, -0.10, 5.55) "$z$" 6.8 lblCol
  lblR1 <- texLabel3d (0.0, -(rMaj / 2.0 + rMin) - 0.10, 1.24) "$R$" 9.2 lblCol
  lblR2 <- texLabel3d (0.0, (rMaj / 2.0 + rMin) - 0.08, 1.24) "$R$" 9.2 lblCol
  lblMr <- texLabel3d (0.48, -rMin - 0.45, -0.62) "$-r$" 6.8 lblCol
  lblPr <- texLabel3d (0.48, rMin - 0.08, -0.60) "$r$" 6.8 lblCol

  let torusMat = defaultMaterial
        { matBaseColor = rgb 0.24 0.56 0.62 |> withAlpha 0.65
        , matSpecular = 0.36
        , matShininess = 28.0
        , matTransparency = PerSheetGroup
        , matShading = Gouraud
        }
      torusSilVis = strokeSolid (rgb 0.12 0.32 0.38 |> withAlpha 0.60) 0.55
      torusSilHid = strokeDashed (rgb 0.14 0.34 0.40 |> withAlpha 0.30) 0.45 2.4 2.0

      planeMat = defaultMaterial
        { matBaseColor = rgb 0.46 0.72 0.58 |> withAlpha 0.40
        , matSpecular = 0.06
        , matTransparency = PerSheetGroup
        , matShading = Gouraud
        }

      -- viewdir = {20, 65}
      az = 20.0 * pi / 180.0
      polar = 65.0 * pi / 180.0
      dist = 25.0
      eyePos = (dist * sin polar * cos az, dist * sin polar * sin az, dist * cos polar)
      cam = CameraSpec eyePos (0.0, 0.0, 0.35) 28.5 Nothing
      lit = LightingSpec (0.42, 0.30, 0.85) 0.42 0.58
      tune = defaultTuning { tunPanelBorderWidthPt = 0.0 }

      scene =
        ( (torusClipped |> meshNode |> material torusMat |> silhouette torusSilVis |> hiddenSilhouette torusSilHid)
          <> (planeMesh |> meshNode |> material planeMat)
          <> planeEdges
          <> wrappedNode planeTextWrapped
          <> stroke3d crimsonVis crimsonHid circle1
          <> stroke3d crimsonVis crimsonHid circle2
          <> axesNodes
          <> auxAxisNodes
          <> dimNodes
          <> dotNodes
          <> lblX <> lblY <> lblZ <> lblR1 <> lblR2 <> lblMr <> lblPr
        )
        |> lighting lit
        |> camera cam
        |> tuning tune

  diag <- renderWith defaultRender (viewport 340.0 275.0) scene
  outputPdf "review/luadraw_villarceau.pdf" diag
  outputSvg "review/luadraw_villarceau.svg" diag

renderPreview :: IO ()
renderPreview = runMathDrawDefault buildVillarceau >>= either (error . show) pure

main :: IO ()
main = renderPreview
