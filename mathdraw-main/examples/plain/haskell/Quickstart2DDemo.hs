module Main (main, renderPreview) where

import MathDraw.Plain
import System.Directory (createDirectoryIfMissing)
import System.Exit (exitFailure)

-- | Canvas size in PostScript points (360 bp = 5 in) mapping [-8, 8]^2 linearly.
canvasSize :: Double
canvasSize = 360.0

scalePt :: Double
scalePt = canvasSize / 16.0

toPt :: Pt2 -> Pt2
toPt (x, y) = ((x + 8.0) * scalePt, (y + 8.0) * scalePt)

polylineCmds :: [Pt2] -> [PathCmd]
polylineCmds []       = []
polylineCmds (p : ps) = MoveTo (toPt p) : map (LineTo . toPt) ps

polygonCmds :: [Pt2] -> [PathCmd]
polygonCmds [] = []
polygonCmds ps = polylineCmds ps ++ [ClosePath]

strokePath :: Color -> Double -> [Pt2] -> Path2DItem
strokePath col w pts = Path2DItem (polylineCmds pts) Nothing FillNonZero (Just (strokeSolid col w))

fillPolygon :: Color -> [Pt2] -> Path2DItem
fillPolygon col pts = Path2DItem (polygonCmds pts) (Just col) FillNonZero Nothing

-- | Filled circle marker centered at a math coordinate with radius in pt.
dotMarker :: Color -> Double -> Pt2 -> Path2DItem
dotMarker col radPt (mx, my) =
  let rMath = radPt / scalePt
      n = 24 :: Int
      pts =
        [ let a = 2.0 * pi * fromIntegral i / fromIntegral n
          in (mx + rMath * cos a, my + rMath * sin a)
        | i <- [0 .. n - 1]
        ]
  in fillPolygon col pts

-- | Filled axis-aligned square marker centered at a math coordinate with half-size in pt.
squareMarker :: Color -> Double -> Pt2 -> Path2DItem
squareMarker col halfPt (mx, my) =
  let h = halfPt / scalePt
  in fillPolygon col
       [ (mx - h, my - h), (mx + h, my - h)
       , (mx + h, my + h), (mx - h, my + h)
       ]

-- | Simple bisection root finder on [a, b] where f(a) and f(b) have opposite signs.
bisectRoot :: (Double -> Double) -> Double -> Double -> Double
bisectRoot f = go (50 :: Int)
  where
    go 0 a b = 0.5 * (a + b)
    go k a b =
      let m = 0.5 * (a + b)
      in if f a * f m <= 0.0 then go (k - 1) a m else go (k - 1) m b

-- | Sample an explicit function y = f(x) uniformly on [x0, x1].
sampleFn :: (Double -> Double) -> Double -> Double -> Int -> [Pt2]
sampleFn f x0 x1 n =
  [ let x = x0 + (x1 - x0) * fromIntegral i / fromIntegral n
    in (x, f x)
  | i <- [0 .. n]
  ]

-- | Sample 3 * sin(1 / x) on a positive or negative interval with denser points near 0.
sampleSinInv :: Double -> Double -> Int -> [Pt2]
sampleSinInv x0 x1 n =
  [ let u = fromIntegral i / fromIntegral n
        x = x0 + (x1 - x0) * u
    in (x, 3.0 * sin (1.0 / x))
  | i <- [0 .. n]
  ]

-- | Parallel 45-degree hatch lines inside a bounding box (clipped later by Overlay2DLayer).
hatchLines45 :: Color -> Double -> Double -> (Double, Double) -> (Double, Double) -> Bool -> [Path2DItem]
hatchLines45 col w step (xMin, xMax) (yMin, yMax) bothDirs =
  let posLines =
        [ let c = yMin - xMax + fromIntegral k * step
          in strokePath col w [(xMin, xMin + c), (xMax, xMax + c)]
        | k <- [0 .. ceiling ((yMax - yMin + xMax - xMin) / step) :: Int]
        ]
      negLines =
        [ let c = yMin + xMin + fromIntegral k * step
          in strokePath col w [(xMin, c - xMin), (xMax, c - xMax)]
        | k <- [0 .. ceiling ((yMax - yMin + xMax - xMin) / step) :: Int]
        ]
  in if bothDirs then posLines ++ negLines else posLines

