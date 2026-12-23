-- Work 02: Explicit module mode with multiple curves, legend, and secondary target.
module QuickPlot2D
  ( figure
  , envelope
  ) where

import MathDraw.Lab

damped :: Double -> Double
damped x = sin (3.0 * x) * exp (-0.35 * x * x)

envPos :: Double -> Double
envPos x = exp (-0.35 * x * x)

envNeg :: Double -> Double
envNeg x = negate (exp (-0.35 * x * x))

figure :: Figure
figure =
  plotWith (strokeOf steelBlue 1.55) (Just "f(x)") damped (-3.5, 3.5)
    |> addCurve (dashedStroke crimsonRed 1.05 [4.0, 2.5]) (Just "+env") envPos (-3.5, 3.5)
    |> addCurve (dashedStroke forestGreen 1.05 [4.0, 2.5]) (Just "-env") envNeg (-3.5, 3.5)
    |> withXRange (-3.5, 3.5)
    |> withYRange (-1.15, 1.15)
    |> withAxes
    |> withGrid
    |> withLegend
    |> withTitle "Damped Oscillation & Envelopes"
    |> withLabels "x" "y"
    |> withViewport 308.0 218.0
    |> render2d

envelope :: Figure
envelope =
  plotWith (strokeOf crimsonRed 1.45) (Just "+env") envPos (-3.5, 3.5)
    |> addCurve (strokeOf forestGreen 1.45) (Just "-env") envNeg (-3.5, 3.5)
    |> withXRange (-3.5, 3.5)
    |> withYRange (-1.15, 1.15)
    |> withAxes
    |> withGrid
    |> withLegend
    |> withTitle "Gaussian Envelope"
    |> withLabels "x" "y"
    |> withViewport 288.0 208.0
    |> render2d
