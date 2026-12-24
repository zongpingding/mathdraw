-- Unit and live-daemon integration tests for MathDraw.Lab (Groups 1, 2, and 3).
module Main (main) where

import Control.Monad (void)
import Control.Monad (unless)
import Data.List (isInfixOf)
import qualified MathDraw.Core as C
import qualified MathDraw.Core.Dual as D
import MathDraw.Lab
import qualified MathDraw.Lab.Internal.LabelPlacer as LP
import MathDraw.Lab.Internal.Diagnostic
import MathDraw.Lab.Internal.Mat4
import MathDraw.Lab.Internal.Plot2D
import MathDraw.Lab.Runner (daemonSocketFromEnv, defaultMdvaSpec, exportAnimMdva, exportAnimMdvaPar, exportFigure)
import System.Directory (doesFileExist, removeFile)
import System.Exit (exitFailure)
import System.IO (IOMode (ReadMode), hGetContents, hPutStrLn, stderr, withBinaryFile)

assertEq :: (Eq a, Show a) => String -> a -> a -> IO ()
assertEq name expected actual =
  if expected == actual
    then putStrLn ("  [PASS] " ++ name)
    else do
      hPutStrLn stderr ("  [FAIL] " ++ name ++ ": expected " ++ show expected ++ ", got " ++ show actual)
      exitFailure

assertTrue :: String -> Bool -> IO ()
assertTrue name cond =
  if cond
    then putStrLn ("  [PASS] " ++ name)
    else do
      hPutStrLn stderr ("  [FAIL] " ++ name)
      exitFailure

runPurePlotTests :: IO ()
runPurePlotTests = do
  putStrLn "Running pure Plot2D tests..."
  let doms = splitDomainByBreaks (-4.0, 4.0) [-2.0, 2.0] 1.0e-3
  assertEq "splitDomainByBreaks count" 3 (length doms)
  assertEq "splitDomainByBreaks invalid" [] (splitDomainByBreaks (2.0, 2.0) [] 1.0e-3)
  let segs = sampleFunctionSegments defaultSampleConfig (\x -> 1.0 / (x * x - 4.0)) (-4.5, 4.5) [-2.0, 2.0] (Just (-3.5, 3.5))
  assertTrue "discontinuous pole produces >= 3 segments" (length segs >= 3)
  let noBridge = all (\seg -> all (\((x0, _), (x1, _)) -> not ((x0 < -2.0 && x1 > -2.0) || (x0 < 2.0 && x1 > 2.0))) (zip seg (drop 1 seg))) segs
  assertTrue "no segment crosses poles at +/-2" noBridge
  let flatRange = inferYRange [[(0.0, 5.0), (1.0, 5.0)]]
  assertTrue "constant function padded y-range" (fst flatRange < 5.0 && snd flatRange > 5.0)
  let ticks = niceTicks (-3.0, 3.0) 6
  assertTrue "niceTicks includes 0" (0.0 `elem` ticks)
  let b = PlotBounds (-1.0) 1.0 (-1.0) 1.0
      clipped = clipPolylineToRect b [(-2.0, 0.0), (2.0, 0.0)]
  assertEq "clipPolylineToRect horizontal" [[(-1.0, 0.0), (1.0, 0.0)]] clipped

runPureMat4Tests :: IO ()
runPureMat4Tests = do
  putStrLn "Running pure Mat4 & Transform3D tests..."
  let t = translate3d (1.0, 0.0, 0.0)
      r = rotate3d AxisZ (pi / 2.0)
      tr = transformMatrix (compose3d t r)
      rt = transformMatrix (compose3d r t)
      pTR = applyMat4Point tr (0.0, 0.0, 0.0)
      pRT = applyMat4Point rt (0.0, 0.0, 0.0)
  assertTrue "translate-then-rotate moves origin to (0,1,0)"
    (abs (fst3 pTR) < 1.0e-9 && abs (snd3 pTR - 1.0) < 1.0e-9)
  assertTrue "rotate-then-translate moves origin to (1,0,0)"
    (abs (fst3 pRT - 1.0) < 1.0e-9 && abs (snd3 pRT) < 1.0e-9)
  assertTrue "T*R /= R*T" (pTR /= pRT)
  let m = transformMatrix (mirror3d (1.0, 0.0, 0.0))
  assertTrue "mirror3d has negative determinant" (det3 m < -0.99)
  let pMir = applyMat4Point m (2.0, 3.0, 4.0)
  assertTrue "mirror3d reflects X" (abs (fst3 pMir + 2.0) < 1.0e-9 && abs (snd3 pMir - 3.0) < 1.0e-9)
  let (_, _, _, d) = planeZ 1.5
  assertTrue "planeZ 1.5 has d = -1.5" (abs (d + 1.5) < 1.0e-12)
  where
    fst3 (x, _, _) = x
    snd3 (_, y, _) = y

