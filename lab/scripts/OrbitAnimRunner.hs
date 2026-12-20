-- Animation sequence runner and contract verifier for Work 16 (OrbitMotion).
module Main (main) where

import Control.Monad (void)
import Control.Monad (forM_)
import Data.Maybe (fromMaybe)
import qualified MathDraw.Core as C
import MathDraw.Lab
import OrbitMotion
import System.Directory (createDirectoryIfMissing)
import System.Environment (getArgs, lookupEnv)
import System.Exit (exitFailure)
import System.IO (hPutStrLn, stderr)
import Text.Printf (printf)

exportFrame :: PreparedRig -> Timeline -> FilePath -> Int -> C.Draw ()
exportFrame rig tl outDir idx =
  C.withScope C.ReleaseAll $ do
    let t = frameTime tl idx
        pdfPath = outDir ++ "/" ++ printf "frame_%03d.pdf" idx
        svgPath = outDir ++ "/" ++ printf "frame_%03d.svg" idx
    box <- renderRigFrame rig (orbitViewAt t) orbitViewport (orbitUpdatesAt t)
    void (C.shipoutPdf pdfPath (C.PdfSpec C.PdfPreferEmbedded Nothing) box)
    C.shipoutSvg svgPath box

runVerify :: String -> FilePath -> IO ()
runVerify sock outDir = do
  createDirectoryIfMissing True outDir
  -- 1. Out-of-order & repeat frame consistency + measurePreparedFrame check
  res <- C.runMathDraw sock $ do
    rig <- orbitRig
    let tl = orbitTimeline 300
        seqDir = outDir ++ "/seq"
        oooDir = outDir ++ "/ooo"
        repDir = outDir ++ "/rep"
    forM_ [0, 150, 299] (exportFrame rig tl seqDir)
    forM_ [299, 150, 0] (exportFrame rig tl oooDir)
    exportFrame rig tl repDir 0
    -- Verify measurePreparedFrame across representative frames
    ms <- mapM (\k -> let t = frameTime tl k in measureRigFrame rig (orbitCamAt t) orbitViewport (orbitUpdatesAt t)) [0, 150, 299]
    pure ms
  case res of
    Left err -> hPutStrLn stderr ("verify failed: " ++ show err) >> exitFailure
    Right ms -> do
      if any (== Nothing) ms
        then hPutStrLn stderr "measurePreparedFrame returned Nothing on representative frame" >> exitFailure
        else putStrLn ("[PASS] measurePreparedFrame returned valid bounds for [0, 150, 299]: " ++ show (length ms))

  -- 2. Negative contract checks: duplicate update, unknown node, non-finite transform
  resDup <- C.runMathDraw sock $ do
    rig <- orbitRig
    let dupUps = [FrameUpdate "planet" Nothing Nothing, FrameUpdate "planet" Nothing Nothing]
    _ <- renderRigFrame rig (orbitViewAt 0.0) orbitViewport dupUps
    pure ()
  case resDup of
    Left (C.DrawError code _) | code == "LAB_DUPLICATE_NODE_UPDATE" ->
      putStrLn "[PASS] duplicate node update rejected (LAB_DUPLICATE_NODE_UPDATE)"
    other -> hPutStrLn stderr ("expected LAB_DUPLICATE_NODE_UPDATE, got: " ++ show other) >> exitFailure

  resUnk <- C.runMathDraw sock $ do
    rig <- orbitRig
    _ <- renderRigFrame rig (orbitViewAt 0.0) orbitViewport [FrameUpdate "comet" Nothing Nothing]
    pure ()
  case resUnk of
    Left (C.DrawError code _) | code == "LAB_UNKNOWN_NODE_NAME" ->
      putStrLn "[PASS] unknown node name rejected (LAB_UNKNOWN_NODE_NAME)"
    other -> hPutStrLn stderr ("expected LAB_UNKNOWN_NODE_NAME, got: " ++ show other) >> exitFailure

  resNaN <- C.runMathDraw sock $ do
    rig <- orbitRig
    let badTf = translate3d (0.0 / 0.0, 0.0, 0.0)
    _ <- renderRigFrame rig (orbitViewAt 0.0) orbitViewport [FrameUpdate "planet" (Just badTf) Nothing]
    pure ()
  case resNaN of
    Left (C.DrawError code _) | code == "LAB_INVALID_TRANSFORM" ->
      putStrLn "[PASS] non-finite NodeUpdate transform rejected (LAB_INVALID_TRANSFORM)"
    other -> hPutStrLn stderr ("expected LAB_INVALID_TRANSFORM, got: " ++ show other) >> exitFailure

runSequence :: String -> FilePath -> Int -> [Int] -> IO ()
runSequence sock outDir totalFrames indices = do
  createDirectoryIfMissing True outDir
  res <- C.runMathDraw sock $ do
    rig <- orbitRig
    let tl = orbitTimeline totalFrames
    forM_ indices (exportFrame rig tl outDir)
  case res of
    Left err -> hPutStrLn stderr ("sequence failed: " ++ show err) >> exitFailure
    Right () -> putStrLn ("RENDERED_FRAMES=" ++ show (length indices))

main :: IO ()
main = do
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  args <- getArgs
  case args of
    ["verify", outDir] -> do
      createDirectoryIfMissing True (outDir ++ "/seq")
      createDirectoryIfMissing True (outDir ++ "/ooo")
      createDirectoryIfMissing True (outDir ++ "/rep")
      runVerify sock outDir
    ("sequence" : outDir : totStr : idxStrs) -> do
      let tot = read totStr :: Int
          idxs = map read idxStrs :: [Int]
      runSequence sock outDir tot idxs
    _ -> do
      hPutStrLn stderr "Usage: OrbitAnimRunner verify <dir> | sequence <dir> <total> <idx...>"
      exitFailure