-- | Right-aligned text stamp placed immediately to the left of a math point.
stampLeftOf :: Asset2D -> Double -> Color -> Pt2 -> Double -> StampedAsset2D
stampLeftOf asset hPt col anchor gapPt =
  let (aw, ah) = assetSizePt asset
      wPt = hPt * aw / max 1.0e-3 ah
      (px, py) = toPt anchor
  in StampedAsset2D (px - wPt - gapPt) (py - 0.36 * hPt) wPt hPt asset (Just col)

-- | Centered text stamp placed immediately above a math point.
stampAbove :: Asset2D -> Double -> Color -> Pt2 -> Double -> StampedAsset2D
stampAbove asset hPt col anchor gapPt =
  let (aw, ah) = assetSizePt asset
      wPt = hPt * aw / max 1.0e-3 ah
      (px, py) = toPt anchor
  in StampedAsset2D (px - 0.5 * wPt) (py + gapPt) wPt hPt asset (Just col)

-- | Text stamp placed below-right of a math point.
stampBelowRight :: Asset2D -> Double -> Color -> Pt2 -> Double -> Double -> StampedAsset2D
stampBelowRight asset hPt col anchor dxPt dyPt =
  let (aw, ah) = assetSizePt asset
      wPt = hPt * aw / max 1.0e-3 ah
      (px, py) = toPt anchor
  in StampedAsset2D (px + dxPt) (py - hPt - dyPt) wPt hPt asset (Just col)

