-- Experiment B: Compares Candidate A (StyleRecord with <>) vs Candidate B (StyleFunc with >>>)
-- on algebraic laws and on Works 01, 04, and 07 for identical resolved output.
module Main (main) where

import qualified MathDraw.Core as C
import qualified MathDraw.Core.Dual as D
import MathDraw.Lab hiding (dashed, fill, noFill, noStroke, opacity, solidLine, stroke, strokeWidth)
import qualified MathDraw.Lab.Style as S
import MathDraw.Lab.Runner (daemonSocketFromEnv, exportFigureBoth)
import qualified StyleFunc as F
import qualified StyleRecord as R
import System.Environment (getArgs)
import System.Exit (exitFailure)
import System.IO (hPutStrLn, stderr)

assertEq :: (Eq a, Show a) => String -> a -> a -> IO ()
assertEq name expected actual =
  if expected == actual
    then putStrLn ("  [PASS] " ++ name)
    else do
      hPutStrLn stderr ("  [FAIL] " ++ name ++ ": expected " ++ show expected ++ ", got " ++ show actual)
      exitFailure

runAlgebraTests :: IO ()
runAlgebraTests = do
  putStrLn "Running Experiment B style algebra & law tests..."
  let settings = [R.Inherit, R.Clear, R.Set (1.0 :: Double), R.Set 2.0]
      idOk = all (\x -> (mempty <> x) == x && (x <> mempty) == x) settings
      assocOk = and [((a <> b) <> c) == (a <> (b <> c)) | a <- settings, b <- settings, c <- settings]
  assertEq "Setting Monoid identity" True idOk
  assertEq "Setting Semigroup associativity" True assocOk

  -- Theme -> Group -> Object -> Local override, Clear blocks theme, Clear then Set restores.
  let theme = R.fill steelBlue <> R.stroke inkBlack <> R.strokeWidth 1.2 <> R.opacity 1.0
      cleared = R.resolveStyle theme R.noFill
      restored = R.resolveStyle theme (R.noFill <> R.fill crimsonRed)
  assertEq "Clear disables theme fill" Nothing (R.rsFill cleared)
  assertEq "Clear then Set restores fill" (Just crimsonRed) (R.rsFill restored)

  -- Opacity uses final override (0.4, NOT 0.8 * 0.4 = 0.32).
  let opTheme = R.fill steelBlue <> R.opacity 0.8
      opLocal = R.opacity 0.4
      opRes = R.resolveStyle opTheme opLocal
  assertEq "Opacity override (not multiplied)" (Just (rgba 0.16 0.42 0.68 0.4)) (R.rsFill opRes)

  -- Candidate A (Record <>) vs Candidate B (Func >>>) equivalence on identical layers.
  let candA = R.resolveStyle theme (R.noFill <> R.stroke crimsonRed <> R.strokeWidth 1.5 <> R.opacity 0.75 <> R.dashed [4.0, 2.0])
      candB = F.applyMod theme (F.noFill >>> F.stroke crimsonRed >>> F.strokeWidth 1.5 >>> F.opacity 0.75 >>> F.dashed [4.0, 2.0])
  assertEq "Candidate A == Candidate B (Work 01/07 style)" candA candB

  let funcOrder = F.applyMod theme (F.stroke steelBlue >>> F.stroke forestGreen)
  assertEq "Function >>> order applies left-to-right" (Just (C.StrokeStyle forestGreen 1.2 [] C.JoinRound C.CapRound 4)) (R.rsStroke funcOrder)

  -- Validation rejects non-finite / out-of-range inputs.
  case S.validateStyle (R.opacity 1.5) of
    Left _  -> putStrLn "  [PASS] validateStyle rejects opacity > 1"
    Right _ -> hPutStrLn stderr "  [FAIL] expected opacity > 1 rejection" >> exitFailure
  case S.validateStyle (R.strokeWidth (-1.0)) of
    Left _  -> putStrLn "  [PASS] validateStyle rejects strokeWidth <= 0"
    Right _ -> hPutStrLn stderr "  [FAIL] expected strokeWidth <= 0 rejection" >> exitFailure

-- Work 01 styled via Record vs Func.
work01 :: Bool -> Figure
work01 useRecord =
  let theme = S.defaultTheme2D
      st = if useRecord
             then R.resolveStyle theme (R.noFill <> R.stroke steelBlue <> R.strokeWidth 1.45 <> R.opacity 0.95)
             else F.applyMod theme (F.noFill >>> F.stroke steelBlue >>> F.strokeWidth 1.45 >>> F.opacity 0.95)
      lineSt = maybe (strokeOf inkBlack 1.0) id (R.rsStroke st)
      f x = exp (-(x * x) / 2.0)
  in plotWith lineSt Nothing f (-3.0, 3.0)
       |> withXRange (-3.0, 3.0)
       |> withYRange (-0.05, 1.15)
       |> withAxes
       |> withGrid
       |> withTitle "ExpB Work 01"
       |> withViewport 220.0 170.0
       |> render2d

