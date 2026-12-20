-- IO session runner and PDF/SVG shipout helpers (not re-exported from MathDraw.Lab).
-- Distinguishes connection/IO exceptions from DrawError and preserves downstream RPC codes.
module MathDraw.Lab.Runner
  ( daemonSocketFromEnv
  , exportFigure
  , exportFigureBoth
  , runFigure
  ) where

import Control.Monad (void)
import Control.Exception (IOException, try)
import Data.List (isPrefixOf, isSuffixOf)
import qualified MathDraw.Core as C
import MathDraw.Lab.Base (Figure)
import System.Environment (lookupEnv)
import System.Exit (exitFailure)
import System.IO (hPutStrLn, stderr)

daemonSocketFromEnv :: IO FilePath
daemonSocketFromEnv = do
  mSock <- lookupEnv "MATHDRAW_SOCKET"
  pure (maybe "/tmp/mathdraw-daemon.sock" id mSock)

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

runFigure :: FilePath -> Maybe FilePath -> Figure -> IO ()
runFigure outPath mSvgPath fig = do
  sock <- daemonSocketFromEnv
  ioRes <- try $ case mSvgPath of
    Nothing      -> exportFigure sock outPath fig
    Just svgPath -> exportFigureBoth sock outPath svgPath fig
  case ioRes of
    Left ioErr -> do
      hPutStrLn stderr ("MathDraw.Lab connection/IO error on socket " ++ sock ++ ": " ++ show (ioErr :: IOException))
      exitFailure
    Right (Right ()) -> pure ()
    Right (Left (C.DrawError code msg)) -> do
      if "LAB_" `isPrefixOf` code || "INVALID_" `isPrefixOf` code
        then hPutStrLn stderr ("MathDraw.Lab validation error [" ++ code ++ "]: " ++ msg)
        else hPutStrLn stderr ("MathDraw.Lab RPC error [" ++ code ++ "] (execution phase, exact operator location unknown): " ++ msg)
      exitFailure
