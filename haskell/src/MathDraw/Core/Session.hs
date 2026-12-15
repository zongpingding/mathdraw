module MathDraw.Core.Session where

import Control.Exception (bracket, finally)
import System.Environment (lookupEnv)
import MathDraw.Core.Types
import MathDraw.Core.Wire (parseResponse)
import MathDraw.Wire.Client (callRpc, closeDaemon, connectDaemon)
import MathDraw.Wire.MsgPack (MpVal (..))


rpcDraw :: MpVal -> ([(String, MpVal)] -> Either String a) -> Draw a
rpcDraw req parseOk = Draw $ \conn -> do
  raw <- callRpc conn req
  pure $ case raw of
    Left wireErr -> Left (DrawError "WIRE_ERR" wireErr)
    Right mpVal  -> parseResponse DrawError mpVal parseOk


runMathDraw :: FilePath -> Draw a -> IO (Either DrawError a)
runMathDraw sockPath action =
  bracket
    (connectDaemon sockPath)
    (\conn -> callRpc conn (MpMap [("op", MpStr "EndSession")])
              `finally` closeDaemon conn)
    (unDraw (requireProtocol >> action))

requireProtocol :: Draw ()
requireProtocol = Draw $ \conn -> do
  let request = MpMap [("op", MpStr "RequireProtocol"), ("version", MpUInt 2)]
  result <- unDraw (rpcDraw request (const (Right ()))) conn
  pure $ case result of
    Left (DrawError "DECODE_ERROR" _) ->
      Left (DrawError "PROTOCOL_MISMATCH" "Rebuild mathdraw-daemon and the Haskell client together")
    _ -> result

-- Connects using MATHDRAW_SOCKET env var or the default /tmp/mathdraw-daemon.sock.
runMathDrawDefault :: Draw a -> IO (Either DrawError a)
runMathDrawDefault action = do
  mSock <- lookupEnv "MATHDRAW_SOCKET"
  let sockPath = maybe "/tmp/mathdraw-daemon.sock" id mSock
  runMathDraw sockPath action
