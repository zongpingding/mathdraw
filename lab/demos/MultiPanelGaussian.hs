-- Work 01: Parameterized Gaussian family in script mode (no module header, no main).
import qualified MathDraw.Core as C
import MathDraw.Lab

gaussian :: Double -> Figure
gaussian sigma
  | sigma <= 0.0 = labError "INVALID_SIGMA" "sigma must be strictly positive"
  | otherwise =
      let f x = exp (-(x * x) / (2.0 * sigma * sigma))
          lbl = "sigma = " ++ show sigma
      in plotWith (strokeOf steelBlue 1.45) Nothing f (-3.0, 3.0)
           |> withXRange (-3.0, 3.0)
           |> withYRange (-0.05, 1.15)
           |> withAxes
           |> withGrid
           |> withTitle lbl
           |> withLabels "x" "f(x)"
           |> withViewport 180.0 173.0
           |> render2d

figure :: Figure
figure = hstackSepM 11.0 [gaussian 0.5, gaussian 1.0, gaussian 2.0]

-- Negative error target for smoke-test verification.
invalidSigma :: Figure
invalidSigma = gaussian (-0.5)