runGroup3PureTests :: IO ()
runGroup3PureTests = do
  putStrLn "Running Group 3 pure Diagnostic, Dual, Style, and Annotation tests..."
  let theme = defaultTheme2D { stLineJoin = Set C.JoinMiter, stLineCap = Set C.CapSquare, stMiterLimit = Set 20 }
      local = emptyStyle { stLineCap = Set C.CapButt }
      cleared = emptyStyle { stLineJoin = Clear, stMiterLimit = Clear }
      resolve s = rsStroke (resolveStyle theme s)
  assertEq "inherit join and override cap" (Just (C.StrokeStyle inkBlack 1.2 [] C.JoinMiter C.CapButt 20)) (resolve local)
  assertEq "clear join and limit" (Just ((strokeOf inkBlack 1.2) { C.strokeLineCap = C.CapSquare })) (resolve cleared)
  assertTrue "reject invalid limit" (case validateStyle (theme {stMiterLimit = Set 0}) of
    Left _ -> True
    Right _ -> False)

  -- 1. Two identical calls on different lines report different source line numbers.
  let origA = captureOrigin "op"
      origB = captureOrigin "op"
  assertTrue "different source lines produce distinct SourceOrigin.soLine" (soLine origA /= soLine origB)
  assertEq "same file for both origins" (soFile origA) (soFile origB)

  -- 2. Core.Dual first-order derivative matches analytical f'(x) for Work 07.
  let fDual x = D.constD 0.65 * sin (D.constD 1.2 * x) + D.constD 0.18 * x * x + D.constD 0.55
      x0 = 1.4
      dVal = D.dualDeriv (fDual (D.Dual x0 1.0))
      exact = 0.65 * 1.2 * cos (1.2 * x0) + 0.36 * x0
  assertTrue "Core.Dual matches analytical tangent slope" (abs (dVal - exact) < 1.0e-12)

  -- 3. Deterministic 3-stage annotation placement avoids colliding two labels at the same anchor.
  let fakeAsset = undefined :: C.Asset2D
      m1 = MeasuredLabel fakeAsset 40.0 14.0 inkBlack
      m2 = MeasuredLabel fakeAsset 40.0 14.0 crimsonRed
      bounds = Rect2D 0.0 0.0 240.0 180.0
      placed1 = placeLabels bounds [] [LabelSpec (100.0, 90.0) m1 8.0 False, LabelSpec (100.0, 90.0) m2 8.0 False]
      placed2 = placeLabels bounds [] [LabelSpec (100.0, 90.0) m1 8.0 False, LabelSpec (100.0, 90.0) m2 8.0 False]
  assertEq "placeLabels deterministic across repeats" (map plRect placed1) (map plRect placed2)
  case placed1 of
    [p1, p2] ->
      assertTrue "co-located labels separated with zero overlap" (rectsOverlapArea (plRect p1) (plRect p2) < 1.0e-9)
    _ -> hPutStrLn stderr "  [FAIL] unexpected label count" >> exitFailure

