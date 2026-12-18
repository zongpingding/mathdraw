module MathDraw.Core.Session
  ( rpcDraw
  , runMathDraw
  , withScope
  ) where

import Control.Exception (bracket, finally, mask, onException)
import System.IO.Error (tryIOError)
import MathDraw.Core.Types
import MathDraw.Core.Wire (parseResponse)
import MathDraw.Wire.Client (callRpc, closeDaemon, connectDaemon)
import MathDraw.Wire.MsgPack (MpVal (..))

rpcDraw :: MpVal -> ([(String, MpVal)] -> Either String a) -> Draw a
rpcDraw req parseOk = Draw $ \conn -> do
  raw <- tryIOError (callRpc conn req)
  pure $ case raw of
    Left e -> Left (DrawError "WIRE_ERR" (show e))
    Right (Left wireErr) -> Left (DrawError "WIRE_ERR" wireErr)
    Right (Right mpVal) -> parseResponse DrawError mpVal parseOk

runMathDraw :: FilePath -> Draw a -> IO (Either DrawError a)
runMathDraw sockPath action =
  bracket
    (connectDaemon sockPath)
    (\conn -> tryIOError (callRpc conn (MpMap [("op", MpStr "EndSession")]))
              `finally` closeDaemon conn)
    (unDraw (requireProtocol >> action))

requireProtocol :: Draw ()
requireProtocol = Draw $ \conn -> do
  let request = MpMap [("op", MpStr "RequireProtocol"), ("version", MpUInt 3)]
  result <- unDraw (rpcDraw request (const (Right ()))) conn
  pure $ case result of
    Left (DrawError "DECODE_ERROR" _) ->
      Left (DrawError "PROTOCOL_MISMATCH" "Rebuild mathdraw-daemon and the Haskell client together")
    _ -> result

withScope :: Draw a -> Draw a
withScope action = Draw $ \conn -> mask $ \restore -> do
  beginRes <- unDraw (rpcDraw (MpMap [("op", MpStr "BeginScope")]) (const (Right ()))) conn
  case beginRes of
    Left err -> pure (Left err)
    Right () -> do
      let endScope = unDraw (rpcDraw (MpMap [("op", MpStr "EndScope")]) (const (Right ()))) conn
      res <- restore (unDraw action conn) `onException` endScope
      endRes <- endScope
      pure $ case (res, endRes) of
        (Left primaryErr, _)       -> Left primaryErr
        (Right _, Left cleanupErr) -> Left cleanupErr
        (Right val, Right ())      -> Right val
