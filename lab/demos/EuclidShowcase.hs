-- tkz-euclide / tkz-elements style showcase over MathDraw.Lab.Euclid & FigureTheme:
--   1. apolloniusSpieker: Apollonius circle, excircles, nine-point circle, Spieker & Lemoine centers
--   2. rosetteClip:       Circle-clipped rosette (OverlayGroup in/out clipping)
--   3. symmedianIncenter: Symmedian (L), Incenter (I), and Centroid (G) cevians with hollow markers
module EuclidShowcase
  ( figure
  , apolloniusSpieker
  , rosetteClip
  , symmedianIncenter
  ) where

import qualified MathDraw.Core as C
import MathDraw.Lab

-- ============================================================================
-- Figure 1: Apollonius / Spieker / Excircle / Nine-Point Circle Construction
-- ============================================================================

apolloniusSpieker :: Figure
apolloniusSpieker =
  let fig = ptFigure themeTextbook
      ss  = ftStrokeScale fig
      ptA = (0.0, 0.0)
      ptB = (6.0, 0.0)
      ptC = (0.8, 4.0)

      ptN  = eulerCenter ptA ptB ptC
      ptO  = circumcenter ptA ptB ptC
      ptK  = lemoinePoint ptA ptB ptC
      (ptJa, ptJb, ptJc) = excenters ptA ptB ptC
      (_ptMa, _ptMb, ptMc) = medialTriangle ptA ptB ptC
      ptSp = spiekerCenter ptA ptB ptC

      -- Excenter projections onto sides (Y on BC, Z on AC, X on AB)
      ptXa = projectOntoLine ptJa ptA ptB
      ptZa = projectOntoLine ptJa ptA ptC
      ptXb = projectOntoLine ptJb ptA ptB
      ptYb = projectOntoLine ptJb ptB ptC
      ptYc = projectOntoLine ptJc ptB ptC
      ptZc = projectOntoLine ptJc ptA ptC

      -- Parallels & reflections
      ptXc = parallelThrough ptZa ptA ptB
      ptC' = interLL ptZa ptXc ptC ptB
      ptYa = parallelThrough ptZc ptB ptC
      ptA' = interLL ptZc ptYa ptA ptB
      ptAb = reflectOverLine ptC' ptJa ptJc
      ptCb = reflectOverLine ptA' ptJa ptJc

      -- Apollonius circle (Q, rQ)
      ptQ  = interLL ptK ptO ptN ptSp
      rQ   = dist2 ptQ ptCb

      -- Intersections of triangle sidelines & excenter rays with Apollonius circle
      ptBa = interLCNextTo ptA' ptA ptB ptQ rQ
      (ptCa, ptAc) =
        let (p1, p2) = interLC ptA ptC ptQ rQ
        in if snd p1 <= snd p2 then (p1, p2) else (p2, p1)
      ptBc = interLCNextTo ptC' ptB ptC' ptQ rQ

      ptF'a = interLCNextTo ptJa ptJa ptQ ptQ rQ
      ptF'b = interLCNextTo ptJb ptJb ptQ ptQ rQ
      ptF'c = interLCNextTo ptJc ptJc ptQ ptQ rQ

      (ptEa, rEa) = excircle ptA ptB ptC
      (ptEb, rEb) = excircle ptB ptC ptA
      (ptEc, rEc) = excircle ptC ptA ptB
      (ptE,  rE)  = ninePointCircle ptA ptB ptC

      ptFa = interLCOther ptF'a ptSp ptF'a ptJa rEa
      ptFb = interLCOther ptF'b ptSp ptF'b ptJb rEb
      ptFc = interLCOther ptF'c ptSp ptF'c ptJc rEc

      ptA'' =
        let (p1, p2) = interLC ptMc ptSp ptQ rQ
        in if snd p1 >= snd p2 then p1 else p2

      -- Palette tuned to tkz-euclide aesthetics over FigureTheme stroke ladder
      tealInk    = rgba 0.08 0.45 0.48 1.0
      circleGray = rgba 0.62 0.62 0.64 1.0
      redCol     = rgba 0.85 0.22 0.22 1.0
      redLight   = rgba 0.90 0.36 0.36 1.0
      orangeCol  = rgba 0.88 0.52 0.14 1.0
      darkRed    = rgba 0.52 0.14 0.14 1.0
      darkGreen  = rgba 0.18 0.48 0.20 1.0
      limeGreen  = rgba 0.32 0.78 0.32 1.0
      inkCol     = fpInk (ftPalette fig)
      thinW      = ssThin ss * 0.90
      fineW      = ssVeryThin ss * 1.35
      dashPat    = [3.2, 2.2]

      allCircles =
        [ euCircle circleGray fineW ptQ rQ
        , euCircle circleGray fineW ptE rE
        , euCircle circleGray fineW ptEa rEa
        , euCircle circleGray fineW ptEb rEb
        , euCircle circleGray fineW ptEc rEc
        ]

      dashedTeal = map (uncurry (euDashed tealInk fineW dashPat))
        [ (ptA, ptA'), (ptC, ptC'), (ptA', ptZc), (ptZa, ptC')
        , (ptB, ptCb), (ptB, ptAb), (ptA, ptCa), (ptC, ptAc)
        , (ptJa, ptXa), (ptJb, ptYb), (ptJc, ptZc)
        ]

      clippedLines =
        [ euLineInCircle orangeCol fineW ptK ptO ptQ rQ
        , euLineInCircle darkRed   fineW ptN ptSp ptQ rQ
        ]

      coloredSegs =
        [ euPolygon tealInk thinW [ptA, ptB, ptC]
        , euSegment tealInk fineW ptFc ptF'c
        , euSegment tealInk fineW ptFb ptF'b
        , euSegment tealInk fineW ptFa ptF'a
        , euSegment darkGreen fineW ptMc ptN
        , euSegment darkGreen fineW ptMc ptA''
        , euSegment darkGreen fineW ptA'' ptQ
        ]
        ++ map (uncurry (euDashed redLight fineW dashPat))
             [ (ptAc, ptAb), (ptCa, ptCb), (ptBa, ptBc)
             , (ptJa, ptJc), (ptA', ptCb), (ptC', ptAb)
             ]
        ++ map (uncurry (euSegment redCol fineW))
             [ (ptCb, ptAb), (ptBc, ptAc), (ptBa, ptCa), (ptA', ptC') ]
        ++ map (uncurry (euSegmentMark redCol fineW 3.2))
             [ (ptCb, ptAb), (ptBc, ptAc), (ptBa, ptCa) ]
        ++ [ euRightAngle inkCol fineW 4.0 ptJc ptZc ptA
           , euRightAngle inkCol fineW 4.0 ptJa ptXa ptB
           , euRightAngle inkCol fineW 4.0 ptJb ptYb ptC
           ]
        ++ map (uncurry (euDashed limeGreen fineW dashPat))
             [ (ptA, ptF'a), (ptB, ptF'b), (ptC, ptF'c) ]

      pts = map (euPoint 1.15 inkCol)
        [ ptA, ptB, ptC, ptK, ptJa, ptJb, ptJc, ptQ, ptN, ptO, ptSp, ptMc
        , ptXa, ptXb, ptYb, ptYc, ptZa, ptZc
        , ptA', ptC', ptA'', ptAb, ptCb, ptBc, ptCa, ptAc, ptBa
        , ptFa, ptFb, ptFc, ptF'a, ptF'b, ptF'c
        ]

      scL = 0.56
      lbl pos p t = euLabel pos scL tealInk p t
      labels =
        [ lbl PosBelow ptJa "J_a", lbl PosBelow ptJb "J_b", lbl PosBelow ptJc "J_c"
        , lbl PosBelow ptQ  "Q",   lbl PosBelow ptXa "X_a", lbl PosBelow ptXb "X_b"
        , lbl PosBelow ptZa "Z_a", lbl PosBelow ptZc "Z_c", lbl PosBelow ptAb "A_b"
        , lbl PosBelow ptCb "C_b", lbl PosBelow ptBc "B_c", lbl PosBelow ptCa "C_a"
        , lbl PosBelow ptAc "A_c", lbl PosBelow ptBa "B_a", lbl PosBelow ptF'b "F'_b"
        , lbl PosAbove ptO  "O",   lbl PosAbove ptK  "K",   lbl PosAbove ptF'a "F'_a"
        , lbl PosAbove ptFa "F_a", lbl PosAbove ptA'' "A''"
        , lbl PosBelow ptB  "B",   lbl PosBelow ptF'c "F'_c", lbl PosBelow ptYc "Y_c"
        , lbl PosBelow ptN  "N",   lbl PosBelow ptSp "S_p", lbl PosBelow ptFc "F_c"
        , lbl PosBelow ptMc "M_c"
        , lbl PosLeft  ptA' "A'",  lbl PosLeft  ptC' "C'",  lbl PosLeft  ptFb "F_b"
        , lbl PosRight ptC  "C"
        , lbl PosBelowRight ptA "A"
        , lbl PosAboveRight ptYb "Y_b"
        ]

      -- Fit bounding box tightly around the Apollonius circle + A', C'
      (qx, qy) = ptQ
      bnds = (qx - rQ - 1.4, qx + rQ + 1.0, qy - rQ - 1.0, qy + rQ + 1.0)
      items = allCircles ++ dashedTeal ++ clippedLines ++ coloredSegs ++ pts ++ labels
  in renderEuclid (euclidScene fig bnds (C.Viewport 340.0 320.0) items)

-- ============================================================================
-- Figure 2: Circle-Clipped Rosette (OverlayGroup in/out clipping)
-- ============================================================================

rosetteClip :: Figure
rosetteClip =
  let fig = ptFigure themeTextbook
      ss  = ftStrokeScale fig
      ptA = (0.0, 0.0)
      ptB = (6.0, 0.0)
      (ptC, ptD) = squareFromEdge ptA ptB
      ptM = midpoint2 ptA ptB
      ptN = midpoint2 ptA ptD
      ptO = midpoint2 ptB ptC
      ptP = midpoint2 ptC ptD
      r   = 3.0

      tealFill = rgba 0.14 0.56 0.56 0.22
      tealEdge = rgba 0.16 0.56 0.56 0.85
      arcGray  = rgba 0.55 0.58 0.60 0.85
      fineW    = ssThin ss * 0.90

      items =
        [ euClipCircleOut ptM r [euClipCircleOut ptP r [euFillPolygon tealFill [ptM, ptN, ptP, ptO]]]
        , euClipCircleOut ptN r [euClipCircleOut ptO r [euFillPolygon tealFill [ptM, ptN, ptP, ptO]]]
        , euClipCircleIn  ptP r [euClipCircleIn  ptN r [euFillPolygon tealFill [ptN, ptP, ptD]]]
        , euClipCircleIn  ptO r [euClipCircleIn  ptP r [euFillPolygon tealFill [ptP, ptC, ptO]]]
        , euClipCircleIn  ptM r [euClipCircleIn  ptO r [euFillPolygon tealFill [ptO, ptB, ptM]]]
        , euClipCircleIn  ptN r [euClipCircleIn  ptM r [euFillPolygon tealFill [ptA, ptM, ptN]]]
        , euSemicircle arcGray fineW ptM ptB
        , euSemicircle arcGray fineW ptN ptA
        , euSemicircle arcGray fineW ptO ptC
        , euSemicircle arcGray fineW ptP ptD
        , euPolygon tealEdge fineW [ptA, ptB, ptC, ptD]
        , euPolygon tealEdge fineW [ptM, ptN, ptP, ptO]
        ]
  in renderEuclid (euclidScene fig (0.0, 6.0, 0.0, 6.0) (C.Viewport 220.0 220.0) items)

-- ============================================================================
-- Figure 3: Symmedian (L), Incenter (I), Centroid (G) (tkz-elements style)
-- ============================================================================

symmedianIncenter :: Figure
symmedianIncenter =
  let fig = ptFigure themeTextbook
      ss  = ftStrokeScale fig
      ptA = (0.0, 0.0)
      ptB = (6.0, 0.0)
      ptC = (2.4, 1.8)

      ptL = lemoinePoint ptA ptB ptC
      ptI = incenter ptA ptB ptC
      ptG = centroid ptA ptB ptC
      (ptLa, ptLb, ptLc) = symmedianTriangle ptA ptB ptC
      (ptIa, ptIb, ptIc) = incentralTriangle ptA ptB ptC
      (ptMa, ptMb, ptMc) = medialTriangle ptA ptB ptC

      tealInk = rgba 0.05 0.44 0.44 1.0
      edgeCol = rgba 0.48 0.66 0.66 0.85
      skyBlue = rgba 0.38 0.74 0.96 0.90
      coral   = rgba 0.92 0.44 0.44 0.85
      leafGrn = rgba 0.42 0.84 0.36 0.90
      fineW   = ssThin ss * 0.90

      items =
        [ euPolygon edgeCol fineW [ptA, ptB, ptC]
        , euSegment skyBlue fineW ptA ptLa
        , euSegment skyBlue fineW ptB ptLb
        , euSegment skyBlue fineW ptC ptLc
        , euDashed  coral   fineW [3.5, 2.5] ptA ptIa
        , euDashed  coral   fineW [3.5, 2.5] ptB ptIb
        , euDashed  coral   fineW [3.5, 2.5] ptC ptIc
        , euSegment leafGrn fineW ptA ptMa
        , euSegment leafGrn fineW ptB ptMb
        , euSegment leafGrn fineW ptC ptMc
        ]
        ++ map (euHollowPoint 1.8 tealInk)
             [ptA, ptB, ptC, ptL, ptI, ptG, ptLa, ptLb, ptLc, ptIa, ptIb, ptIc, ptMa, ptMb, ptMc]
        ++ [ euLabel PosBelow     0.78 tealInk ptA  "A"
           , euLabel PosBelow     0.78 tealInk ptB  "B"
           , euLabel PosAbove     0.78 tealInk ptC  "C"
           , euLabel PosBelow     0.75 tealInk ptL  "L"
           , euLabel PosBelow     0.75 tealInk ptI  "I"
           , euLabel PosBelow     0.75 tealInk ptG  "G"
           , euLabel PosAboveRight 0.72 tealInk ptLa "L_a"
           , euLabel PosAboveRight 0.72 tealInk ptIa "I_a"
           , euLabel PosAboveRight 0.72 tealInk ptMa "M_a"
           , euLabel PosAboveLeft 0.72 tealInk ptLb "L_b"
           , euLabel PosAboveLeft 0.72 tealInk ptIb "I_b"
           , euLabel PosLeft      0.72 tealInk ptMb "M_b"
           , euLabel PosBelow     0.72 tealInk ptLc "L_c"
           , euLabel PosBelow     0.72 tealInk ptIc "I_c"
           , euLabel PosBelow     0.72 tealInk ptMc "M_c"
           ]
  in renderEuclid (euclidScene fig (-0.4, 6.4, -0.45, 2.25) (C.Viewport 280.0 160.0) items)

figure :: Figure
figure =
  hstackSepM 18.0
    [ apolloniusSpieker
    , vstackSepM 16.0 [rosetteClip, symmedianIncenter]
    ]
