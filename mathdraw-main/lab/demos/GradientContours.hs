-- Work 11: Scalar Contours, Gradient Field, and Colorbar
-- Demonstrates marching-squares contours, finite-difference gradients, and level-matched colorbar.
import MathDraw.Lab

potential :: Double -> Double -> Double
potential x y = sin (1.15 * x) * cos (1.15 * y) + 0.14 * (x * x - y * y)

gradPotential :: Double -> Double -> (Double, Double)
gradPotential = finiteDiffGrad 1.0e-5 potential

figure :: Figure
figure =
  let bnds = ((-2.4, 2.4), (-2.4, 2.4))
      levels = [-1.4, -1.05, -0.7, -0.35, 0.0, 0.35, 0.7, 1.05, 1.4]
      segs = marchingSquares bnds (56, 56) levels potential
      arrows = sampleVectorGrid bnds (13, 13) 0.22 gradPotential
      critPts = [((0.0, 0.0), inkBlack, 2.6)]
  in fieldPlot2d bnds
       |> withContours (-1.4, 1.4) segs
       |> withFieldArrows (rgb 0.34 0.38 0.44) arrows
       |> withFieldPoints critPts
       |> withColorbar "f(x,y)"
       |> withFieldTitle "Contours & Gradient of f(x,y)"
       |> withFieldLabels "x" "y"
       |> withFieldViewport 380 280
       |> renderField2d
