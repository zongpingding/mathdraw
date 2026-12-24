-- Publication Theme Showcase:
--   Compares themeTextbook, themeMonograph, and themeScientific side by side
--   using composable PlotChrome and direct inline LaTeX curve labels.
module ThemeShowcase
  ( figure
  , dampedTextbook
  , dampedMonograph
  , dampedScientific
  , rationalTextbook
  ) where

import MathDraw.Lab

damped :: Double -> Double
damped x = sin (3.0 * x) * exp (-0.35 * x * x)

envPos :: Double -> Double
envPos x = exp (-0.35 * x * x)

envNeg :: Double -> Double
envNeg x = negate (exp (-0.35 * x * x))

ratFn :: Double -> Double
ratFn x = 1.0 / (x * x - 4.0)

-- 1. TeX / tkz-fn textbook style (open origin axes, stealth arrows, direct LaTeX labels)
dampedTextbook :: Figure
dampedTextbook =
  let fig = ptFigure themeTextbook
      ss  = ftStrokeScale fig
  in plot damped (-3.5, 3.5)
       |> addCurve (dashedStroke (figureAccent fig 1) (ssSemiThick ss) [3.0, 2.0]) Nothing envPos (-3.5, 3.5)
       |> addCurve (dashedStroke (figureAccent fig 2) (ssSemiThick ss) [3.0, 2.0]) Nothing envNeg (-3.5, 3.5)
       |> withPlotTheme themeTextbook
       |> withXRange (-3.5, 3.5)
       |> withYRange (-1.15, 1.15)
       |> withXTicks [-3, -2, -1, 1, 2, 3]
       |> withYTicks [-1, -0.5, 0.5, 1]
       |> labelAt (-3.48, 0.90) (0, 0) (Just (figureAccent fig 0)) "f(x) = e^{-0.35x^2}\\sin 3x"
       |> labelAt (1.20, 0.72)  (4, 4) (Just (figureAccent fig 1)) "+e^{-0.35x^2}"
       |> labelAt (1.20, -0.78) (4, -10) (Just (figureAccent fig 2)) "-e^{-0.35x^2}"
       |> withViewport 280.0 205.0
       |> render2d

-- 2. Print-first monochrome scholarly monograph style (automatic ink + dash hierarchy)
dampedMonograph :: Figure
dampedMonograph =
  plot damped (-3.5, 3.5)
    |> addCurveAuto Nothing envPos (-3.5, 3.5)
    |> addCurveAuto Nothing envNeg (-3.5, 3.5)
    |> withPlotTheme themeMonograph
    |> withXRange (-3.5, 3.5)
    |> withYRange (-1.15, 1.15)
    |> withXTicks [-3, -2, -1, 1, 2, 3]
    |> withYTicks [-1, -0.5, 0.5, 1]
    |> labelAt (-3.48, 0.90) (0, 0) Nothing "f(x) = e^{-0.35x^2}\\sin 3x"
    |> labelAt (1.20, 0.72)  (4, 4) Nothing "+e^{-0.35x^2}"
    |> labelAt (1.20, -0.78) (4, -10) Nothing "-e^{-0.35x^2}"
    |> withViewport 280.0 205.0
    |> render2d

-- 3. Classic scientific / data-analysis style (boxed frame, sans-serif, grid, legend)
dampedScientific :: Figure
dampedScientific =
  plotWith (strokeOf steelBlue 1.45) (Just "f(x)") damped (-3.5, 3.5)
    |> addCurve (dashedStroke crimsonRed 1.05 [4.0, 2.5]) (Just "+env") envPos (-3.5, 3.5)
    |> addCurve (dashedStroke forestGreen 1.05 [4.0, 2.5]) (Just "-env") envNeg (-3.5, 3.5)
    |> withPlotTheme themeScientific
    |> withXRange (-3.5, 3.5)
    |> withYRange (-1.15, 1.15)
    |> withAxes
    |> withGrid
    |> withLegend
    |> withTitle "Scientific (Boxed + Grid)"
    |> withLabels "x" "y"
    |> withViewport 280.0 205.0
    |> render2d

-- 4. Rational function with poles: themeTextbook + composable gridMajor chrome
rationalTextbook :: Figure
rationalTextbook =
  let fig = ptFigure themeTextbook
  in plot ratFn (-4.5, 4.5)
       |> withDiscontinuities [-2.0, 2.0]
       |> withAsymptotes [-2.0, 2.0]
       |> withPlotTheme themeTextbook
       |> withChrome gridMajor
       |> withXRange (-4.5, 4.5)
       |> withYRange (-3.5, 3.5)
       |> withXTicks [-4, -3, -2, -1, 1, 2, 3, 4]
       |> withYTicks [-3, -2, -1, 1, 2, 3]
       |> labelAt (-4.3, 2.15) (0, 0)   (Just (figureAccent fig 0)) "y = \\dfrac{1}{x^2 - 4}"
       |> labelAt (-2.0, -3.1) (-36, 0) (Just (fpAsymptote (ftPalette fig))) "x = -2"
       |> labelAt (2.0, -3.1)  (5, 0)   (Just (fpAsymptote (ftPalette fig))) "x = 2"
       |> withViewport 280.0 205.0
       |> render2d

figure :: Figure
figure =
  vstackSepM 14.0
    [ hstackSepM 16.0 [dampedTextbook, dampedMonograph]
    , hstackSepM 16.0 [dampedScientific, rationalTextbook]
    ]
