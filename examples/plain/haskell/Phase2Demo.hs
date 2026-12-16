module Main (main, renderPreview) where

import Data.Maybe (fromMaybe)
import MathDraw.Plain
import System.Directory (createDirectoryIfMissing)
import System.Environment (getArgs, lookupEnv)
import System.Exit (exitFailure)
import System.FilePath (takeDirectory)

cobalt :: Color
cobalt = rgb 0.16 0.36 0.72

coral :: Color
coral = rgb 0.88 0.34 0.28

crimson :: Color
crimson = rgb 0.80 0.10 0.22

sceneLighting :: LightingSpec
sceneLighting = LightingSpec (1.0, 1.0, 2.0) 0.35 0.65

circle2d :: Double -> Int -> Profile2D
circle2d r n =
  ClosedProfile
    [ let a = 2.0 * pi * fromIntegral i / fromIntegral n
      in (r * cos a, r * sin a)
    | i <- [0 .. n - 1]
    ]

arc2d :: Double -> Double -> Double -> Int -> Profile2D
arc2d r a0 a1 n =
  OpenProfile
    [ let a = a0 + (a1 - a0) * fromIntegral i / fromIntegral n
      in (r * cos a, r * sin a)
    | i <- [0 .. n]
    ]

mkMaterial :: Color -> Double -> MaterialSpec
mkMaterial col spec =
  defaultMaterial { matCreaseAngleDeg = 30.0 }
    |> withBaseColor col
    |> withSpecular spec
    |> withShading Gouraud

buildVivianiPanel :: Draw Box2D
buildVivianiPanel = do
  let ssiSpec = defaultSsi
        { ssiGridRes        = 28
        , ssiMaxNewtonIters = 32
        , ssiTol            = 1.0e-9
        , ssiMaxTraceSteps  = 2048
        }
  ssiRes <- intersectSurfaces
    ssiSpec
    (ImplicitEq "x^2 + y^2 + z^2 == 4")
    (ImplicitEq "(x - 1)^2 + y^2 == 1")
  let branches = ssiBranches ssiRes
  if null branches
    then drawError (DrawError "EMPTY_SSI" "Viviani intersection returned no branches")
    else pure ()

  sph <- meshSphere (defaultSphere { sphUSegs = 64, sphVSegs = 32 })
  cyl <- meshCylinder
    (defaultCylinder
      { cylCenter = (1.0, 0.0, 0.0)
      , cylZMin   = -2.4
      , cylZMax   = 2.4
      , cylUSegs  = 64
      , cylVSegs  = 16
      })

  let sphMat = mkMaterial (withAlpha 0.42 cobalt) 0.25
      sphSil = silSolid (strokeSolid (rgba 0.14 0.28 0.52 0.85) 0.75)

      cylMat = mkMaterial (rgba 0.90 0.52 0.22 0.45) 0.20
      cylSil = silSolid (strokeSolid (rgba 0.55 0.28 0.10 0.80) 0.65)

      visStroke = strokeSolid crimson 1.6
      hidStroke = Just (strokeDashed (withAlpha 0.75 crimson) 1.0 1.15 1.15)
      ssiCurves = mconcat [curveNode br visStroke hidStroke | br <- branches]

      cam = CameraSpec (6.8, -6.2, 3.8) (0.2, 0.0, 0.0) 34.0 Nothing Nothing Nothing
      view = defaultView |> withCamera cam |> withLighting sceneLighting
      scene = meshNode sph sphMat sphSil <> meshNode cyl cylMat cylSil <> ssiCurves

  renderScene view (Viewport 250.0 230.0) scene

buildSweepPanel :: Draw Box2D
buildSweepPanel = do
  let freq  = 1.65 * pi :: Double
      pitch = 1.65 :: Double
      pipeSpine = sampleCurve
        (\u ->
          let a = constD freq * u
          in (constD (-1.10) + constD 0.80 * sin a, constD 0.90 * cos a, constD pitch * u)
        )
        (-1.0, 1.0)
        72
      ribbonSpine = sampleCurve
        (\u ->
          let a = constD (1.15 * pi) * u
          in (constD 1.30 + constD 0.52 * cos a, constD 0.62 * sin a, constD 1.85 * u)
        )
        (-1.0, 1.0)
        72

  pipe   <- meshSweep defaultSweep (circle2d 0.24 28) pipeSpine
  ribbon <- meshSweep (defaultSweep { sweepCap = False }) (arc2d 0.32 (-pi * 0.42) (pi * 0.42) 12) ribbonSpine

  let pipeMat = mkMaterial (rgba 0.22 0.56 0.78 1.0) 0.32
      pipeSil = silSolid (strokeSolid (rgb 0.10 0.22 0.34) 0.75)

      ribbonMat = mkMaterial (withAlpha 0.82 coral) 0.22
      ribbonSil = silSolid (strokeSolid (rgb 0.45 0.16 0.14) 0.65)

      cam = CameraSpec (5.7, -5.7, 3.0) (0.0, 0.0, 0.0) 34.0 Nothing Nothing Nothing
      view = defaultView |> withCamera cam |> withLighting sceneLighting
      scene = meshNode pipe pipeMat pipeSil <> meshNode ribbon ribbonMat ribbonSil

  renderScene view (Viewport 250.0 230.0) scene

buildPhase2Demo :: FilePath -> Draw ()
buildPhase2Demo outPdf = do
  leftPanel  <- buildVivianiPanel
  rightPanel <- buildSweepPanel
  shipoutPdf outPdf Nothing (hcatSep 14.0 [leftPanel, rightPanel])

-- Zero-argument entry point for ghcid hot-reload: ghcid --test=renderPreview
renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  res <- runMathDrawDefault (buildPhase2Demo "review/phase2_demo.pdf")
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () -> putStrLn "Rendered review/phase2_demo.pdf via mathdraw-daemon"

main :: IO ()
main = do
  args <- getArgs
  defaultSocket <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  let (sockPath, outPdf) = case args of
        [s, o] -> (s, o)
        [o]    -> (defaultSocket, o)
        _      -> (defaultSocket, "review/phase2_demo.pdf")
      outDir = takeDirectory outPdf
  if null outDir then pure () else createDirectoryIfMissing True outDir
  res <- runMathDraw sockPath (buildPhase2Demo outPdf)
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () ->
      putStrLn ("Generated Phase 2 EDSL PDF via mathdraw-daemon: " ++ outPdf)
