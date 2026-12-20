-- Work 08: Taylor polynomial family for sin(x) around x0 = 0 using known analytical coefficients,
-- plus an error subplot |sin(x) - T_n(x)| and expansion point marker.
module TaylorFamily
  ( figure
  ) where

import MathDraw.Lab

-- Known analytical Taylor polynomials of sin(x) at x0 = 0 (orders 1, 3, 5, 7).
taylor1 :: Double -> Double
taylor1 x = x

taylor3 :: Double -> Double
taylor3 x = x - (x ** 3) / 6.0

taylor5 :: Double -> Double
taylor5 x = taylor3 x + (x ** 5) / 120.0

taylor7 :: Double -> Double
taylor7 x = taylor5 x - (x ** 7) / 5040.0

errOf :: (Double -> Double) -> Double -> Double
errOf approx x = abs (sin x - approx x)

mainPanel :: Figure
mainPanel =
  plotWith (strokeOf inkBlack 1.7) (Just "sin(x)") sin (-4.5, 4.5)
    |> addCurve (dashedStroke slateGray 1.0 [3.0, 2.5]) (Just "T1(x)") taylor1 (-4.5, 4.5)
    |> addCurve (strokeOf warmAmber 1.2) (Just "T3(x)") taylor3 (-4.5, 4.5)
    |> addCurve (strokeOf forestGreen 1.25) (Just "T5(x)") taylor5 (-4.5, 4.5)
    |> addCurve (strokeOf steelBlue 1.35) (Just "T7(x)") taylor7 (-4.5, 4.5)
    |> addPointMarker crimsonRed 3.0 (0.0, 0.0)
    |> addMathLabel (0.0, 0.0) crimsonRed True "$x_0 = 0$"
    |> withXRange (-4.5, 4.5)
    |> withYRange (-2.2, 2.2)
    |> withAxes
    |> withGrid
    |> withLegend
    |> withTitle "Taylor Approximations of sin(x) at x0 = 0"
    |> withLabels "x" "y"
    |> withViewport 380.0 215.0
    |> render2d

errorPanel :: Figure
errorPanel =
  plotWith (dashedStroke slateGray 1.0 [3.0, 2.5]) (Just "|sin - T1|") (errOf taylor1) (-3.8, 3.8)
    |> addCurve (strokeOf warmAmber 1.2) (Just "|sin - T3|") (errOf taylor3) (-3.8, 3.8)
    |> addCurve (strokeOf forestGreen 1.25) (Just "|sin - T5|") (errOf taylor5) (-3.8, 3.8)
    |> addCurve (strokeOf steelBlue 1.35) (Just "|sin - T7|") (errOf taylor7) (-3.8, 3.8)
    |> withXRange (-3.8, 3.8)
    |> withYRange (-0.05, 1.55)
    |> withAxes
    |> withGrid
    |> withLegend
    |> withTitle "Absolute Remainder |sin(x) - Tn(x)|"
    |> withLabels "x" "|R_n|"
    |> withViewport 380.0 160.0
    |> render2d

figure :: Figure
figure = vstackSepM 10.0 [mainPanel, errorPanel]