runLiveDaemonTests :: FilePath -> IO ()
runLiveDaemonTests sock = do
  putStrLn "Running live-daemon scope, error, and 3D contract tests..."
  resReleased <- C.runMathDraw sock $ do
    staleBox <- C.withScope C.ReleaseAll $
      plot sin (-1.0, 1.0) |> withViewport 120.0 90.0 |> render2d
    void (C.shipoutPdf "/tmp/lab_stale_should_fail.pdf" (C.PdfSpec C.PdfPreferEmbedded Nothing) staleBox)
  case resReleased of
    Left _ -> putStrLn "  [PASS] untransferred ReleaseAll handle rejected outside scope"
    Right () -> hPutStrLn stderr "  [FAIL] untransferred ReleaseAll handle unexpectedly succeeded" >> exitFailure

  let nestedPdf = "/tmp/lab_test_nested.pdf"
      f1 = plot sin (-2.0, 2.0) |> withAxes |> withViewport 140.0 100.0 |> render2d
      f2 = plot cos (-2.0, 2.0) |> withAxes |> withViewport 140.0 100.0 |> render2d
  resNested <- exportFigure sock nestedPdf (gridSepM 2 8.0 8.0 [f1, f2])
  case resNested of
    Right () -> do
      exists <- doesFileExist nestedPdf
      assertTrue "nested gridSepM exported PDF" exists
      unless (not exists) (removeFile nestedPdf)
    Left err -> hPutStrLn stderr ("  [FAIL] nested gridSepM failed: " ++ show err) >> exitFailure

  resErr <- exportFigure sock "/tmp/lab_invalid_plot.pdf" (plot sin (3.0, 1.0) |> render2d)
  case resErr of
    Left (C.DrawError code msg) -> do
      assertEq "invalid plot error code" "LAB_INVALID_PLOT2D" code
      assertTrue "invalid plot error includes LabSpec.hs location" ("LabSpec.hs:" `isInfixOf` msg)
    Right () -> hPutStrLn stderr "  [FAIL] invalid plot range unexpectedly succeeded" >> exitFailure

  -- Required 3D material rejects noFill (Clear) rather than turning transparent.
  resNoFill3D <- C.runMathDraw sock $
    resolveMaterial3D (matteMaterial steelBlue) noFill
  case resNoFill3D of
    Left (C.DrawError code _) -> assertEq "noFill rejected on 3D material" "LAB_INVALID_STYLE" code
    Right _ -> hPutStrLn stderr "  [FAIL] noFill unexpectedly allowed on 3D material" >> exitFailure

  resMirrorBool <- C.runMathDraw sock $
    C.withScope C.ReleaseAll $ do
      let baseCyl = cylinder 0.8 (-1.0, 1.0)
          mirrored = transformShape (mirror3d (1.0, 0.0, 0.0)) baseCyl
          cutter = transformShape (translate3d (0.4, 0.0, 0.0)) (sphere 0.5)
          diffed = differenceWith defaultBoolSpec cutter mirrored
      _ <- scene3d [solid (matteMaterial steelBlue) (silhouetteOutline 0.5) diffed]
           |> render3d (defaultView (4.0, -4.0, 2.0) (0.0, 0.0, 0.0)) (C.Viewport 160.0 160.0)
      pure ()
  case resMirrorBool of
    Right () -> putStrLn "  [PASS] mirrored mesh boolean succeeds with valid orientation"
    Left err -> hPutStrLn stderr ("  [FAIL] mirrored mesh boolean failed: " ++ show err) >> exitFailure

  resMiss <- C.runMathDraw sock $
    C.withScope C.ReleaseAll $
      withSplit defaultSplitSpec (planeCutter (planeZ 5.0)) (sphere 1.0) $ \negH posH ->
        scene3d
          [ solid (matteMaterial steelBlue) (silhouetteOutline 0.5) negH
          , solid (matteMaterial warmAmber) (silhouetteOutline 0.5) posH
          ]
          |> render3d (defaultView (4.0, -4.0, 2.0) (0.0, 0.0, 0.0)) (C.Viewport 160.0 160.0)
  case resMiss of
    Right _ -> putStrLn "  [PASS] miss-plane split honors Core empty-half contract"
    Left err -> hPutStrLn stderr ("  [FAIL] miss-plane split failed: " ++ show err) >> exitFailure

  -- MDVA v1.1 streaming export via shipoutRigMdva (PreparedRig + Timeline)
  let mdvaOut = "/tmp/lab_rig_anim_test.mdva"
  resMdva <- C.runMathDraw sock $
    C.withScope C.ReleaseAll $ do
      rig <- prepareRig
        [ NamedSolid "orb" (sphere 0.8) (matteMaterial steelBlue) (silhouetteOutline 0.5) ]
        []
      let tl = defaultTimeline 3 1.0
          viewAt _ = defaultView (4.0, -4.0, 2.0) (0.0, 0.0, 0.0)
          vp = C.Viewport 120.0 90.0
          upsAt t = [FrameUpdate "orb" (Just (translate3d (0.5 * t, 0.0, 0.0))) Nothing]
      shipoutRigMdva mdvaOut (defaultMdvaSpec 30) rig tl viewAt vp upsAt
  case resMdva of
    Right rep -> do
      assertEq "MDVA frame count" 3 (C.animFrameCount rep)
      assertTrue "MDVA file bytes > 0" (C.animTotalFileBytes rep > 0)
      assertTrue "MDVA file exists on disk" =<< doesFileExist mdvaOut
    Left err -> hPutStrLn stderr ("  [FAIL] shipoutRigMdva failed: " ++ show err) >> exitFailure

  -- MDVA abort on mid-stream frame error preserves pre-existing target file
  let sentinelPath = "/tmp/lab_mdva_sentinel_test.mdva"
  writeFile sentinelPath "SENTINEL-KEEP"
  resAbort <- exportAnimMdva sock sentinelPath (defaultMdvaSpec 30) 3 $ \k ->
    if k == 1
      then C.drawError (C.DrawError "TEST_ABORT" "deliberate mid-stream failure")
      else plot sin (0.0, 3.14) |> render2d
  case resAbort of
    Left (C.DrawError code _) -> do
      assertEq "mid-stream abort preserves error code" "TEST_ABORT" code
      kept <- readFile sentinelPath
      assertEq "mid-stream abort preserves existing target" "SENTINEL-KEEP" kept
    Right _ -> hPutStrLn stderr "  [FAIL] mid-stream abort unexpectedly succeeded" >> exitFailure


  -- Scheme B: transformBox (IsoBands + ContourLines) + stackBoxes + 3-backend PDF/SVG/MDVA parity
  let tbPdf = "/tmp/lab_transform_box_test.pdf"
      tbSvg = "/tmp/lab_transform_box_test.svg"
      tbMdva = "/tmp/lab_transform_box_test.mdva"
      rdoP = C.RdoProfile 0.5 0.5 0.025
      isoSpec = C.BoxTransformSpec
        (C.TriIsoBands (C.IsoBandSpec 12 0.9 (C.ChannelAutoPca 0.95) 1.5 rdoP))
        (Just rdoP) (Just rdoP) C.RasterKeep
      clSpec = C.BoxTransformSpec
        (C.TriContourLines (C.ContourSpec 6 1.0 C.ChannelLuminance (C.StrokeStyle (C.Color 0.1 0.1 0.2 1.0) 0.7 [] C.JoinRound C.CapRound 4.0) Nothing (Just rdoP)))
        Nothing Nothing C.RasterKeep
      mdvaCompact = (defaultMdvaSpec 30) { C.mdvaGopSize = 4, C.mdvaPredictivePaths = True }
  resTb <- C.runMathDraw sock $
    C.withScope C.ReleaseAll $ do
      rawBox <- scene3d [ solid (matteMaterial steelBlue) (silhouetteOutline 0.5) (sphere 0.85) ]
                  |> render3d (defaultView (4.0, -4.0, 2.0) (0.0, 0.0, 0.0)) (C.Viewport 140.0 110.0)
      isoBox <- C.transformBox isoSpec rawBox
      clBox  <- C.transformBox clSpec rawBox
      stacked <- C.stackBoxes [isoBox, clBox]
      _ <- C.shipoutPdf tbPdf (C.PdfSpec C.PdfPreferEmbedded Nothing) stacked
      C.shipoutSvg tbSvg stacked
      C.shipoutMdva tbMdva mdvaCompact 4 (\_ -> pure stacked)
  case resTb of
    Right rep -> do
      assertTrue "transformBox+stackBoxes PDF exists" =<< doesFileExist tbPdf
      assertTrue "transformBox+stackBoxes SVG exists" =<< doesFileExist tbSvg
      assertEq "transformBox+stackBoxes MDVA frames" 4 (C.animFrameCount rep)
      assertTrue "transformBox+stackBoxes MDVA bytes > 0" (C.animTotalFileBytes rep > 0)
    Left err -> hPutStrLn stderr ("  [FAIL] transformBox+stackBoxes failed: " ++ show err) >> exitFailure

  -- Layer 3: meshUpdateVertices topology reuse + VERTEX_COUNT_MISMATCH check
  let tetVerts0 = [(0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0)]
      tetVerts1 = [(0.0, 0.0, 0.0), (1.2, 0.1, 0.0), (0.0, 1.1, 0.0), (0.0, 0.0, 1.3)]
      tetFaces  = [[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]]
      tetCols   = [(0.9, 0.2, 0.2), (0.2, 0.9, 0.2), (0.2, 0.2, 0.9), (0.9, 0.9, 0.2)]
  resUpd <- C.runMathDraw sock $
    C.withScope C.ReleaseAll $ do
      base <- C.meshPolyhedron tetVerts0 tetFaces
      moved <- C.meshUpdateVertices tetVerts1 (Just tetCols) base
      C.meshBounds moved
  case resUpd of
    Right ((_, _, _), (mx, my, mz)) -> do
      assertTrue "meshUpdateVertices updates bounding box" (abs (mx - 1.2) < 1.0e-9 && abs (my - 1.1) < 1.0e-9 && abs (mz - 1.3) < 1.0e-9)
    Left err -> hPutStrLn stderr ("  [FAIL] meshUpdateVertices failed: " ++ show err) >> exitFailure

  resUpdErr <- C.runMathDraw sock $
    C.withScope C.ReleaseAll $ do
      base <- C.meshPolyhedron tetVerts0 tetFaces
      C.meshUpdateVertices (take 3 tetVerts1) Nothing base
  case resUpdErr of
    Left (C.DrawError code _) -> assertEq "meshUpdateVertices rejects wrong vertex count" "VERTEX_COUNT_MISMATCH" code
    Right _ -> hPutStrLn stderr "  [FAIL] meshUpdateVertices unexpectedly accepted wrong vertex count" >> exitFailure

  -- Layer 2: exportAnimMdvaPar produces byte-for-byte identical MDVA to sequential exportAnimMdva
  let seqPath = "/tmp/lab_par_seq_test.mdva"
      parPath = "/tmp/lab_par_par_test.mdva"
      parSpec = defaultMdvaSpec 30
      parFrame k =
        let a = fromIntegral k * 0.25
        in scene3d [ solid (matteMaterial steelBlue) (silhouetteOutline 0.5) (sphere (0.7 + 0.05 * sin a)) ]
             |> render3d (defaultView (4.0 * cos a, -4.0 * sin a, 2.0) (0.0, 0.0, 0.0)) (C.Viewport 120.0 90.0)
  resSeq <- exportAnimMdva sock seqPath parSpec 6 parFrame
  resPar <- exportAnimMdvaPar sock parPath parSpec 6 parFrame
  case (resSeq, resPar) of
    (Right rSeq, Right rPar) -> do
      assertEq "parallel MDVA frame count" (C.animFrameCount rSeq) (C.animFrameCount rPar)
      assertEq "parallel MDVA byte size" (C.animTotalFileBytes rSeq) (C.animTotalFileBytes rPar)
      sameBytes <- withBinaryFile seqPath ReadMode $ \h1 ->
        withBinaryFile parPath ReadMode $ \h2 -> do
          b1 <- hGetContents h1
          b2 <- hGetContents h2
          pure $! (b1 == b2)
      assertTrue "parallel MDVA is byte-for-byte identical to sequential" sameBytes
    (Left e, _) -> hPutStrLn stderr ("  [FAIL] sequential MDVA baseline failed: " ++ show e) >> exitFailure
    (_, Left e) -> hPutStrLn stderr ("  [FAIL] parallel MDVA failed: " ++ show e) >> exitFailure

  -- Field3D & SDF3D: implicit extraction, signed field roundtrip, CapBox -> boolean, surface 0.0, budget guard
  let fSpec = C.Field3Spec 14 14 14 (-1.0, -1.0, -1.0) (1.0, 1.0, 1.0)
      capSpec = C.Field3Spec 14 14 14 (-0.6, -0.6, -0.6) (0.6, 0.6, 0.6)
      hugeSpec = C.Field3Spec 512 512 512 (-1.0, -1.0, -1.0) (1.0, 1.0, 1.0)
  resField3 <- C.runMathDraw sock $
    C.withScope C.ReleaseAll $ do
      sph <- C.meshFromImplicit fSpec 0.0 C.FieldOpen 2 (C.ImplicitEq "x^2 + y^2 + z^2 - 0.7^2")
      dists <- C.meshSignedDistance3D C.SdfWindingNumber sph [(0.0, 0.0, 0.0), (2.0, 0.0, 0.0)]
      gridBs <- C.meshSignedField3D C.SdfWindingNumber sph capSpec
      capped <- C.meshFromField3D capSpec 0.0 C.FieldCapBox gridBs
      cutter <- C.meshSphere (C.SphereSpec (0.4, 0.0, 0.0) 0.4 16 10)
      diffM <- C.meshBool (C.BoolSpec C.SolverAuto 60.0) C.BoolDifference capped cutter
      bnds <- C.meshBounds diffM
      pure (dists, bnds)
  case resField3 of
    Right (ds, _) -> do
      assertEq "meshSignedDistance3D count" 2 (length ds)
      assertTrue "meshSignedDistance3D interior negative" (head ds < -0.5)
      assertTrue "meshSignedDistance3D exterior positive" (ds !! 1 > 1.0)
      putStrLn "  [PASS] Field3D CapBox -> Manifold boolean & SDF3D roundtrip succeeded"
    Left err -> hPutStrLn stderr ("  [FAIL] Field3D/SDF3D integration failed: " ++ show err) >> exitFailure

  resBudget <- C.runMathDraw sock $
    C.meshFromImplicit hugeSpec 0.0 C.FieldOpen 0 (C.ImplicitEq "x^2 + y^2 + z^2 - 1")
  case resBudget of
    Left (C.DrawError code _) -> assertEq "Field3D rejects >128MiB budget client-side" "FIELD_BUDGET_EXCEEDED" code
    Right _ -> hPutStrLn stderr "  [FAIL] Field3D unexpectedly accepted 512^3 budget" >> exitFailure

