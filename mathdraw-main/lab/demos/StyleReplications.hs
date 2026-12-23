-- Style Replications: Textbook vs Paper (B&W print-ready) variants on Works 01 and 07
-- Same mathematical input; varies line widths, color/grayscale, grid, fill, and physical size.
import MathDraw.Core.Dual (Dual (..))
import qualified MathDraw.Core as C
import MathDraw.Lab

withAlpha :: Double -> C.Color -> C.Color
withAlpha a (C.Color r g b _) = C.Color r g b a

-- Work 01 math input: Gaussian family
gauss :: Double -> Double -> Double
gauss sigma x = exp (-(x * x) / (2.0 * sigma * sigma))

gauss01Textbook :: Figure
gauss01Textbook =
  plotWith (strokeOf steelBlue 1.65) (Just "sigma = 0.5") (gauss 0.5) (-3.5, 3.5)
    |> addCurve (strokeOf crimsonRed 1.65) (Just "sigma = 1.0") (gauss 1.0) (-3.5, 3.5)
    |> addCurve (strokeOf forestGreen 1.65) (Just "sigma = 2.0") (gauss 2.0) (-3.5, 3.5)
    |> withYRange (-0.05, 1.15)
    |> withAxes
    |> withGrid
    |> withLegend
    |> withTitle "Work 01 (Textbook): Gaussian Family"
    |> withLabels "x" "y"
    |> withViewport 300 205
    |> render2d

gauss01Paper :: Figure
gauss01Paper =
  plotWith (strokeOf inkBlack 1.05) (Just "sigma = 0.5") (gauss 0.5) (-3.5, 3.5)
    |> addCurve (dashedStroke (rgb 0.22 0.22 0.22) 1.05 [4.0, 2.2]) (Just "sigma = 1.0") (gauss 1.0) (-3.5, 3.5)
    |> addCurve (dashedStroke (rgb 0.45 0.45 0.45) 1.05 [1.5, 1.8]) (Just "sigma = 2.0") (gauss 2.0) (-3.5, 3.5)
    |> withYRange (-0.05, 1.15)
    |> withAxes
    |> withLegend
    |> withTitle "Work 01 (Paper B&W): Gaussian Family"
    |> withLabels "x" "y"
    |> withViewport 255 175
    |> render2d

-- Work 07 math input: f(x) = 0.4 x^2 + 0.5 sin(x) + 0.6, tangent at x0 = 1.0, integral [0.2, 1.8]
f07 :: Floating a => a -> a
f07 x = 0.4 * x * x + 0.5 * sin x + 0.6

tangent07 :: Double -> Double
tangent07 x =
  let (y0, dy0) = (let Dual y d = f07 (Dual 1.0 1.0) in (y, d))
  in y0 + dy0 * (x - 1.0)

work07Textbook :: Figure
work07Textbook =
  let (y0, _) = (let Dual y d = f07 (Dual 1.0 1.0) in (y, d))
  in plotWith (strokeOf steelBlue 1.65) (Just "f(x)") f07 (-0.5, 2.5)
       |> addShadedIntegral (withAlpha 0.26 steelBlue) f07 (0.2, 1.8)
       |> addCurve (dashedStroke crimsonRed 1.35 [4.0, 2.5]) (Just "Tangent at x=1") tangent07 (0.0, 2.1)
       |> addPointMarker crimsonRed 3.2 (1.0, y0)
       |> addMathLabel (1.0, y0) crimsonRed True "$P(1, f(1))$"
       |> withYRange (0.0, 3.6)
       |> withAxes
       |> withGrid
       |> withLegend
       |> withTitle "Work 07 (Textbook): Tangent & Integral"
       |> withLabels "x" "y"
       |> withViewport 300 205
       |> render2d

-- Paper B&W variant: shading disabled (no fill), crisp monochrome dash hierarchy, compact size.
work07Paper :: Figure
work07Paper =
  let (y0, _) = (let Dual y d = f07 (Dual 1.0 1.0) in (y, d))
  in plotWith (strokeOf inkBlack 1.05) (Just "f(x)") f07 (-0.5, 2.5)
       |> addCurve (dashedStroke (rgb 0.25 0.25 0.25) 0.95 [3.5, 2.0]) (Just "Tangent at x=1") tangent07 (0.0, 2.1)
       |> addPointMarker inkBlack 2.6 (1.0, y0)
       |> addMathLabel (1.0, y0) inkBlack True "$P(1, f(1))$"
       |> withYRange (0.0, 3.6)
       |> withAxes
       |> withLegend
       |> withTitle "Work 07 (Paper B&W, No Fill)"
       |> withLabels "x" "y"
       |> withViewport 255 175
       |> render2d

figure :: Figure
figure = vstackM
  [ hstackM [gauss01Textbook, gauss01Paper]
  , hstackM [work07Textbook, work07Paper]
  ]