buildDemo :: Draw ()
buildDemo = do
  let gridCol   = rgb 0.82 0.82 0.82
      orangeCol = rgb 1.00 0.50 0.00
      cyanCol   = rgb 0.00 0.68 0.94
      greenCol  = rgb 0.00 0.85 0.00
      redCol    = rgb 0.92 0.10 0.10
      blueCol   = rgb 0.12 0.22 0.92
      blueSoft  = withAlpha 0.50 blueCol

      -- 1. Grid [-8, 8]^2 and coordinate axes with arrowheads
      gridItems =
        [ strokePath gridCol 0.45 [(fromIntegral k, -8.0), (fromIntegral k, 8.0)]
        | k <- [-8 .. 8 :: Int]
        ] ++
        [ strokePath gridCol 0.45 [(-8.0, fromIntegral k), (8.0, fromIntegral k)]
        | k <- [-8 .. 8 :: Int]
        ]
      axesItems =
        [ strokePath black 0.65 [(-8.0, 0.0), (7.85, 0.0)]
        , strokePath black 0.65 [(0.0, -8.0), (0.0, 7.85)]
        , fillPolygon black [(8.0, 0.0), (7.68, 0.13), (7.68, -0.13)]
        , fillPolygon black [(0.0, 8.0), (0.13, 7.68), (-0.13, 7.68)]
        ]

      -- 2. Clipped hatch regions (rendered beneath curves)
      expClipPts = (2.0, 0.0) : sampleFn (\x -> x * exp (-x)) 2.0 8.0 160 ++ [(8.0, 0.0)]
      expHatchLayer = Overlay2DLayer
        (Just (polygonCmds expClipPts)) FillEvenOdd 1.0
        (map OverlayPath (hatchLines45 (rgb 0.18 0.18 0.18) 0.42 0.16 (2.0, 8.0) (0.0, 1.0) False))

      sinClipPts = (-6.0, 0.0) : sampleSinInv (-6.0) (-2.0) 160 ++ [(-2.0, 0.0)]
      sinHatchLayer = Overlay2DLayer
        (Just (polygonCmds sinClipPts)) FillEvenOdd 1.0
        (map OverlayPath (hatchLines45 orangeCol 0.42 0.15 (-6.0, -2.0) (-2.0, 0.0) True))

      -- 3. Curves: lines, explicit functions, parametric ellipse
      orangeLine = strokePath orangeCol 0.70 [(-3.0, -5.0), (3.0, 7.0)]
      cyanLine   = strokePath cyanCol   0.70 [(-1.0, 7.9),  (7.6, 0.16)]
      sinNeg     = strokePath black     0.55 (sampleSinInv (-7.0) (-0.018) 750)
      sinPos     = strokePath black     0.55 (sampleSinInv 0.018 7.8 750)
      expCurve   = strokePath greenCol  0.70 (sampleFn (\x -> x * exp (-x)) (-1.5) 7.5 320)
      ellipsePts =
        [ let t = 2.0 * pi * fromIntegral i / 240.0
          in (7.0 * sin t, 4.0 * cos t)
        | i <- [0 .. 240 :: Int]
        ]
      ellipseCurve = strokePath redCol 0.70 ellipsePts

      -- 4. Intersections computed numerically with bisectRoot
      ellipseEq x y = (x / 7.0) * (x / 7.0) + (y / 4.0) * (y / 4.0) - 1.0
      cyanY x   = -0.9 * x + 7.0
      orangeY x =  2.0 * x + 1.0

      xP1 = bisectRoot (\x -> orangeY x - cyanY x) 0.0 4.0
      xP2 = bisectRoot (\x -> ellipseEq x (cyanY x)) 3.0 5.5
      xP3 = bisectRoot (\x -> ellipseEq x (cyanY x)) 6.0 7.0
      xP4 = bisectRoot (\x -> 3.0 * sin (1.0 / x) - cyanY x) 7.0 7.6
      xOr = bisectRoot (\x -> ellipseEq x (orangeY x)) 0.0 2.5
      xBl = bisectRoot (\x -> ellipseEq x (orangeY x)) (-3.0) (-1.0)

      p1 = (xP1, cyanY xP1)
      p2 = (xP2, cyanY xP2)
      p3 = (xP3, cyanY xP3)
      p4 = (xP4, cyanY xP4)
      pOrange = (xOr, orangeY xOr)
      pBlue   = (xBl, orangeY xBl)
      pA1 = (-4.0, 1.65)
      pA2 = (-4.0, 4.00)

      pointItems =
        [ dotMarker redCol   1.4 pA1
        , dotMarker blueCol  1.4 pA2
        , dotMarker black    1.2 p1
        , dotMarker black    1.2 p2
        , dotMarker black    1.2 p3
        , dotMarker black    1.2 p4
        , dotMarker orangeCol 2.4 pOrange
        , squareMarker blueSoft 2.5 pBlue
        ]

  -- 5. Labels (zero-dependency built-in font; use assetFormula FormulaLaTeX for LaTeX math)
  aO  <- assetText (defaultTextSpec { textSizePt = 9.5 }) black "O = (0, 0)"
  aA1 <- assetText (defaultTextSpec { textSizePt = 9.5 }) redCol "A1 = (-4cm, 4em)"
  aA2 <- assetText (defaultTextSpec { textSizePt = 9.5 }) blueCol "A2 = (-4cm, 4cm)"
  aP1 <- assetText (defaultTextSpec { textSizePt = 9.0 }) black "p1"
  aP2 <- assetText (defaultTextSpec { textSizePt = 9.0 }) black "p2"
  aP3 <- assetText (defaultTextSpec { textSizePt = 9.0 }) black "p3"
  aP4 <- assetText (defaultTextSpec { textSizePt = 9.0 }) black "p4"

  let labelStamps =
        [ stampBelowRight aO  9.5 black   (0.0, 0.0) 10.0 6.0
        , stampLeftOf     aA1 9.5 redCol  pA1        5.0
        , stampLeftOf     aA2 9.5 blueCol pA2        5.0
        , stampAbove      aP1 9.0 black   p1         4.0
        , stampAbove      aP2 9.0 black   p2         4.0
        , stampAbove      aP3 9.0 black   p3         4.0
        , stampAbove      aP4 9.0 black   p4         4.0
        ]

      baseLayer = Overlay2DLayer Nothing FillNonZero 1.0 (map OverlayPath (gridItems ++ axesItems))
      topLayer  = Overlay2DLayer Nothing FillNonZero 1.0
        (map OverlayPath ([orangeLine, cyanLine, sinNeg, sinPos, expCurve, ellipseCurve] ++ pointItems) ++ map OverlayStamp labelStamps)

      scene = mconcat
        [ overlayNode baseLayer
        , overlayNode expHatchLayer
        , overlayNode sinHatchLayer
        , overlayNode topLayer
        ]

      vp = Viewport canvasSize canvasSize
      viewSpec = defaultView { viewTuning = Just (defaultTuning { tunPanelBorderWidthPt = 0.0 }) }

  panel <- renderScene viewSpec vp scene
  pdf "review/quickstart_2d_demo.pdf" panel
  shipoutSvg "review/quickstart_2d_demo.svg" panel

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  res <- runMathDrawDefault buildDemo
  case res of
    Right () -> putStrLn "Rendered review/quickstart_2d_demo.pdf and .svg"
    Left err -> do
      putStrLn ("Quickstart2DDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
