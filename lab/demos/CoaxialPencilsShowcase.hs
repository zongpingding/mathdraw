-- | Complete Quadrilateral: 32 Concyclic Points on Two Orthogonal 4-Circle Coaxial Pencils.
--
-- Showcases 'MathDraw.Lab.Euclid' and zero-hint 'euAutoLabels' on a 50-label theorem plate:
-- the 16 incenters and excenters of the four triangles of a complete quadrilateral ABCDEF,
-- together with 16 secondary triple intersections of the 24 diameter circles, lie by eights
-- on 8 circles forming two orthogonal 4-circle coaxial pencils (O1..O4 along axis l and
-- O5..O8 along axis l') intersecting perpendicularly at the Miquel point M, with the
-- Step-(5) circle on diameter O4-O8 passing through midpoints P', Q', R' and M.
module CoaxialPencilsShowcase
  ( figure
  ) where

import qualified MathDraw.Core as C
import MathDraw.Lab

rot2 :: Double -> C.Pt2 -> C.Pt2
rot2 th (x, y) = (x * cos th - y * sin th, x * sin th + y * cos th)

miquelPoint :: C.Pt2 -> C.Pt2 -> C.Pt2 -> C.Pt2 -> C.Pt2 -> C.Pt2
miquelPoint a b d e f =
  let o1 = circumcenter a b e
      o2 = circumcenter a d f
  in reflectOverLine a o1 o2

figure :: Figure
figure =
  let fig     = ptFigure themeTextbook
      ss      = ftStrokeScale fig
      ink     = fpInk (ftPalette fig)
      cobalt  = figureAccent fig 0
      carmine = figureAccent fig 1
      pine    = figureAccent fig 2
      amber   = rgba 0.80 0.50 0.08 0.90
      indigo  = rgba 0.34 0.28 0.62 0.92
      faint   = rgba 0.45 0.49 0.55 0.24

      -- 50-point-optimized convex complete quadrilateral
      a0 = (-2.00,  0.00)
      b0 = (-0.07, -0.91)
      c0 = (-0.11, -0.32)
      d0 = (-1.07,  1.08)
      e0 = interLL a0 d0 b0 c0
      f0 = interLL a0 b0 d0 c0
      m0 = miquelPoint a0 b0 d0 e0 f0

      mk4 x y z = let i = incenter x y z; (ea, eb, ec) = excenters x y z in (i, ea, eb, ec)
      (p0, pa0, pb0, pe0) = mk4 a0 b0 e0
      (q0, qa0, qd0, qf0) = mk4 a0 d0 f0
      (r0, rb0, rc0, rf0) = mk4 b0 c0 f0
      (s0, sc0, sd0, se0) = mk4 c0 d0 e0

      -- Exact 8 coaxial circles:
      --   Horizontal axis l  (non-intersecting pencil): O1..O4
      --   Vertical   axis l' (intersecting pencil):     O5..O8
      o1_0 = circumcenter pe0 qf0 r0
      o2_0 = circumcenter pb0 qd0 rc0
      o3_0 = circumcenter p0  q0  rf0
      o4_0 = circumcenter pa0 qa0 rb0
      o5_0 = circumcenter p0  qa0 rc0
      o6_0 = circumcenter pe0 qd0 rb0
      o7_0 = circumcenter pa0 q0  r0
      o8_0 = circumcenter pb0 qf0 rf0

      -- Align l (O2 -> O4) horizontally and l' (O6 -> O8) vertically
      angL  = atan2 (snd o4_0 - snd o2_0) (fst o4_0 - fst o2_0)
      trRaw pt = rot2 (-angL) (fst pt - fst m0, snd pt - snd m0)
      flipY = if snd (trRaw o8_0) < snd (trRaw o6_0) then (-1.0) else 1.0
      tr pt = let (x, y) = trRaw pt in (x, flipY * y)

      ptA = tr a0; ptB = tr b0; ptC = tr c0
      ptD = tr d0; ptE = tr e0; ptF = tr f0
      ptM = tr m0

      ptP = tr p0; ptPa = tr pa0; ptPb = tr pb0; ptPe = tr pe0
      ptQ = tr q0; ptQa = tr qa0; ptQd = tr qd0; ptQf = tr qf0
      ptR = tr r0; ptRb = tr rb0; ptRc = tr rc0; ptRf = tr rf0
      ptS = tr s0; ptSc = tr sc0; ptSd = tr sd0; ptSe = tr se0

      ptO1 = tr o1_0; ptO2 = tr o2_0; ptO3 = tr o3_0; ptO4 = tr o4_0
      ptO5 = tr o5_0; ptO6 = tr o6_0; ptO7 = tr o7_0; ptO8 = tr o8_0

      pen1 = [(ptO1, dist2 ptO1 ptPe), (ptO2, dist2 ptO2 ptPb), (ptO3, dist2 ptO3 ptP),  (ptO4, dist2 ptO4 ptPa)]
      pen2 = [(ptO5, dist2 ptO5 ptP),  (ptO6, dist2 ptO6 ptPe), (ptO7, dist2 ptO7 ptPa), (ptO8, dist2 ptO8 ptPb)]

      -- Exact 16 secondary intersections (second intersection of orthogonal circles O_i and O_j)
      ptP1 = reflectOverLine ptPe ptO1 ptO6
      ptQ1 = reflectOverLine ptQf ptO1 ptO8
      ptR1 = reflectOverLine ptR  ptO1 ptO7
      ptS1 = reflectOverLine ptS  ptO1 ptO5

      ptP2 = reflectOverLine ptPb ptO2 ptO8
      ptQ2 = reflectOverLine ptQd ptO2 ptO6
      ptR2 = reflectOverLine ptRc ptO2 ptO5
      ptS2 = reflectOverLine ptSc ptO2 ptO7

      ptP3 = reflectOverLine ptP  ptO3 ptO5
      ptQ3 = reflectOverLine ptQ  ptO3 ptO7
      ptR3 = reflectOverLine ptRf ptO3 ptO8
      ptS3 = reflectOverLine ptSe ptO3 ptO6

      ptP4 = reflectOverLine ptPa ptO4 ptO7
      ptQ4 = reflectOverLine ptQa ptO4 ptO5
      ptR4 = reflectOverLine ptRb ptO4 ptO6
      ptS4 = reflectOverLine ptSd ptO4 ptO8

      -- Midpoints P', Q', R' of P_A P_B, Q_A Q_F, R_B R_F and circle on diameter O4-O8
      ptP' = midpoint2 ptPa ptPb
      ptQ' = midpoint2 ptQa ptQf
      ptR' = midpoint2 ptRb ptRf
      cProof5 = midpoint2 ptO4 ptO8
      rProof5 = 0.5 * dist2 ptO4 ptO8

      -- Spacious bounding box with room at bottom for title and legend
      circBounds = concat [ [(fst c - r, snd c - r), (fst c + r, snd c + r)] | (c, r) <- pen1 ++ pen2 ]
      allPts = [ptA, ptB, ptC, ptD, ptE, ptF, ptM, ptP', ptQ', ptR']
               ++ [ptP, ptPa, ptPb, ptPe, ptQ, ptQa, ptQd, ptQf, ptR, ptRb, ptRc, ptRf, ptS, ptSc, ptSd, ptSe]
               ++ [ptP1, ptQ1, ptR1, ptS1, ptP2, ptQ2, ptR2, ptS2, ptP3, ptQ3, ptR3, ptS3, ptP4, ptQ4, ptR4, ptS4]
               ++ [ptO1, ptO2, ptO3, ptO4, ptO5, ptO6, ptO7, ptO8]
               ++ circBounds
      xSpan = maximum (map fst allPts) - minimum (map fst allPts)
      ySpan = maximum (map snd allPts) - minimum (map snd allPts)
      padX  = 0.09 * xSpan
      padY  = 0.09 * ySpan
      xMin  = minimum (map fst allPts) - padX
      xMax  = maximum (map fst allPts) + padX
      yMin  = minimum (map snd allPts) - padY * 1.95
      yMax  = maximum (map snd allPts) + padY

      wWorld = xMax - xMin
      hWorld = yMax - yMin
      vpW = if wWorld >= hWorld then 580.0 else 580.0 * (wWorld / hWorld)
      vpH = if hWorld >= wWorld then 580.0 else 580.0 * (hWorld / wWorld)

      -- Layer 1: faint excentral/bisector webs
      exTri [p, pa, pb, pe] =
        [ euSegment faint (ssVeryThin ss * 0.90) pa pb
        , euSegment faint (ssVeryThin ss * 0.90) pb pe
        , euSegment faint (ssVeryThin ss * 0.90) pe pa
        , euDashed  faint (ssVeryThin ss * 0.70) [2.0, 2.2] p pa
        , euDashed  faint (ssVeryThin ss * 0.70) [2.0, 2.2] p pb
        , euDashed  faint (ssVeryThin ss * 0.70) [2.0, 2.2] p pe
        ]
      exTri _ = []

      -- Layer 2: orthogonal coaxial axes l, l' and right-angle symbol at M
      axisItems =
        [ euDashed pine (ssThin ss * 0.95) [4.5, 2.8] (xMin + padX * 0.45, snd ptM) (xMax - padX * 0.45, snd ptM)
        , euDashed pine (ssThin ss * 0.95) [4.5, 2.8] (fst ptM, yMin + padY * 1.35) (fst ptM, yMax - padY * 0.4)
        , euRightAngle pine (ssVeryThin ss * 1.25) 5.5 (xMax - padX * 0.45, snd ptM) ptM (fst ptM, yMax - padY * 0.4)
        ]

      -- Layer 3: dashed amber circle on diameter O4-O8 through P', Q', R', M
      proof5Items =
        [ EuCircle cProof5 rProof5 Nothing (Just (dashedStroke amber (ssThin ss * 0.95) [3.5, 2.5]))
        ]

      -- Layer 4: two orthogonal 4-circle coaxial pencils
      pencil1Items = [euCircle cobalt  (ssThin ss * 1.25) c r | (c, r) <- pen1]
      pencil2Items = [euCircle carmine (ssThin ss * 1.25) c r | (c, r) <- pen2]

      -- Layer 5: bold complete quadrilateral ABCDEF
      quadLines =
        [ euSegment ink (ssSemiThick ss * 1.20) ptA ptE
        , euSegment ink (ssSemiThick ss * 1.20) ptA ptF
        , euSegment ink (ssSemiThick ss * 1.20) ptB ptE
        , euSegment ink (ssSemiThick ss * 1.20) ptD ptF
        ]

      -- Layer 6: distinct point styles by mathematical role
      quadPts = map (euPoint 1.55 ink) [ptA, ptB, ptC, ptD, ptE, ptF]
      cenPts  = map (euHollowPoint 1.45 ink)
                  [ptP, ptPa, ptPb, ptPe, ptQ, ptQa, ptQd, ptQf, ptR, ptRb, ptRc, ptRf, ptS, ptSc, ptSd, ptSe]
      secPts  = map (euHollowPoint 1.15 indigo)
                  [ptP1, ptQ1, ptR1, ptS1, ptP2, ptQ2, ptR2, ptS2, ptP3, ptQ3, ptR3, ptS3, ptP4, ptQ4, ptR4, ptS4]
      midPts  = map (euPoint 1.45 amber) [ptP', ptQ', ptR']
      o1Pts   = map (euPoint 1.35 cobalt)  [ptO1, ptO2, ptO3, ptO4]
      o2Pts   = map (euPoint 1.35 carmine) [ptO5, ptO6, ptO7, ptO8]
      mPtItem = [euPoint 2.15 pine ptM]

      -- Layer 7: all 50 point labels placed automatically via euAutoLabels
      autoLbls = euAutoLabels 0.50 ink
        [ (ptA, "A"), (ptB, "B"), (ptC, "C"), (ptD, "D"), (ptE, "E"), (ptF, "F"), (ptM, "M")
        , (ptP, "P"), (ptPa, "P_A"), (ptPb, "P_B"), (ptPe, "P_E")
        , (ptQ, "Q"), (ptQa, "Q_A"), (ptQd, "Q_D"), (ptQf, "Q_F")
        , (ptR, "R"), (ptRb, "R_B"), (ptRc, "R_C"), (ptRf, "R_F")
        , (ptS, "S"), (ptSc, "S_C"), (ptSd, "S_D"), (ptSe, "S_E")
        , (ptP1, "P_1"), (ptQ1, "Q_1"), (ptR1, "R_1"), (ptS1, "S_1")
        , (ptP2, "P_2"), (ptQ2, "Q_2"), (ptR2, "R_2"), (ptS2, "S_2")
        , (ptP3, "P_3"), (ptQ3, "Q_3"), (ptR3, "R_3"), (ptS3, "S_3")
        , (ptP4, "P_4"), (ptQ4, "Q_4"), (ptR4, "R_4"), (ptS4, "S_4")
        , (ptP', "P'"), (ptQ', "Q'"), (ptR', "R'")
        , (ptO1, "O_1"), (ptO2, "O_2"), (ptO3, "O_3"), (ptO4, "O_4")
        , (ptO5, "O_5"), (ptO6, "O_6"), (ptO7, "O_7"), (ptO8, "O_8")
        ]

      -- Layer 8: axis labels, title, and compact color legend
      yLeg  = yMin + padY * 0.88
      yTit  = yMin + padY * 0.30
      xMid  = 0.5 * (xMin + xMax)
      legDx = 0.22 * xSpan
      legendItems =
        [ euPoint 1.8 cobalt  (xMid - 1.65 * legDx, yLeg)
        , euLabel PosRight 0.50 cobalt  (xMid - 1.62 * legDx, yLeg) "\\text{Pencil } l\\,(O_1\\text{--}O_4)"
        , euPoint 1.8 carmine (xMid - 0.58 * legDx, yLeg)
        , euLabel PosRight 0.50 carmine (xMid - 0.55 * legDx, yLeg) "\\text{Pencil } l'\\,(O_5\\text{--}O_8)"
        , euPoint 1.8 indigo  (xMid + 0.50 * legDx, yLeg)
        , euLabel PosRight 0.50 indigo  (xMid + 0.53 * legDx, yLeg) "P_1\\text{--}S_4\\text{ (16 pts)}"
        , euPoint 1.8 amber   (xMid + 1.38 * legDx, yLeg)
        , euLabel PosRight 0.50 amber   (xMid + 1.41 * legDx, yLeg) "\\odot(O_4 O_8): P',Q',R',M"
        ]

      axisLabels =
        [ euLabel PosAbove 0.62 pine (xMax - padX * 0.55, snd ptM) "l"
        , euLabel PosRight 0.62 pine (fst ptM, yMax - padY * 0.55) "l'"
        , euCenterLabel 0.64 ink (xMid, yTit)
            "\\text{Theorem 8 (Clear Edition): Complete Quadrilateral, 32 Concyclic Points \\& Orthogonal Pencils}"
        ] ++ legendItems

      items =
        concatMap exTri
          [ [ptP, ptPa, ptPb, ptPe], [ptQ, ptQa, ptQd, ptQf]
          , [ptR, ptRb, ptRc, ptRf], [ptS, ptSc, ptSd, ptSe] ]
        ++ axisItems
        ++ proof5Items
        ++ pencil1Items
        ++ pencil2Items
        ++ quadLines
        ++ o1Pts ++ o2Pts ++ secPts ++ midPts ++ cenPts ++ quadPts ++ mPtItem
        ++ autoLbls
        ++ axisLabels
  in renderEuclid (euclidScene fig (xMin, xMax, yMin, yMax) (C.Viewport vpW vpH) items)
