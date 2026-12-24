-- Dense Geometry-Aware Automatic Label Placement Showcase (33 labels, zero manual hints):
-- Renders the Apollonius-Spieker excircle configuration using euAutoLabels,
-- measuring exact LaTeX bounding boxes and running 3-ring polar simulated annealing
-- against all segments, circles, points, and viewport boundaries.
module AutoLabelShowcase
  ( figure
  , apolloniusAutoLabels
  ) where

import qualified MathDraw.Core as C
import MathDraw.Lab

apolloniusAutoLabels :: Figure
apolloniusAutoLabels =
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
      labels = euAutoLabels scL tealInk
        [ (ptJa, "J_a"), (ptJb, "J_b"), (ptJc, "J_c")
        , (ptQ,  "Q"),   (ptXa, "X_a"), (ptXb, "X_b")
        , (ptZa, "Z_a"), (ptZc, "Z_c"), (ptAb, "A_b")
        , (ptCb, "C_b"), (ptBc, "B_c"), (ptCa, "C_a")
        , (ptAc, "A_c"), (ptBa, "B_a"), (ptF'b, "F'_b")
        , (ptO,  "O"),   (ptK,  "K"),   (ptF'a, "F'_a")
        , (ptFa, "F_a"), (ptA'', "A''")
        , (ptB,  "B"),   (ptF'c, "F'_c"), (ptYc, "Y_c")
        , (ptN,  "N"),   (ptSp, "S_p"), (ptFc, "F_c")
        , (ptMc, "M_c")
        , (ptA', "A'"),  (ptC', "C'"),  (ptFb, "F_b")
        , (ptC,  "C"),   (ptA,  "A"),   (ptYb, "Y_b")
        ]

      -- Fit bounding box tightly around the Apollonius circle + A', C'
      (qx, qy) = ptQ
      bnds = (qx - rQ - 1.4, qx + rQ + 1.0, qy - rQ - 1.0, qy + rQ + 1.0)
      items = allCircles ++ dashedTeal ++ clippedLines ++ coloredSegs ++ pts ++ labels
  in renderEuclid (euclidScene fig bnds (C.Viewport 340.0 320.0) items)

-- ============================================================================
-- Figure 2: Circle-Clipped Rosette (OverlayGroup in/out clipping)

figure :: Figure
figure = apolloniusAutoLabels
