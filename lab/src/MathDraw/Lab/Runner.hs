-- IO session runner and PDF/SVG/MDVA/HTML shipout helpers (not re-exported from MathDraw.Lab).
-- Distinguishes connection/IO exceptions from DrawError and preserves downstream RPC codes.
module MathDraw.Lab.Runner
  ( daemonSocketFromEnv
  , mathdrawBinFromEnv
  , defaultMdvaSpec
  , exportFigure
  , exportFigureBoth
  , runFigure
  , wrapMdvaHtml
  , exportAnimMdva
  , exportAnimHtml
  , runAnimHtml
  ) where

import Control.Monad (void)
import Control.Exception (IOException, try)
import Data.List (isPrefixOf, isSuffixOf)
import qualified MathDraw.Core as C
import MathDraw.Lab.Base (Figure)
import System.Environment (lookupEnv)
import System.Exit (ExitCode (..), exitFailure)
import System.IO (hPutStrLn, stderr)
import System.Process (readProcessWithExitCode)

daemonSocketFromEnv :: IO FilePath
daemonSocketFromEnv = do
  mSock <- lookupEnv "MATHDRAW_SOCKET"
  pure (maybe "/tmp/mathdraw-daemon.sock" id mSock)

mathdrawBinFromEnv :: IO FilePath
mathdrawBinFromEnv = do
  mBin <- lookupEnv "MATHDRAW_BIN"
  pure (maybe "mathdraw" id mBin)

-- Sensible default MDVA v1.1 specification for Lab animations:
-- I32_PLANAR_DELTA (scale 128.0), Loop playback, VectorOnly policy, white page background.
defaultMdvaSpec :: Int -> C.MdvaSpec
defaultMdvaSpec fps = C.MdvaSpec
  { C.mdvaFpsNum       = max 1 fps
  , C.mdvaFpsDen       = 1
  , C.mdvaCoordMode    = C.CoordI32PlanarDelta
  , C.mdvaCoordScale   = 128.0
  , C.mdvaPlaybackMode = C.PlaybackLoop
  , C.mdvaExportPolicy = C.PolicyVectorOnly
  , C.mdvaBackground      = C.Color 1.0 1.0 1.0 1.0
  , C.mdvaGopSize         = 0
  , C.mdvaPredictivePaths = False
  }

exportFigure :: FilePath -> FilePath -> Figure -> IO (Either C.DrawError ())
exportFigure sockPath outPath fig =
  C.runMathDraw sockPath $
    C.withScope C.ReleaseAll $ do
      box <- fig
      if ".svg" `isSuffixOf` outPath
        then C.shipoutSvg outPath box
        else void (C.shipoutPdf outPath (C.PdfSpec C.PdfPreferEmbedded Nothing) box)

exportFigureBoth :: FilePath -> FilePath -> FilePath -> Figure -> IO (Either C.DrawError ())
exportFigureBoth sockPath pdfPath svgPath fig =
  C.runMathDraw sockPath $
    C.withScope C.ReleaseAll $ do
      box <- fig
      void (C.shipoutPdf pdfPath (C.PdfSpec C.PdfPreferEmbedded Nothing) box)
      C.shipoutSvg svgPath box

-- Wraps an existing .mdva file into a standalone offline HTML player via `mathdraw wrap-html`.
wrapMdvaHtml :: FilePath -> FilePath -> Maybe String -> IO (Either C.DrawError ())
wrapMdvaHtml mdvaPath htmlPath mTitle = do
  bin <- mathdrawBinFromEnv
  let titleArgs = case mTitle of
        Nothing    -> []
        Just title -> ["--title", title]
      args = ["wrap-html", mdvaPath, htmlPath] ++ titleArgs
  res <- try (readProcessWithExitCode bin args "")
  case res of
    Left ioErr ->
      pure (Left (C.DrawError "WRAP_HTML_IO" (show (ioErr :: IOException))))
    Right (ExitSuccess, _, _) ->
      pure (Right ())
    Right (ExitFailure code, out, err) ->
      let detail = if null err then out else err
      in pure (Left (C.DrawError "WRAP_HTML_FAILED"
            ("mathdraw wrap-html exited with " ++ show code ++ ": " ++ detail)))

-- Streams N frames to an MDVA v1.1 container over a daemon session.
exportAnimMdva
  :: FilePath
  -> FilePath
  -> C.MdvaSpec
  -> Int
  -> (Int -> Figure)
  -> IO (Either C.DrawError C.AnimReport)
exportAnimMdva sockPath mdvaPath spec frameCount frameAt =
  C.runMathDraw sockPath (C.shipoutMdva mdvaPath spec frameCount frameAt)

companionMdvaPath :: FilePath -> FilePath
companionMdvaPath htmlPath
  | ".html" `isSuffixOf` htmlPath = take (length htmlPath - 5) htmlPath ++ ".mdva"
  | ".htm"  `isSuffixOf` htmlPath = take (length htmlPath - 4) htmlPath ++ ".mdva"
  | otherwise                     = htmlPath ++ ".mdva"

-- Streams N frames to a companion .mdva file, then wraps it into a standalone offline HTML file.
exportAnimHtml
  :: FilePath
  -> FilePath
  -> Maybe String
  -> C.MdvaSpec
  -> Int
  -> (Int -> Figure)
  -> IO (Either C.DrawError C.AnimReport)
exportAnimHtml sockPath htmlPath mTitle spec frameCount frameAt = do
  let mdvaPath = companionMdvaPath htmlPath
  mdvaRes <- exportAnimMdva sockPath mdvaPath spec frameCount frameAt
  case mdvaRes of
    Left err -> pure (Left err)
    Right report -> do
      wrapRes <- wrapMdvaHtml mdvaPath htmlPath mTitle
      case wrapRes of
        Left err -> pure (Left err)
        Right () -> pure (Right report)

reportDrawError :: FilePath -> Either IOException (Either C.DrawError a) -> IO a
reportDrawError sock ioRes = case ioRes of
  Left ioErr -> do
    hPutStrLn stderr ("MathDraw.Lab connection/IO error on socket " ++ sock ++ ": " ++ show ioErr)
    exitFailure
  Right (Right val) -> pure val
  Right (Left (C.DrawError code msg)) -> do
    if "LAB_" `isPrefixOf` code || "INVALID_" `isPrefixOf` code
      then hPutStrLn stderr ("MathDraw.Lab validation error [" ++ code ++ "]: " ++ msg)
      else hPutStrLn stderr ("MathDraw.Lab RPC error [" ++ code ++ "] (execution phase, exact operator location unknown): " ++ msg)
    exitFailure

runFigure :: FilePath -> Maybe FilePath -> Figure -> IO ()
runFigure outPath mSvgPath fig = do
  sock <- daemonSocketFromEnv
  ioRes <- try $ case mSvgPath of
    Nothing      -> exportFigure sock outPath fig
    Just svgPath -> exportFigureBoth sock outPath svgPath fig
  reportDrawError sock ioRes

runAnimHtml :: FilePath -> Maybe String -> C.MdvaSpec -> Int -> (Int -> Figure) -> IO C.AnimReport
runAnimHtml htmlPath mTitle spec frameCount frameAt = do
  sock <- daemonSocketFromEnv
  ioRes <- try (exportAnimHtml sock htmlPath mTitle spec frameCount frameAt)
  reportDrawError sock ioRes
