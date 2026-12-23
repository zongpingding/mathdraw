module Main (main, renderPreview) where

import Control.Monad (void)
import Data.Maybe (fromMaybe)
import MathDraw.Core
import MathDraw.Core.Dual (Dual, constD, evalWithDeriv)
import System.Directory (createDirectoryIfMissing)
import System.Environment (getArgs, lookupEnv)
import System.Exit (exitFailure)
import System.FilePath (takeDirectory)

idMat4 :: Mat4
idMat4 =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , 0.0, 0.0, 0.0, 1.0
  ]

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

withAlpha :: Double -> Color -> Color
withAlpha a (Color r g b _) = Color r g b a

cobalt :: Color
cobalt = rgb 0.16 0.36 0.72

coral :: Color
coral = rgb 0.88 0.34 0.28

crimson :: Color
crimson = rgb 0.80 0.10 0.22

defaultLighting :: LightingSpec
defaultLighting = LightingSpec (1.0, 1.0, 2.0) 0.35 0.65

defaultRender :: RenderSpec
defaultRender = RenderSpec HiddenLine OpaqueOnly Nothing Nothing

sampleCurve :: (Dual -> (Dual, Dual, Dual)) -> (Double, Double) -> Int -> Curve3D
sampleCurve f (t0, t1) n =
  let samples =
        [ evalWithDeriv f (t0 + (t1 - t0) * fromIntegral i / fromIntegral n)
        | i <- [0 .. n]
        ]
  in Curve3D (map fst samples) (map snd samples)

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
mkMaterial col spec = MaterialSpec
  { matBaseColor      = col
  , matBackColor      = Nothing
  , matSpecular       = spec
  , matShininess      = 24.0
  , matCreaseAngleDeg = 30.0
  , matCelBands       = Nothing
  , matMeshEdge       = Nothing
  , matTransparency   = PerSheetGroup
  , matShading        = Gouraud
  }

buildVivianiPanel :: Draw Box2D
buildVivianiPanel = do
  let ssiSpec = SsiSpec ((-2.5, -2.5, -2.5), (2.5, 2.5, 2.5)) 28 Nothing 32 1.0e-9 2048 False
  ssiRes <- intersectSurfaces
    ssiSpec
    (ImplicitEq "x^2 + y^2 + z^2 == 4")
    (ImplicitEq "(x - 1)^2 + y^2 == 1")
  let branches = ssiBranches ssiRes
  if null branches
    then drawError (DrawError "EMPTY_SSI" "Viviani intersection returned no branches")
    else pure ()

  sph <- meshSphere (SphereSpec (0.0, 0.0, 0.0) 2.0 64 32)
  cyl <- meshCylinder (CylinderSpec (1.0, 0.0, 0.0) 1.0 (-2.4) 2.4 64 16 True)

  let sphMat = mkMaterial (withAlpha 0.42 cobalt) 0.25
      sphSil = SilhouetteSpec (Just (StrokeStyle (Color 0.14 0.28 0.52 0.85) 0.75 [] JoinRound CapRound 4)) Nothing

      cylMat = mkMaterial (Color 0.90 0.52 0.22 0.45) 0.20
      cylSil = SilhouetteSpec (Just (StrokeStyle (Color 0.55 0.28 0.10 0.80) 0.65 [] JoinRound CapRound 4)) Nothing

      visStroke = StrokeStyle crimson 1.6 [] JoinRound CapRound 4
      hidStroke = Just (StrokeStyle (withAlpha 0.75 crimson) 1.0 [1.15, 1.15] JoinRound CapRound 4)
      ssiCurves = [CurveNode br visStroke hidStroke False Nothing [] | br <- branches]

      cam = CameraSpec (6.8, -6.2, 3.8) (0.2, 0.0, 0.0) 34.0 Nothing Nothing Nothing
      view = ViewSpec cam defaultLighting defaultRender Nothing
      scene = mempty
        { sceneMeshes =
            [ MeshNode sph idMat4 sphMat sphSil
            , MeshNode cyl idMat4 cylMat cylSil
            ]
        , sceneCurves = ssiCurves
        }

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

  pipe   <- meshSweep (SweepSpec True Nothing 1.0e-4) (circle2d 0.24 28) pipeSpine
  ribbon <- meshSweep (SweepSpec False Nothing 1.0e-4) (arc2d 0.32 (-pi * 0.42) (pi * 0.42) 12) ribbonSpine

  let pipeMat = mkMaterial (Color 0.22 0.56 0.78 1.0) 0.32
      pipeSil = SilhouetteSpec (Just (StrokeStyle (rgb 0.10 0.22 0.34) 0.75 [] JoinRound CapRound 4)) Nothing

      ribbonMat = mkMaterial (withAlpha 0.82 coral) 0.22
      ribbonSil = SilhouetteSpec (Just (StrokeStyle (rgb 0.45 0.16 0.14) 0.65 [] JoinRound CapRound 4)) Nothing

      cam = CameraSpec (5.7, -5.7, 3.0) (0.0, 0.0, 0.0) 34.0 Nothing Nothing Nothing
      view = ViewSpec cam defaultLighting defaultRender Nothing
      scene = mempty
        { sceneMeshes =
            [ MeshNode pipe   idMat4 pipeMat   pipeSil
            , MeshNode ribbon idMat4 ribbonMat ribbonSil
            ]
        }

  renderScene view (Viewport 250.0 230.0) scene

buildPhase2Demo :: FilePath -> Draw ()
buildPhase2Demo outPdf = do
  leftPanel  <- buildVivianiPanel
  rightPanel <- buildSweepPanel
  void (shipoutPdf outPdf (PdfSpec PdfOutlines Nothing) (hcat [leftPanel, strutX 14.0, rightPanel]))

-- Zero-argument entry point for ghcid hot-reload: ghcid --test=renderPreview
renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  res <- runMathDraw sock (buildPhase2Demo "review/phase2_demo.pdf")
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
