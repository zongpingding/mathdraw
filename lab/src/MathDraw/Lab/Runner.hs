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
  , exportAnimMdvaPar
  , exportAnimMdvaParWith
  , exportAnimHtml
  , exportAnimHtmlPar
  , exportAnimHtmlParWith
  , runAnimHtml
  , runAnimHtmlPar
  , runAnimHtmlParWith
  ) where

import Control.Concurrent
  ( MVar
  , forkIO
  , getNumCapabilities
  , modifyMVar
  , modifyMVar_
  , newEmptyMVar
  , newMVar
  , putMVar
  , readMVar
  , takeMVar
  )
import Control.Exception (IOException, SomeException, finally, onException, try)
import Control.Monad (replicateM, void)
import Data.List (isPrefixOf, isSuffixOf)
import Data.Word (Word64)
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

-- Streams N frames sequentially to an MDVA v1.1 container over a daemon session.
exportAnimMdva
  :: FilePath
  -> FilePath
  -> C.MdvaSpec
  -> Int
  -> (Int -> Figure)
  -> IO (Either C.DrawError C.AnimReport)
exportAnimMdva sockPath mdvaPath spec frameCount frameAt =
  C.runMathDraw sockPath (C.shipoutMdva mdvaPath spec frameCount frameAt)

recordFirstError :: MVar (Maybe C.DrawError) -> C.DrawError -> IO ()
recordFirstError errVar err =
  modifyMVar_ errVar $ \cur -> pure $ case cur of
    Nothing -> Just err
    Just _  -> cur

runSequentialWith
  :: C.Session
  -> Word64
  -> Int
  -> C.Draw a
  -> (a -> Int -> Figure)
  -> IO (Either C.DrawError C.AnimReport)
runSequentialWith coord animId frameCount initDraw frameAt = do
  let abortBestEffort = void (C.runInSession coord (C.abortAnim animId))
  initRes <- C.runInSession coord initDraw `onException` abortBestEffort
  case initRes of
    Left err -> abortBestEffort >> pure (Left err)
    Right st -> do
      pushed <- go st 0 `onException` abortBestEffort
      case pushed of
        Left err -> abortBestEffort >> pure (Left err)
        Right () -> C.runInSession coord (C.finishAnim animId) `onException` abortBestEffort
  where
    go st k
      | k >= frameCount = pure (Right ())
      | otherwise = do
          r <- C.runInSession coord (C.withScope C.ReleaseAll (frameAt st k >>= C.pushAnimFrame animId k))
          case r of
            Left err -> pure (Left err)
            Right () -> go st (k + 1)

runWorker
  :: FilePath
  -> Word64
  -> Int
  -> MVar Int
  -> MVar (Maybe C.DrawError)
  -> C.Draw a
  -> (a -> Int -> Figure)
  -> IO ()
runWorker sockPath animId frameCount nextIdx errVar initDraw frameAt = do
  res <- try $ C.withSession sockPath $ \ws -> do
    initRes <- C.runInSession ws initDraw
    case initRes of
      Left err -> recordFirstError errVar err >> pure (Left err)
      Right st -> loop ws st >> pure (Right ())
  case res of
    Left exc ->
      recordFirstError errVar (C.DrawError "WORKER_EXCEPTION" (show (exc :: SomeException)))
    Right (Left err) ->
      recordFirstError errVar err
    Right (Right ()) ->
      pure ()
  where
    loop ws st = do
      mErr <- readMVar errVar
      case mErr of
        Just _  -> pure ()
        Nothing -> do
          mIdx <- modifyMVar nextIdx $ \i ->
            if i < frameCount
              then pure (i + 1, Just i)
              else pure (i, Nothing)
          case mIdx of
            Nothing -> pure ()
            Just k  -> do
              r <- C.runInSession ws (C.withScope C.ReleaseAll (frameAt st k >>= C.pushAnimFrame animId k))
              case r of
                Left err -> recordFirstError errVar err
                Right () -> loop ws st

