module MathDraw.Core.Tolerance where

-- World lengths and shared RPC defaults.
arcLengthMin, cutPlaneDefault, cutWeldDefault, sweepClosureDefault, hlrPierceDefault :: Double
arcLengthMin = 1.0e-12
cutPlaneDefault = 1.0e-8
cutWeldDefault = 1.0e-5
sweepClosureDefault = 1.0e-4
hlrPierceDefault = 1.0e-4

-- Direction and rotation normalization.
directionLengthMin, parallelDotEps, quaternionNormMin, tangentChangeMin :: Double
directionLengthMin = 1.0e-12
parallelDotEps = 1.0e-9
quaternionNormMin = 1.0e-12
tangentChangeMin = 1.0e-8

-- Finite differences in the surface parameter domain.
surfaceStep :: Double
surfaceStep = 1.0e-5

-- The EDSL supplies its own solver options independently of SsiSpec.
ssiResidualDefault :: Double
ssiResidualDefault = 1.0e-9

ssiTolDefault :: Double
ssiTolDefault = 1.0e-10

labelHeightMinPt :: Double
labelHeightMinPt = 1.0e-6

-- Camera auto-framing numerical floors.
fitInkSpanMinPt, fitViewportMinPt, fitOrthoHalfHeightMin :: Double
fitInkSpanMinPt = 1.0e-6
fitViewportMinPt = 1.0e-9
fitOrthoHalfHeightMin = 1.0e-4
