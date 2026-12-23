-- Work 07: Curve, analytical/Dual tangent line, tangent point, definite integral shading,
-- zero-width interval safety, and 3-stage LaTeX math annotations.
module TangentIntegral
  ( figure
  ) where

import qualified MathDraw.Core.Dual as D
import MathDraw.Lab

fDual :: D.Dual -> D.Dual
fDual x = D.constD 0.65 * sin (D.constD 1.2 * x) + D.constD 0.18 * x * x + D.constD 0.55

fVal :: Double -> Double
fVal x = D.dualVal (fDual (D.Dual x 0.0))

-- First-order derivative via MathDraw.Core.Dual at x0.
x0 :: Double
x0 = 1.4

y0 :: Double
y0 = D.dualVal (fDual (D.Dual x0 1.0))

slope0 :: Double
slope0 = D.dualDeriv (fDual (D.Dual x0 1.0))

tangentLine :: Double -> Double
tangentLine x = y0 + slope0 * (x - x0)

figure :: Figure
figure =
  plotWith (strokeOf steelBlue 1.6) (Just "f(x)") fVal (-1.2, 3.6)
    |> addCurve (dashedStroke crimsonRed 1.25 [4.5, 2.5]) (Just "Tangent at x0") tangentLine (0.1, 2.9)
    |> addShadedIntegral (rgba 0.16 0.42 0.68 0.22) fVal (0.3, 2.5)
    |> addShadedIntegral (rgba 0.76 0.18 0.22 0.22) fVal (1.0, 1.0) -- zero-width: empty fill, no error
    |> addPointMarker crimsonRed 3.2 (x0, y0)
    |> addMathLabel (x0, y0) crimsonRed True "$T(x_0)$"
    |> addMathLabel (1.15, 0.42) steelBlue False "$\\int_a^b f(x)\\,dx$"
    |> addMathLabel (3.05, fVal 3.05) inkBlack True "$y = f(x)$"
    |> withXRange (-1.2, 3.6)
    |> withYRange (-0.25, 3.25)
    |> withAxes
    |> withGrid
    |> withLegend
    |> withTitle "Tangent Line & Definite Integral"
    |> withLabels "x" "y"
    |> withViewport 340.0 235.0
    |> render2d