runGroup4PureTests :: IO ()
runGroup4PureTests = do
  putStrLn "=== Group 4 Mathematical Assertions (Works 10-15) ==="

  -- Work 10: Rotation field analytical circle check & step-halving convergence
  let rotF x y = (-y, x)
      bnds = ((-3.0, 3.0), (-3.0, 3.0))
      sCoarse = (defaultIntegrateSpec bnds) { intStep = 0.25, intMaxSteps = 40 }
      sFine   = (defaultIntegrateSpec bnds) { intStep = 0.125, intMaxSteps = 80 }
      (ptsC, _) = integrateRK4Dir sCoarse rotF 1.0 (1.5, 0.0)
      (ptsF, _) = integrateRK4Dir sFine   rotF 1.0 (1.5, 0.0)
      radErr pts = maximum [abs (sqrt (x*x + y*y) - 1.5) | (x, y) <- pts]
  assertTrue "rotation RK4 coarse orbit stays near r=1.5" (radErr ptsC < 5.0e-3)
  assertTrue "halving RK4 step strictly reduces radial drift" (radErr ptsF < radErr ptsC)

  -- Work 10: Equilibrium stops with StopNearZero; non-finite stops with StopNonFinite
  let (_, stopEq) = integrateRK4Dir sFine rotF 1.0 (0.0, 0.0)
      (_, stopInf) = integrateRK4Dir sFine (\_ _ -> (0.0 / 0.0, 1.0)) 1.0 (1.0, 0.0)
  assertTrue "equilibrium seed stops with StopNearZero" (stopEq == StopNearZero)
  assertTrue "NaN vector field stops with StopNonFinite" (stopInf == StopNonFinite)

  -- Work 11: Contour tangent orthogonal to gradient; zero-gradient produces zero NaN arrows
  let pot x y = sin (1.15 * x) * cos (1.15 * y) + 0.14 * (x * x - y * y)
      grad = finiteDiffGrad 1.0e-5 pot
      segs = marchingSquares ((-2.0, 2.0), (-2.0, 2.0)) (40, 40) [-0.5, 0.5] pot
      orthoErr s =
        let (x0, y0) = segStart s
            (x1, y1) = segEnd s
            tx = x1 - x0
            ty = y1 - y0
            tl = sqrt (tx*tx + ty*ty)
            mx = 0.5 * (x0 + x1)
            my = 0.5 * (y0 + y1)
            (gx, gy) = grad mx my
            gl = sqrt (gx*gx + gy*gy)
        in if tl > 1.0e-5 && gl > 0.2 then abs ((tx*gx + ty*gy) / (tl * gl)) else 0.0
      maxOrtho = maximum (0.0 : map orthoErr segs)
      arrows = sampleVectorGrid ((-1.0, 1.0), (-1.0, 1.0)) (5, 5) 0.2 (\x y -> (x, y))
      allFiniteArrows = all (\a -> not (isNaN (fst (arrowTip a)) || isNaN (snd (arrowTip a)))) arrows
  assertTrue "marchingSquares produces contour segments" (not (null segs))
  assertTrue "contour tangents orthogonal to gradient (cos < 0.08)" (maxOrtho < 0.08)
  assertTrue "sampleVectorGrid skips zero vector cleanly with zero NaNs" allFiniteArrows

  -- Work 12: Dual surface normal matches analytical normal on z = x * y
  let (p0, (nx, ny, nz)) = surfacePointNormal (\u v -> (u, v, u * v)) 0.50 0.42
      invL = 1.0 / sqrt (0.42*0.42 + 0.50*0.50 + 1.0)
      expN = (-0.42 * invL, -0.50 * invL, 1.0 * invL)
      nErr = sqrt ((nx - v3x expN)^(2::Int) + (ny - v3y expN)^(2::Int) + (nz - v3z expN)^(2::Int))
      dotU = nx * 1.0 + ny * 0.0 + nz * 0.42
      dotV = nx * 0.0 + ny * 1.0 + nz * 0.50
  assertTrue "Dual surface point matches (0.50, 0.42, 0.21)" (abs (v3z p0 - 0.21) < 1.0e-12)
  assertTrue "Dual surface normal matches analytical normal" (nErr < 1.0e-12)
  assertTrue "Dual normal orthogonal to partial tangents" (abs dotU < 1.0e-12 && abs dotV < 1.0e-12)

  -- Work 14: Torus knot seam closure & tangent continuity
  let (kp0, kt0) = torusKnotPoint 2 3 1.4 0.54 0.0
      (kp1, kt1) = torusKnotPoint 2 3 1.4 0.54 (2.0 * pi)
      seamPosErr = sqrt ((v3x kp1 - v3x kp0)^(2::Int) + (v3y kp1 - v3y kp0)^(2::Int) + (v3z kp1 - v3z kp0)^(2::Int))
      seamTanErr = sqrt ((v3x kt1 - v3x kt0)^(2::Int) + (v3y kt1 - v3y kt0)^(2::Int) + (v3z kt1 - v3z kt0)^(2::Int))
  assertTrue "torus knot closes smoothly at t=2*pi" (seamPosErr < 1.0e-12 && seamTanErr < 1.0e-12)

  -- Work 15: Dodecahedron net preserves edge lengths and hinge seams across folded/half/flat
  let (e0, h0) = verifyNetEdges dodecahedronNet 0.0
      (e5, h5) = verifyNetEdges dodecahedronNet 0.5
      (e1, h1) = verifyNetEdges dodecahedronNet 1.0
  assertTrue "dodecahedron net preserves edge lengths at t=0,0.5,1" (maximum [e0, e5, e1] < 1.0e-11)
  assertTrue "dodecahedron net preserves hinge seams at t=0,0.5,1" (maximum [h0, h5, h1] < 1.0e-11)

