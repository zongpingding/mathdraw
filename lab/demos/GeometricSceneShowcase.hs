-- Declarative GeometricScene Showcase (Wolfram-style constraint solving & conjecture discovery):
--   1. malfattiCircles:     Malfatti's Problem (9 nonlinear tangency equations)
--   2. steinerChain6:       Non-concentric 6-circle Steiner chain (21 unknowns)
--   3. simsonConjecture:    Simson's Line via RandomInstance + FindGeometricConjectures
--   4. varignonRandomPanel: Varignon's Theorem via RandomInstance x2 + GeometricSolveValues
module GeometricSceneShowcase
  ( figure
  , malfattiCircles
  , steinerChain6
  , simsonConjecture
  , varignonRandomPanel
  ) where

import qualified MathDraw.Core as C
import MathDraw.Lab

-- ============================================================================
-- 1. Malfatti's Problem (Declared purely via tangency predicates)
-- ============================================================================

malfattiCircles :: Figure
malfattiCircles =
  let fig = ptFigure themeTextbook
      ss  = ftStrokeScale fig
      ink = fpInk (ftPalette fig)
      cobalt  = figureAccent fig 0
      carmine = figureAccent fig 1
      pine    = figureAccent fig 2

      (sceneSpec, (vA, vB, vC), (c1, c2, c3)) = sceneMalfatti
      sol = case solveScene defaultSolveConfig sceneSpec of
              Right r  -> r
              Left err -> error ("Malfatti solve failed: " ++ err)

      ptA = solvedPoint sol vA
      ptB = solvedPoint sol vB
      ptC = solvedPoint sol vC
      (o1, r1) = solvedCircle sol c1
      (o2, r2) = solvedCircle sol c2
      (o3, r3) = solvedCircle sol c3

      t12 = lerp2 (r1 / (r1 + r2)) o1 o2
      t23 = lerp2 (r2 / (r2 + r3)) o2 o3
      t31 = lerp2 (r3 / (r3 + r1)) o3 o1
      sideTangs =
        [ projectOntoLine o1 ptA ptB, projectOntoLine o1 ptC ptA
        , projectOntoLine o2 ptA ptB, projectOntoLine o2 ptB ptC
        , projectOntoLine o3 ptB ptC, projectOntoLine o3 ptC ptA
        ]

      items =
        [ euFillCircle (rgba 0.11 0.29 0.58 0.11) cobalt  (ssThick ss) o1 r1
        , euFillCircle (rgba 0.72 0.14 0.18 0.11) carmine (ssThick ss) o2 r2
        , euFillCircle (rgba 0.11 0.45 0.26 0.11) pine    (ssThick ss) o3 r3
        , euDashed (rgba 0.40 0.42 0.46 0.65) (ssVeryThin ss * 1.3) [2.5, 2.0] o1 o2
        , euDashed (rgba 0.40 0.42 0.46 0.65) (ssVeryThin ss * 1.3) [2.5, 2.0] o2 o3
        , euDashed (rgba 0.40 0.42 0.46 0.65) (ssVeryThin ss * 1.3) [2.5, 2.0] o3 o1
        , euPolygon ink (ssSemiThick ss * 1.1) [ptA, ptB, ptC]
        ]
        ++ map (euHollowPoint 1.5 ink) ([t12, t23, t31] ++ sideTangs)
        ++ [ euPoint 1.3 cobalt  o1, euPoint 1.3 carmine o2, euPoint 1.3 pine o3
           , euLabel PosBelowLeft  0.74 ink ptA "A"
           , euLabel PosBelowRight 0.74 ink ptB "B"
           , euLabel PosAbove      0.74 ink ptC "C"
           , euCenterLabel 0.70 cobalt  (fst o1 - 0.12, snd o1 - 0.14) "C_1"
           , euCenterLabel 0.70 carmine (fst o2 + 0.14, snd o2 - 0.10) "C_2"
           , euCenterLabel 0.70 pine    (fst o3 - 0.05, snd o3 + 0.18) "C_3"
           , euCenterLabel 0.72 ink (2.8, -0.58) "\\text{Malfatti's Problem (9 nonlinear constraints)}"
           ]
  in renderEuclid (euclidScene fig (-0.45, 6.05, -0.82, 4.55) (C.Viewport 280.0 235.0) items)

