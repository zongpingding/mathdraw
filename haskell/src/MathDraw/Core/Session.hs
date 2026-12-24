module MathDraw.Core.Session
  ( Session
  , rpcDraw
  , withSession
  , runInSession
  , runMathDraw
  , withScope
  , boxResources
  , meshResource
  , regionResource
  , wrappedResource
  , assetResource
  , pdfDocResource
  , preparedResource
  ) where

import Control.Exception (bracket, finally, mask, onException)
import Data.List (group, sort)
import MathDraw.Core.Layout (Box2D (..))
import System.IO.Error (tryIOError)
import MathDraw.Core.Types
import MathDraw.Core.Wire (parseResponse)
import MathDraw.Wire.Client (EngineConn, callRpc, closeDaemon, connectDaemon)
import MathDraw.Wire.MsgPack (MpVal (..))

rpcDraw :: MpVal -> ([(String, MpVal)] -> Either String a) -> Draw a
rpcDraw req parseOk = Draw $ \conn -> do
  raw <- tryIOError (callRpc conn req)
  pure $ case raw of
    Left e -> Left (DrawError "WIRE_ERR" (show e))
    Right (Left wireErr) -> Left (DrawError "WIRE_ERR" wireErr)
    Right (Right mpVal) -> parseResponse DrawError mpVal parseOk

newtype Session = Session EngineConn

withSession :: FilePath -> (Session -> IO (Either DrawError a)) -> IO (Either DrawError a)
withSession sockPath body =
  bracket
    (connectDaemon sockPath)
    (\conn -> tryIOError (callRpc conn (MpMap [("op", MpStr "EndSession")]))
              `finally` closeDaemon conn)
    (\conn -> do
      proto <- unDraw requireProtocol conn
      case proto of
        Left err -> pure (Left err)
        Right () -> body (Session conn))

runInSession :: Session -> Draw a -> IO (Either DrawError a)
runInSession (Session conn) action = unDraw action conn

runMathDraw :: FilePath -> Draw a -> IO (Either DrawError a)
runMathDraw sockPath action = withSession sockPath (\sess -> runInSession sess action)

requireProtocol :: Draw ()
requireProtocol = Draw $ \conn -> do
  let request = MpMap [("op", MpStr "RequireProtocol"), ("version", MpUInt 11)]
  result <- unDraw (rpcDraw request (const (Right ()))) conn
  pure $ case result of
    Left (DrawError "DECODE_ERROR" _) ->
      Left (DrawError "PROTOCOL_MISMATCH" "Rebuild mathdraw-daemon and the Haskell client together")
    _ -> result

withScope :: ScopeExit a -> Draw a -> Draw a
withScope policy action = Draw $ \conn -> mask $ \restore -> do
  let runScope fields = unDraw (rpcDraw (MpMap fields) (const (Right ()))) conn
      closeOnWire result = case result of
        Left (DrawError "WIRE_ERR" _) -> closeDaemon conn >> pure result
        _ -> pure result
      finish refs = (runScope [("op", MpStr "EndScope"), ("transfer", MpArr (map encode refs))]
        >>= closeOnWire) `onException` closeDaemon conn
      encode (ResourceRef ident) = MpUInt ident
      resources val = case policy of
        ReleaseAll -> []
        TransferToParent select -> select val
  beginRes <- (runScope [("op", MpStr "BeginScope")] >>= closeOnWire) `onException` closeDaemon conn
  case beginRes of
    Left err -> pure (Left err)
    Right () -> do
      res <- restore (unDraw action conn) `onException` closeDaemon conn
      case res of
        Left primaryErr -> finish [] >> pure (Left primaryErr)
        Right val -> fmap (fmap (const val)) (finish (resources val))

boxResources :: Box2D -> [ResourceRef]
boxResources = map head . group . sort . panels
  where
    panels (Panel2D ident _ _) = [ResourceRef ident]
    panels (HCat2D cs) = concatMap panels cs
    panels (VCat2D cs) = concatMap panels cs
    panels (StrutX2D _) = []
    panels (StrutY2D _) = []

meshResource :: Mesh3D -> ResourceRef
meshResource = ResourceRef . meshHandle

regionResource :: Region2 -> ResourceRef
regionResource = ResourceRef . regionHandle

wrappedResource :: Wrapped3D -> ResourceRef
wrappedResource = ResourceRef . wrappedHandle

assetResource :: Asset2D -> ResourceRef
assetResource = ResourceRef . assetHandle

pdfDocResource :: PdfDoc -> ResourceRef
pdfDocResource = ResourceRef . pdfDocHandle

preparedResource :: PreparedScene -> ResourceRef
preparedResource (PreparedScene ident _) = ResourceRef ident