v3x :: (a, b, c) -> a
v3x (a, _, _) = a

v3y :: (a, b, c) -> b
v3y (_, b, _) = b

v3z :: (a, b, c) -> c
v3z (_, _, c) = c

runThemeTests :: IO ()
runThemeTests = do
  let tbChrome = resolvePlotChrome (ptChrome themeTextbook) emptyChrome
      tbGrid   = resolvePlotChrome (ptChrome themeTextbook) (gridMajor <> arrowsBoth)
      mgChrome = resolvePlotChrome (ptChrome themeMonograph) emptyChrome
      scChrome = resolvePlotChrome (ptChrome themeScientific) emptyChrome
  assertEq "themeTextbook defaults to open origin axes" AxesOriginCross (rpcAxisLayout tbChrome)
  assertEq "themeTextbook defaults to transparent tick bg" TickBgTransparent (rpcTickBackground tbChrome)
  assertEq "themeTextbook defaults to grid off" GridNone (rpcGrid tbChrome)
  assertEq "PlotChrome override enables grid and both arrows" (GridMajor, ArrowsBoth) (rpcGrid tbGrid, rpcArrows tbGrid)
  assertEq "themeMonograph uses LaTeX arrow tips" TipLatex (ftArrowTip (ptFigure themeMonograph))
  assertEq "themeMonograph defaults to transparent tick bg" TickBgTransparent (rpcTickBackground mgChrome)
  assertEq "themeScientific defaults to boxed axes" AxesBoxed (rpcAxisLayout scChrome)
  assertEq "themeMonograph primary curve is solid" [] (figureMonographDash 0)
  assertTrue "themeMonograph secondary curve is dashed" (not (null (figureMonographDash 1)))