-- ============================================================================
-- 2. Non-Concentric 6-Circle Steiner Chain (21 unknowns solved simultaneously)
-- ============================================================================

steinerChain6 :: Figure
steinerChain6 =
  let fig = ptFigure themeTextbook
      ss  = ftStrokeScale fig
      ink = fpInk (ftPalette fig)
      cobalt  = figureAccent fig 0
      carmine = figureAccent fig 1

      (cOut, s1) = addFixedCircle (0.0, 0.0) 1.0 emptyScene
      (cIn,  s2) = addFreeCircle (0.28, 0.0) 0.30 s1

      addRing i sc =
        let ang = 2.0 * pi * fromIntegral (i :: Int) / 6.0
        in addFreeCircle (0.65 * cos ang, 0.65 * sin ang) 0.28 sc
      (k0, s3) = addRing 0 s2
      (k1, s4) = addRing 1 s3
      (k2, s5) = addRing 2 s4
      (k3, s6) = addRing 3 s5
      (k4, s7) = addRing 4 s6
      (k5, s8) = addRing 5 s7
      ring = [k0, k1, k2, k3, k4, k5]

      cyclicPairs = zip ring (drop 1 ring ++ [k0])
      porismSpec = addConstraints
        ( [ CFixCircleCenter cIn (0.28, 0.0), CPositiveRadius cIn 0.08 ]
          ++ [CTangentInt cOut k | k <- ring]
          ++ [CTangentExt cIn  k | k <- ring]
          ++ [CTangentExt a b | (a, b) <- cyclicPairs]
          ++ [CPositiveRadius k 0.05 | k <- ring]
        ) s8

      sol = case solveScene defaultSolveConfig porismSpec of
              Right r  -> r
              Left err -> error ("Steiner chain solve failed: " ++ err)

      (oIn, rIn) = solvedCircle sol cIn
      solvedRing = map (solvedCircle sol) ring
      centers    = map fst solvedRing

      ringColors = [rgba 0.11 0.29 0.58 0.14, rgba 0.14 0.52 0.54 0.14]
      chainItems =
        [ euFillCircle (ringColors !! (i `mod` 2)) cobalt (ssThick ss * 0.9) c r
        | (i, (c, r)) <- zip [0 :: Int ..] solvedRing ]
      ringTangs =
        [ lerp2 (rA / (rA + rB)) cA cB
        | ((cA, rA), (cB, rB)) <- zip solvedRing (drop 1 solvedRing ++ [head solvedRing]) ]

      items =
        [ euCircle ink (ssSemiThick ss * 1.1) (0.0, 0.0) 1.0
        , euFillCircle (rgba 0.72 0.14 0.18 0.10) carmine (ssSemiThick ss * 1.1) oIn rIn
        ]
        ++ chainItems
        ++ [euDashed (rgba 0.35 0.38 0.42 0.55) (ssVeryThin ss * 1.3) [2.5, 2.0] a b
           | (a, b) <- zip centers (drop 1 centers ++ [head centers])]
        ++ map (euHollowPoint 1.5 ink) ringTangs
        ++ map (euPoint 1.1 cobalt) centers
        ++ [ euPoint 1.2 carmine oIn
           , euLabel PosBelowRight 0.70 carmine oIn "I"
           , euLabel PosAboveRight 0.70 ink (0.74, 0.72) "\\Gamma_O"
           , euCenterLabel 0.72 ink (0.0, -1.16) "\\text{Steiner 6-Chain (21 unknowns, LM solved)}"
           ]
  in renderEuclid (euclidScene fig (-1.14, 1.14, -1.26, 1.10) (C.Viewport 280.0 235.0) items)

-- ============================================================================
-- 3. Simson's Line: RandomInstance + FindGeometricConjectures
-- ============================================================================