-- Streams N frames in parallel across persistent daemon worker sessions with per-worker initDraw.
-- Preserves deterministic MDVA output via the daemon's frame-index reorder buffer.
exportAnimMdvaParWith
  :: FilePath
  -> FilePath
  -> C.MdvaSpec
  -> Int
  -> C.Draw a
  -> (a -> Int -> Figure)
  -> IO (Either C.DrawError C.AnimReport)
exportAnimMdvaParWith sockPath mdvaPath spec frameCount initDraw frameAt = do
  caps <- getNumCapabilities
  let workers = max 1 (min frameCount caps)
  C.withSession sockPath $ \coord -> do
    beg <- C.runInSession coord (C.beginAnim mdvaPath spec frameCount)
    case beg of
      Left err -> pure (Left err)
      Right animId
        | workers <= 1 ->
            runSequentialWith coord animId frameCount initDraw frameAt
        | otherwise -> do
            let abortBestEffort = void (C.runInSession coord (C.abortAnim animId))
            nextIdx <- newMVar 0
            errVar  <- newMVar Nothing
            doneVars <- replicateM workers newEmptyMVar
            mapM_ (\done -> void (forkIO (runWorker sockPath animId frameCount nextIdx errVar initDraw frameAt `finally` putMVar done ()))) doneVars
            mapM_ takeMVar doneVars `onException` abortBestEffort
            mErr <- readMVar errVar
            case mErr of
              Just err -> abortBestEffort >> pure (Left err)
              Nothing  -> C.runInSession coord (C.finishAnim animId) `onException` abortBestEffort

-- Streams N frames in parallel across persistent daemon worker sessions.
exportAnimMdvaPar
  :: FilePath
  -> FilePath
  -> C.MdvaSpec
  -> Int
  -> (Int -> Figure)
  -> IO (Either C.DrawError C.AnimReport)
exportAnimMdvaPar sockPath mdvaPath spec frameCount frameAt =
  exportAnimMdvaParWith sockPath mdvaPath spec frameCount (pure ()) (\() k -> frameAt k)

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

exportAnimHtmlParWith
  :: FilePath
  -> FilePath
  -> Maybe String
  -> C.MdvaSpec
  -> Int
  -> C.Draw a
  -> (a -> Int -> Figure)
  -> IO (Either C.DrawError C.AnimReport)
exportAnimHtmlParWith sockPath htmlPath mTitle spec frameCount initDraw frameAt = do
  let mdvaPath = companionMdvaPath htmlPath
  mdvaRes <- exportAnimMdvaParWith sockPath mdvaPath spec frameCount initDraw frameAt
  case mdvaRes of
    Left err -> pure (Left err)
    Right report -> do
      wrapRes <- wrapMdvaHtml mdvaPath htmlPath mTitle
      case wrapRes of
        Left err -> pure (Left err)
        Right () -> pure (Right report)

exportAnimHtmlPar
  :: FilePath
  -> FilePath
  -> Maybe String
  -> C.MdvaSpec
  -> Int
  -> (Int -> Figure)
  -> IO (Either C.DrawError C.AnimReport)
exportAnimHtmlPar sockPath htmlPath mTitle spec frameCount frameAt =
  exportAnimHtmlParWith sockPath htmlPath mTitle spec frameCount (pure ()) (\() k -> frameAt k)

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

runAnimHtmlPar :: FilePath -> Maybe String -> C.MdvaSpec -> Int -> (Int -> Figure) -> IO C.AnimReport
runAnimHtmlPar htmlPath mTitle spec frameCount frameAt = do
  sock <- daemonSocketFromEnv
  ioRes <- try (exportAnimHtmlPar sock htmlPath mTitle spec frameCount frameAt)
  reportDrawError sock ioRes

runAnimHtmlParWith
  :: FilePath
  -> Maybe String
  -> C.MdvaSpec
  -> Int
  -> C.Draw a
  -> (a -> Int -> Figure)
  -> IO C.AnimReport
runAnimHtmlParWith htmlPath mTitle spec frameCount initDraw frameAt = do
  sock <- daemonSocketFromEnv
  ioRes <- try (exportAnimHtmlParWith sock htmlPath mTitle spec frameCount initDraw frameAt)
  reportDrawError sock ioRes