runEuclidTests :: IO ()
runEuclidTests = do
  let a = (0.0, 0.0)
      b = (6.0, 0.0)
      c = (0.8, 4.0)
      o = circumcenter a b c
      g = centroid a b c
      n = eulerCenter a b c
      h = orthocenter a b c
      rCircum = dist2 o a
      (eCen, rNine) = ninePointCircle a b c
      (ja, jb, jc) = excenters a b c
      (_, rEa) = excircle a b c
      (_, rEb) = excircle b c a
      (_, rEc) = excircle c a b
      sp = spiekerCenter a b c
      k  = lemoinePoint a b c
      q  = interLL k o n sp
  assertTrue "nine-point radius equals R/2" (abs (rNine - 0.5 * rCircum) < 1.0e-11)
  assertTrue "nine-point center equals midpoint(O, H)" (dist2 eCen (midpoint2 o h) < 1.0e-11)
  assertTrue "Euler line O-G-H satisfies OG = OH/3" (dist2 g (lerp2 (1.0 / 3.0) o h) < 1.0e-11)
  assertTrue "Apollonius center Q has equal tangent reach to all 3 excircles"
    (let da = dist2 q ja + rEa
         db = dist2 q jb + rEb
         dc = dist2 q jc + rEc
     in abs (da - db) < 1.0e-9 && abs (db - dc) < 1.0e-9)
  let pInv = invertPoint (0.0, 0.0) 2.0 (4.0, 0.0)
      pBack = invertPoint (0.0, 0.0) 2.0 pInv
  assertTrue "circle inversion maps (4,0) to (1,0) across r=2" (dist2 pInv (1.0, 0.0) < 1.0e-12)
  assertTrue "circle inversion is an involution" (dist2 pBack (4.0, 0.0) < 1.0e-12)
  case poincareGeodesic (0.4, 0.1) (-0.2, 0.5) of
    Left _ -> assertTrue "non-collinear Poincare geodesic should be a circle" False
    Right (gc, gr) ->
      let d2 = dist2 gc (0.0, 0.0) ^ (2 :: Int)
      in assertTrue "Poincare geodesic circle is orthogonal to unit disk" (abs (d2 - gr * gr - 1.0) < 1.0e-11)

