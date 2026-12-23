-- Work 10: Planar Phase Portrait (linear damped oscillator & pure rotation)
-- Demonstrates normalized arrows, bidirectional RK4 streamlines, and equilibrium stops.
import MathDraw.Lab

dampedField :: Double -> Double -> (Double, Double)
dampedField x y = (y, -x - 0.35 * y)

rotationField :: Double -> Double -> (Double, Double)
rotationField x y = (-y, x)

dampedPanel :: Figure
dampedPanel =
  let bnds = ((-2.6, 2.6), (-2.6, 2.6))
      spec = (defaultIntegrateSpec bnds) { intStep = 0.035, intMaxSteps = 320 }
      seeds = [(-2.0, 1.8), (2.0, -1.8), (-2.0, -1.6), (2.0, 1.6), (0.0, 2.1), (0.0, -2.1)]
      streams = map (integrateStreamline spec dampedField) seeds
      arrows = sampleVectorGrid bnds (13, 13) 0.24 dampedField
  in fieldPlot2d bnds
       |> withFieldArrows (rgb 0.62 0.68 0.74) arrows
       |> withStreamlines (strokeOf steelBlue 1.15) streams
       |> withFieldPoints [((0.0, 0.0), crimsonRed, 2.8)]
       |> withFieldTitle "Damped Focus: x' = y, y' = -x - 0.35y"
       |> withFieldLabels "x" "y"
       |> withFieldViewport 280 240
       |> renderField2d

rotationPanel :: Figure
rotationPanel =
  let bnds = ((-2.6, 2.6), (-2.6, 2.6))
      spec = (defaultIntegrateSpec bnds) { intStep = 0.03, intMaxSteps = 240 }
      seeds = [(0.6, 0.0), (1.2, 0.0), (1.8, 0.0), (2.3, 0.0)]
      streams = map (integrateStreamline spec rotationField) seeds
      arrows = sampleVectorGrid bnds (13, 13) 0.24 rotationField
  in fieldPlot2d bnds
       |> withFieldArrows (rgb 0.62 0.68 0.74) arrows
       |> withStreamlines (strokeOf forestGreen 1.15) streams
       |> withFieldPoints [((0.0, 0.0), crimsonRed, 2.8)]
       |> withFieldTitle "Pure Rotation: x' = -y, y' = x"
       |> withFieldLabels "x" "y"
       |> withFieldViewport 280 240
       |> renderField2d

figure :: Figure
figure = hstackM [dampedPanel, rotationPanel]
