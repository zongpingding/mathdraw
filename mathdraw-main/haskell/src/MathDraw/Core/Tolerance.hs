module MathDraw.Core.Tolerance where

strokeMiterDefault :: Double
strokeMiterDefault = 4

-- World lengths and shared RPC defaults.
arcLengthMin, cutPlaneDefault, sweepClosureDefault, hlrPierceDefault :: Double
arcLengthMin = 1.0e-12
cutPlaneDefault = 1.0e-8
sweepClosureDefault = 1.0e-4
hlrPierceDefault = 1.0e-4

-- Direction and camera basis thresholds (shared with Rust).
directionLengthMin, parallelDotEps, safeUpCosMax :: Double
directionLengthMin = 1.0e-12
parallelDotEps = 1.0e-9
safeUpCosMax = 0.995

-- The EDSL supplies its own solver options independently of SsiSpec.
ssiTolDefault :: Double
ssiTolDefault = 1.0e-10

-- Camera auto-framing numerical floors.
fitInkSpanMinPt, fitViewportMinPt, fitOrthoHalfHeightMin :: Double
fitInkSpanMinPt = 1.0e-6
fitViewportMinPt = 1.0e-9
fitOrthoHalfHeightMin = 1.0e-3