runGeometricSceneTests :: IO ()
runGeometricSceneTests = do
  let (vA, s1) = addFixedPoint (0.0, 0.0) emptyScene
      (vB, s2) = addFixedPoint (5.6, 0.0) s1
      (vC, s3) = addFixedPoint (1.5, 4.1) s2
      (c1, s4) = addFreeCircle (1.2, 0.9) 0.7 s3
      (c2, s5) = addFreeCircle (3.6, 0.8) 0.7 s4
      (c3, s6) = addFreeCircle (1.8, 2.5) 0.7 s5
      malfattiSpec = addConstraints
        [ CTangentLineSigned c1 vA vB 1.0, CTangentLineSigned c1 vC vA 1.0
        , CTangentLineSigned c2 vA vB 1.0, CTangentLineSigned c2 vB vC 1.0
        , CTangentLineSigned c3 vB vC 1.0, CTangentLineSigned c3 vC vA 1.0
        , CTangentExt c1 c2, CTangentExt c2 c3, CTangentExt c3 c1
        , CPositiveRadius c1 0.1, CPositiveRadius c2 0.1, CPositiveRadius c3 0.1
        ] s6
  case solveScene defaultSolveConfig malfattiSpec of
    Left err -> assertTrue ("Malfatti solve failed: " ++ err) False
    Right sol -> do
      assertTrue "Malfatti residual < 1e-10" (srMaxResidual sol < 1.0e-10)
      let (o1, r1) = solvedCircle sol c1
          (o2, r2) = solvedCircle sol c2
          (o3, r3) = solvedCircle sol c3
      assertTrue "Malfatti c1-c2 externally tangent" (abs (dist2 o1 o2 - (r1 + r2)) < 1.0e-9)
      assertTrue "Malfatti c2-c3 externally tangent" (abs (dist2 o2 o3 - (r2 + r3)) < 1.0e-9)
      assertTrue "Malfatti c3-c1 externally tangent" (abs (dist2 o3 o1 - (r3 + r1)) < 1.0e-9)

  let (cOut, t1) = addFixedCircle (0.0, 0.0) 1.0 emptyScene
      (cIn,  t2) = addFreeCircle (0.28, 0.0) 0.30 t1
      addRing i sc =
        let ang = 2.0 * pi * fromIntegral (i :: Int) / 6.0
        in addFreeCircle (0.65 * cos ang, 0.65 * sin ang) 0.28 sc
      (k0, t3) = addRing 0 t2
      (k1, t4) = addRing 1 t3
      (k2, t5) = addRing 2 t4
      (k3, t6) = addRing 3 t5
      (k4, t7) = addRing 4 t6
      (k5, t8) = addRing 5 t7
      ring = [k0, k1, k2, k3, k4, k5]
      steinerSpec = addConstraints
        ( [CFixCircleCenter cIn (0.28, 0.0), CPositiveRadius cIn 0.08]
          ++ [CTangentInt cOut k | k <- ring]
          ++ [CTangentExt cIn  k | k <- ring]
          ++ [CTangentExt a b | (a, b) <- zip ring (drop 1 ring ++ [k0])]
          ++ [CPositiveRadius k 0.05 | k <- ring]
        ) t8
  case solveScene defaultSolveConfig steinerSpec of
    Left err -> assertTrue ("Steiner 6-chain solve failed: " ++ err) False
    Right sol -> do
      assertTrue "Steiner 6-chain residual < 1e-10" (srMaxResidual sol < 1.0e-10)
      let (_, rIn) = solvedCircle sol cIn
      assertTrue "Steiner inner radius is positive and < 0.72" (rIn > 0.1 && rIn < 0.72)

  -- Wolfram-style RandomInstance, GeometricSolveValues, GeometricTest, FindGeometricConjectures
  let (scVar, (vA', vB', vC', vD'), (m1, m2, m3, m4)) = sceneVarignon
      varSols = randomInstances 11 4 defaultSolveConfig scVar
      varConjs = findGeometricConjectures 11 4 scVar
      areaQuad a b c d = ExprAdd (ExprArea a b c) (ExprArea a c d)
      ratioExpr = ExprDiv (areaQuad m1 m2 m3 m4) (areaQuad vA' vB' vC' vD')
  assertTrue "Varignon RandomInstance produces 4 valid instances" (length varSols == 4)
  assertTrue "Varignon GeometricSolveValues area ratio == 0.5 across all instances"
    (all (\sol -> abs (geometricSolveValue sol ratioExpr - 0.5) < 1.0e-9) varSols)
  assertTrue "Varignon GeometricTest confirms convex quad"
    (toPassed (geometricTest 1.0e-6 varSols (PredConvex [vA', vB', vC', vD'])))
  assertTrue "FindGeometricConjectures discovers M1M2 || M3M4"
    (any (\c -> conjKind c == ConjParallel "M1" "M2" "M3" "M4") varConjs)
  assertTrue "FindGeometricConjectures discovers |M1M2| = |M3M4|"
    (any (\c -> conjKind c == ConjEqualDist "M1" "M2" "M3" "M4") varConjs)

  let (scEuler, _, _) = sceneEulerLine
      eulerConjs = findGeometricConjectures 5 4 scEuler
  assertTrue "Euler scene has 3 GeometricSteps" (length (sceneSteps scEuler) == 3)
  assertTrue "FindGeometricConjectures discovers Euler line Collinear(O, G, H)"
    (any (\c -> conjKind c == ConjCollinear "O" "G" "H") eulerConjs)

  let (scSimson, _, _, _, _) = sceneSimsonLine
      simsonConjs = findGeometricConjectures 7 4 scSimson
  assertTrue "FindGeometricConjectures discovers Simson line Collinear(D, E, F)"
    (any (\c -> conjKind c == ConjCollinear "D" "E" "F") simsonConjs)

  -- Inscribed angle + concyclic + region membership test
  let (qA, u1) = addFixedPointNamed "A" (1.0, 0.0) emptyScene
      (qB, u2) = addFixedPointNamed "B" (0.0, 1.0) u1
      (qC, u3) = addFixedPointNamed "C" (-1.0, 0.0) u2
      (qD, u4) = addFreePointNamed  "D" (0.2, -0.8) u3
      (qM, u5) = addFreePointNamed  "M" (0.1, 0.2) u4
      scConc = addConstraints
        [ CConcyclic qA qB qC qD
        , CAngleVal qA qD qC (pi / 2.0)
        , CDistEq qA qD 1.2
        , CInTriangle qM qA qB qC 0.1
        ] u5
  case solveScene defaultSolveConfig scConc of
    Left err -> assertTrue ("Concyclic/Angle/InTriangle solve failed: " ++ err) False
    Right sol -> do
      assertTrue "Concyclic + AngleVal + InTriangle residual < 1e-9" (srMaxResidual sol < 1.0e-9)
      assertTrue "GeometricTest confirms Concyclic(A,B,C,D)"
        (toPassed (geometricTest 1.0e-6 [sol] (PredConcyclic qA qB qC qD)))
      assertTrue "GeometricTest confirms InTriangle(M,A,B,C)"
        (toPassed (geometricTest 1.0e-6 [sol] (PredInTriangle qM qA qB qC)))

  -- Wu's Method automated algebraic prover (Discover -> Prove closed loop)
  let varProved = findAndProveConjectures 11 4 scVar
      eulerProved = findAndProveConjectures 5 4 scEuler
      simsonProved = findAndProveConjectures 7 4 scSimson
      (_, (eA, eB, eC), _) = sceneEulerLine
  assertTrue "Wu's method proves Varignon M1M2 || M3M4 (QED)"
    (any (\pc -> conjKind (pcConjecture pc) == ConjParallel "M1" "M2" "M3" "M4" && isProved (pcProof pc)) varProved)
  assertTrue "Wu's method proves Varignon |M1M2| = |M3M4| (QED)"
    (any (\pc -> conjKind (pcConjecture pc) == ConjEqualDist "M1" "M2" "M3" "M4" && isProved (pcProof pc)) varProved)
  assertTrue "Wu's method proves Euler line Collinear(O, G, H) (QED)"
    (any (\pc -> conjKind (pcConjecture pc) == ConjCollinear "O" "G" "H" && isProved (pcProof pc)) eulerProved)
  assertTrue "Wu's method proves Simson line Collinear(D, E, F) (QED)"
    (any (\pc -> conjKind (pcConjecture pc) == ConjCollinear "D" "E" "F" && isProved (pcProof pc)) simsonProved)
  assertTrue "Wu's method rejects false statement Collinear(A, B, C)"
    (not (isProved (provePredicate scEuler (PredCollinear eA eB eC))))