simsonConjecture :: Figure
simsonConjecture =
  let fig = ptFigure themeTextbook
      ss  = ftStrokeScale fig
      ink = fpInk (ftPalette fig)
      cobalt  = figureAccent fig 0
      carmine = figureAccent fig 1
      pine    = figureAccent fig 2

      (sc, (vA, vB, vC), vP, cO, (vD, vE, vF)) = sceneSimsonLine
      -- Discover Collinear(D, E, F) numerically, then prove it algebraically with Wu's Method!
      proved = findAndProveConjectures 7 5 sc
      foundSimson = any (\pc -> conjKind (pcConjecture pc) == ConjCollinear "D" "E" "F" && isProved (pcProof pc)) proved

      sol = case randomInstance 42 defaultSolveConfig sc of
              Right r  -> r
              Left err -> error ("Simson RandomInstance failed: " ++ err)

      pA = solvedPoint sol vA; pB = solvedPoint sol vB; pC = solvedPoint sol vC
      pP = solvedPoint sol vP
      pD = solvedPoint sol vD; pE = solvedPoint sol vE; pF = solvedPoint sol vF
      (oCen, oRad) = solvedCircle sol cO

      -- Extend Simson line slightly beyond extreme feet
      extLine a b = (lerp2 (-0.18) a b, lerp2 1.18 a b)
      (sStart, sEnd) = extLine pE pF
      xs = map fst [pA, pB, pC, pP, pD, pE, pF, (fst oCen - oRad, 0.0), (fst oCen + oRad, 0.0)]
      ys = map snd [pA, pB, pC, pP, pD, pE, pF, (0.0, snd oCen - oRad), (0.0, snd oCen + oRad)]
      xMin = minimum xs - 0.35; xMax = maximum xs + 0.35
      yMin = minimum ys - 0.85; yMax = maximum ys + 0.35
      midX = 0.5 * (xMin + xMax)

      badge = if foundSimson
                then "\\text{Simson Line: } \\mathsf{Collinear}(D,E,F) \\text{ — Wu-Proved (QED)}"
                else "\\text{Simson Line}"

      items =
        [ euCircle (rgba 0.11 0.29 0.58 0.45) (ssThin ss * 1.1) oCen oRad
        , euFillPolygon (rgba 0.11 0.29 0.58 0.06) [pA, pB, pC]
        , euPolygon ink (ssSemiThick ss * 1.05) [pA, pB, pC]
        -- Dashed extension of side AB to foot F
        , euDashed (rgba 0.45 0.47 0.50 0.55) (ssVeryThin ss * 1.2) [2.5, 2.0] pB pF
        , euDashed (rgba 0.45 0.47 0.50 0.55) (ssVeryThin ss * 1.2) [2.5, 2.0] pC pE
        -- Perpendicular drops from P to D, E, F
        , euDashed pine (ssThin ss * 1.0) [3.0, 2.0] pP pD
        , euDashed pine (ssThin ss * 1.0) [3.0, 2.0] pP pE
        , euDashed pine (ssThin ss * 1.0) [3.0, 2.0] pP pF
        , euRightAngle pine (ssVeryThin ss * 1.2) 0.20 pP pD pB
        , euRightAngle pine (ssVeryThin ss * 1.2) 0.20 pP pE pC
        , euRightAngle pine (ssVeryThin ss * 1.2) 0.20 pP pF pA
        -- Auto-discovered Simson line highlighted in carmine!
        , euSegment carmine (ssThick ss * 1.15) sStart sEnd
        ]
        ++ map (euPoint 1.4 ink) [pA, pB, pC]
        ++ [ euPoint 1.8 cobalt pP ]
        ++ map (euHollowPoint 1.6 carmine) [pD, pE, pF]
        ++ [ euLabel PosBelowLeft  0.72 ink pA "A"
           , euLabel PosBelowLeft 0.72 ink pB "B"
           , euLabel PosAbove      0.72 ink pC "C"
           , euLabel PosAboveRight 0.72 cobalt pP "P"
           , euLabel PosRight      0.68 carmine pD "D"
           , euLabel PosAboveLeft  0.68 carmine pE "E"
           , euLabel PosBelowRight 0.68 carmine pF "F"
           , euCenterLabel 0.70 ink (midX, yMin + 0.30) badge
           ]
  in renderEuclid (euclidScene fig (xMin, xMax, yMin, yMax) (C.Viewport 280.0 235.0) items)

