module MathDraw.Wire.Client
  ( EngineConn
  , connectDaemon
  , closeDaemon
  , callRpc
  ) where

import Control.Exception (bracketOnError, evaluate)
import GHC.Clock (getMonotonicTimeNSec)
import System.IO (hPutStrLn, stderr)
import System.Environment (lookupEnv)
import Data.Bits (shiftL, shiftR, (.&.), (.|.))
import qualified Data.ByteString as BS
import Data.Word (Word32)
import MathDraw.Wire.MsgPack (MpVal, decodeMp, encodeMp)
import Network.Socket
  ( Family (AF_UNIX)
  , SockAddr (SockAddrUnix)
  , Socket
  , SocketType (Stream)
  , close
  , connect
  , defaultProtocol
  , socket
  )
import qualified Network.Socket.ByteString as NSB

newtype EngineConn = EngineConn Socket

connectDaemon :: FilePath -> IO EngineConn
connectDaemon sockPath =
  bracketOnError (socket AF_UNIX Stream defaultProtocol) close $ \sock -> do
    connect sock (SockAddrUnix sockPath)
    pure (EngineConn sock)

closeDaemon :: EngineConn -> IO ()
closeDaemon (EngineConn sock) = close sock

encodeLenBe32 :: Int -> BS.ByteString
encodeLenBe32 len =
  let w = fromIntegral len :: Word32
  in BS.pack
       [ fromIntegral (shiftR w 24 .&. 0xff)
       , fromIntegral (shiftR w 16 .&. 0xff)
       , fromIntegral (shiftR w 8 .&. 0xff)
       , fromIntegral (w .&. 0xff)
       ]

decodeLenBe32 :: BS.ByteString -> Int
decodeLenBe32 bs =
  let b i = fromIntegral (BS.index bs i) :: Word32
      w = shiftL (b 0) 24 .|. shiftL (b 1) 16 .|. shiftL (b 2) 8 .|. b 3
  in fromIntegral w

recvExact :: Socket -> Int -> IO (Either String BS.ByteString)
recvExact _ 0 = pure (Right BS.empty)
recvExact sock remaining = go remaining []
  where
    go 0 acc = pure (Right (BS.concat (reverse acc)))
    go n acc = do
      chunk <- NSB.recv sock n
      if BS.null chunk
        then pure (Left "mathdraw-daemon closed connection unexpectedly")
        else go (n - BS.length chunk) (chunk : acc)

-- Sends one 4-byte length-prefixed MessagePack request and decodes the response.
callRpc :: EngineConn -> MpVal -> IO (Either String MpVal)
callRpc (EngineConn sock) req = do
  profile <- lookupEnv "MATHDRAW_PROFILE"
  start <- getMonotonicTimeNSec
  let payload = encodeMp req
      frame = BS.append (encodeLenBe32 (BS.length payload)) payload
  size <- evaluate (4 + BS.length payload)
  encoded <- getMonotonicTimeNSec
  if size > 4 + 256 * 1024 * 1024
    then pure (Left "Request exceeds the 256 MiB frame budget")
    else do
      NSB.sendAll sock frame
      hdrRes <- recvExact sock 4
      case hdrRes of
        Left err -> pure (Left err)
        Right hdr | decodeLenBe32 hdr > 256 * 1024 * 1024 -> pure (Left "Response exceeds 256 MiB")
        Right hdr -> do
          bodyRes <- recvExact sock (decodeLenBe32 hdr)
          case profile of
            Nothing -> pure ()
            Just _ -> do
              end <- getMonotonicTimeNSec
              hPutStrLn stderr ("profile frame_bytes=" ++ show size ++ " eval_encode_us=" ++
                                show ((encoded-start) `div` 1000) ++ " roundtrip_us=" ++ show ((end-encoded) `div` 1000))
          pure (bodyRes >>= decodeMp)