runAutoLabelTests :: IO ()
runAutoLabelTests = do
  -- Exact box-vs-segment and box-vs-circle distance kernels
  let b = LP.Box 10.0 10.0 20.0 20.0
  assertTrue "LP.boxSegmentDist detects intersecting chord" (LP.boxSegmentDist b (0.0, 0.0) (30.0, 30.0) == 0.0)
  assertTrue "LP.boxSegmentDist measures exact exterior distance" (abs (LP.boxSegmentDist b (25.0, 10.0) (25.0, 20.0) - 5.0) < 1.0e-9)
  assertTrue "LP.boxCircleDist detects intersecting circle perimeter" (LP.boxCircleDist b (0.0, 15.0) 15.0 == 0.0)
  assertTrue "LP.boxCircleDist measures exact exterior distance" (abs (LP.boxCircleDist b (0.0, 15.0) 5.0 - 5.0) < 1.0e-9)

  -- Stress test: 30 tightly clustered labels + crossing segments + circle => zero label-label overlap
  let obs = [ LP.ObsSegment (20.0, 150.0) (280.0, 150.0)
            , LP.ObsSegment (150.0, 20.0) (150.0, 280.0)
            , LP.ObsCircle  (150.0, 150.0) 75.0
            ]
      reqs = [ LP.LabelReq (80.0 + 18.0 * fromIntegral (i `mod` 6), 95.0 + 22.0 * fromIntegral (i `div` 6)) 12.0 8.0
             | i <- [0 .. 29 :: Int] ]
      placed = LP.placeLabels 300.0 300.0 obs reqs
      boxes  = map LP.plBox placed
      overlaps = [ LP.boxOverlapArea (boxes !! i) (boxes !! j)
                 | i <- [0 .. length boxes - 1], j <- [i + 1 .. length boxes - 1]
                 , LP.boxOverlapArea (boxes !! i) (boxes !! j) > 1.0e-6 ]
  assertTrue "placeLabels returns all 30 labels" (length placed == 30)
  assertTrue "placeLabels achieves zero label-label overlaps on 30-point dense grid" (null overlaps)

main :: IO ()
main = do
  runPurePlotTests
  runPureMat4Tests
  runGroup3PureTests
  runGroup4PureTests
  runThemeTests
  runEuclidTests
  runGeometricSceneTests
  runAutoLabelTests
  sock <- daemonSocketFromEnv
  runLiveDaemonTests sock
  putStrLn "ALL LABSPEC TESTS PASSED."