-- ============================================================================
-- 4. Varignon's Theorem: RandomInstance x2 + GeometricSolveValues
-- ============================================================================

varignonRandomPanel :: Figure
varignonRandomPanel =
  let fig = ptFigure themeTextbook
      ss  = ftStrokeScale fig
      ink = fpInk (ftPalette fig)
      cobalt  = figureAccent fig 0
      carmine = figureAccent fig 1

      (sc, (vA, vB, vC, vD), (m1, m2, m3, m4)) = sceneVarignon
      sols = randomInstances 11 2 defaultSolveConfig sc
      proved = findAndProveConjectures 11 4 sc
      hasPar = any (\pc -> conjKind (pcConjecture pc) == ConjParallel "M1" "M2" "M3" "M4" && isProved (pcProof pc)) proved

      -- Verify Area(M1M2M3M4) / Area(ABCD) == 0.5 via GeometricSolveValues
      areaQuad a b c d = ExprAdd (ExprArea a b c) (ExprArea a c d)
      ratioExpr = ExprDiv (areaQuad m1 m2 m3 m4) (areaQuad vA vB vC vD)

      drawInst dxShift sol =
        let sh (x, y) = (x + dxShift, y)
            pA = sh (solvedPoint sol vA); pB = sh (solvedPoint sol vB)
            pC = sh (solvedPoint sol vC); pD = sh (solvedPoint sol vD)
            q1 = sh (solvedPoint sol m1); q2 = sh (solvedPoint sol m2)
            q3 = sh (solvedPoint sol m3); q4 = sh (solvedPoint sol m4)
            ratio = geometricSolveValue sol ratioExpr
            rStr  = take 5 (show (ratio + 1.0e-9))
        in [ euFillPolygon (rgba 0.11 0.29 0.58 0.06) [pA, pB, pC, pD]
           , euPolygon ink (ssSemiThick ss) [pA, pB, pC, pD]
           , euFillPolygon (rgba 0.72 0.14 0.18 0.13) [q1, q2, q3, q4]
           , euPolygon carmine (ssThick ss * 0.95) [q1, q2, q3, q4]
           , euDashed (rgba 0.45 0.47 0.50 0.50) (ssVeryThin ss * 1.2) [2.5, 2.0] pA pC
           , euDashed (rgba 0.45 0.47 0.50 0.50) (ssVeryThin ss * 1.2) [2.5, 2.0] pB pD
           ]
           ++ map (euPoint 1.3 ink) [pA, pB, pC, pD]
           ++ map (euHollowPoint 1.5 carmine) [q1, q2, q3, q4]
           ++ [ euLabel PosBelowLeft  0.66 ink pA "A"
              , euLabel PosBelowRight 0.66 ink pB "B"
              , euLabel PosAboveRight 0.66 ink pC "C"
              , euLabel PosAboveLeft  0.66 ink pD "D"
              , euCenterLabel 0.64 cobalt (dxShift + 2.2, -0.52) ("\\text{Area ratio} = " ++ rStr)
              ]

      instItems = concat [drawInst (fromIntegral i * 5.3) s | (i, s) <- zip [0 :: Int ..] sols]
      caption = if hasPar
                  then "\\text{Varignon (}\\mathsf{RandomInstance}\\times 2\\text{, } M_1M_2 \\parallel M_3M_4\\text{, QED)}"
                  else "\\text{Varignon (}\\mathsf{RandomInstance}\\times 2\\text{)}"
      items = instItems ++ [euCenterLabel 0.70 ink (4.95, -1.18) caption]
  in renderEuclid (euclidScene fig (-0.45, 10.35, -1.52, 4.15) (C.Viewport 280.0 235.0) items)

figure :: Figure
figure =
  vstackSepM 14.0
    [ hstackSepM 14.0 [malfattiCircles, steinerChain6]
    , hstackSepM 14.0 [simsonConjecture, varignonRandomPanel]
    ]
