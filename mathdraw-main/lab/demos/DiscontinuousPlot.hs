-- Work 03: Rational functions with explicit poles and grid/vstack composition.
import MathDraw.Lab

rationalTwoPoles :: Figure
rationalTwoPoles =
  let f x = 1.0 / (x * x - 4.0)
  in plotWith (strokeOf steelBlue 1.35) Nothing f (-4.5, 4.5)
       |> withDiscontinuities [-2.0, 2.0]
       |> withAsymptotes [-2.0, 2.0]
       |> withXRange (-4.5, 4.5)
       |> withYRange (-3.5, 3.5)
       |> withAxes
       |> withGrid
       |> withTitle "1 / (x^2 - 4)"
       |> withViewport 205.0 164.0
       |> render2d

rationalSinglePole :: Figure
rationalSinglePole =
  let f x = (x + 0.5) / (x - 1.0)
  in plotWith (strokeOf forestGreen 1.35) Nothing f (-3.0, 5.0)
       |> withDiscontinuities [1.0]
       |> withAsymptotes [1.0]
       |> withXRange (-3.0, 5.0)
       |> withYRange (-5.0, 7.0)
       |> withAxes
       |> withGrid
       |> withTitle "(x + 0.5) / (x - 1)"
       |> withViewport 205.0 164.0
       |> render2d

rationalUnsampledPole :: Figure
rationalUnsampledPole =
  let f x = x / (x * x - 9.0)
  in plotWith (strokeOf warmAmber 1.35) Nothing f (-5.2, 5.2)
       |> withDiscontinuities [-3.0, 3.0]
       |> withAsymptotes [-3.0, 3.0]
       |> withXRange (-5.2, 5.2)
       |> withYRange (-3.5, 3.5)
       |> withAxes
       |> withGrid
       |> withTitle "x / (x^2 - 9) [off-grid poles]"
       |> withViewport 420.0 164.0
       |> render2d

figure :: Figure
figure =
  vstackSepM 12.0
    [ gridSepM 2 10.0 10.0 [rationalTwoPoles, rationalSinglePole]
    , rationalUnsampledPole
    ]