-- Work 04 styled via Record vs Func (3D translucent upper half).
work04 :: Bool -> Figure
work04 useRecord =
  let theme = R.fill (rgb 0.72 0.76 0.82) <> R.opacity 1.0
      st = if useRecord
             then R.resolveStyle theme (R.fill warmAmber <> R.opacity 0.80)
             else F.applyMod theme (F.fill warmAmber >>> F.opacity 0.80)
      upperCol = maybe warmAmber id (R.rsFill st)
  in withSplit defaultSplitSpec (planeCutter (planeZ 1.5)) (cylinder 0.8 (0.0, 4.0)) $ \lo hi ->
       scene3d
         [ solid (matteMaterial (rgb 0.72 0.76 0.82)) (silhouetteOutline 0.55) lo
         , solidAt (translate3d (0.0, 0.0, 0.45)) (matteMaterial upperCol) (silhouetteOutline 0.55) hi
         ]
         |> render3d (defaultView (6.2, -7.8, 4.4) (0.0, 0.0, 2.0)) (C.Viewport 220.0 240.0)

-- Work 07 styled via Record vs Func.
work07 :: Bool -> Figure
work07 useRecord =
  let theme = S.defaultTheme2D
      curveRes = if useRecord
                   then R.resolveStyle theme (R.noFill <> R.stroke steelBlue <> R.strokeWidth 1.6)
                   else F.applyMod theme (F.noFill >>> F.stroke steelBlue >>> F.strokeWidth 1.6)
      tanRes   = if useRecord
                   then R.resolveStyle theme (R.noFill <> R.stroke crimsonRed <> R.strokeWidth 1.2 <> R.dashed [4.5, 2.5])
                   else F.applyMod theme (F.noFill >>> F.stroke crimsonRed >>> F.strokeWidth 1.2 >>> F.dashed [4.5, 2.5])
      shadeRes = if useRecord
                   then R.resolveStyle theme (R.fill steelBlue <> R.noStroke <> R.opacity 0.22)
                   else F.applyMod theme (F.fill steelBlue >>> F.noStroke >>> F.opacity 0.22)
      fD x = D.constD 0.65 * sin (D.constD 1.2 * x) + D.constD 0.18 * x * x + D.constD 0.55
      f x = D.dualVal (fD (D.Dual x 0.0))
      y0 = D.dualVal (fD (D.Dual 1.4 1.0))
      m0 = D.dualDeriv (fD (D.Dual 1.4 1.0))
      tLine x = y0 + m0 * (x - 1.4)
  in plotWith (maybe (strokeOf inkBlack 1.0) id (R.rsStroke curveRes)) (Just "f(x)") f (-1.2, 3.6)
       |> addCurve (maybe (strokeOf crimsonRed 1.0) id (R.rsStroke tanRes)) (Just "Tangent") tLine (0.1, 2.9)
       |> addShadedIntegral (maybe (rgba 0 0 0 0.2) id (R.rsFill shadeRes)) f (0.3, 2.5)
       |> addPointMarker crimsonRed 3.0 (1.4, y0)
       |> withXRange (-1.2, 3.6)
       |> withYRange (-0.25, 3.25)
       |> withAxes
       |> withGrid
       |> withViewport 300.0 210.0
       |> render2d

selectWork :: String -> Bool -> Maybe Figure
selectWork "01" r = Just (work01 r)
selectWork "04" r = Just (work04 r)
selectWork "07" r = Just (work07 r)
selectWork _ _    = Nothing

main :: IO ()
main = do
  args <- getArgs
  case args of
    ["test"] -> runAlgebraTests >> putStrLn "ALL EXPERIMENT B ALGEBRA TESTS PASSED."
    [work, cand, pdfPath, svgPath] -> do
      let useRecord = cand == "record"
      case selectWork work useRecord of
        Nothing -> hPutStrLn stderr ("Unknown work: " ++ work) >> exitFailure
        Just fig -> do
          sock <- daemonSocketFromEnv
          res <- exportFigureBoth sock pdfPath svgPath fig
          case res of
            Right () -> pure ()
            Left (C.DrawError code msg) -> do
              hPutStrLn stderr ("ExperimentB error [" ++ code ++ "]: " ++ msg)
              exitFailure
    _ -> do
      hPutStrLn stderr "Usage: ExperimentB test | ExperimentB <01|04|07> <record|func> <out.pdf> <out.svg>"
      exitFailure
