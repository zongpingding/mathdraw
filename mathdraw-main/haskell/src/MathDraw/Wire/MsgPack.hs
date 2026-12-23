module MathDraw.Wire.MsgPack
  ( MpVal (..)
  , encodeMp
  , decodeMp
  , lookupKey
  , expectUInt
  , expectDouble
  , expectStr
  , expectMap
  ) where

import Data.Bits (shiftL, shiftR, (.&.), (.|.))
import qualified Data.ByteString as BS
import Data.Char (chr, ord)
import Data.Word (Word32, Word64, Word8)
import GHC.Float (castDoubleToWord64, castWord64ToDouble)

-- Minimal MessagePack value representation in pure Haskell2010.
data MpVal
  = MpNil
  | MpBool Bool
  | MpUInt Word64
  | MpInt Int
  | MpFloat Double
  | MpBin BS.ByteString
  | MpStr String
  | MpArr [MpVal]
  | MpMap [(String, MpVal)]
  deriving (Show, Eq)

be16 :: Int -> [Word8]
be16 n = [fromIntegral (shiftR n 8 .&. 0xff), fromIntegral (n .&. 0xff)]

be32 :: Word32 -> [Word8]
be32 n =
  [ fromIntegral (shiftR n 24 .&. 0xff)
  , fromIntegral (shiftR n 16 .&. 0xff)
  , fromIntegral (shiftR n 8 .&. 0xff)
  , fromIntegral (n .&. 0xff)
  ]

be64 :: Word64 -> [Word8]
be64 n =
  [ fromIntegral (shiftR n 56 .&. 0xff)
  , fromIntegral (shiftR n 48 .&. 0xff)
  , fromIntegral (shiftR n 40 .&. 0xff)
  , fromIntegral (shiftR n 32 .&. 0xff)
  , fromIntegral (shiftR n 24 .&. 0xff)
  , fromIntegral (shiftR n 16 .&. 0xff)
  , fromIntegral (shiftR n 8 .&. 0xff)
  , fromIntegral (n .&. 0xff)
  ]

encodeUInt :: Word64 -> BS.ByteString
encodeUInt n
  | n <= 0x7f       = BS.singleton (fromIntegral n)
  | n <= 0xff       = BS.pack [0xcc, fromIntegral n]
  | n <= 0xffff     = BS.pack (0xcd : be16 (fromIntegral n))
  | n <= 0xffffffff = BS.pack (0xce : be32 (fromIntegral n))
  | otherwise       = BS.pack (0xcf : be64 n)

encodeInt :: Int -> BS.ByteString
encodeInt n
  | n >= 0    = encodeUInt (fromIntegral n)
  | n >= -32  = BS.singleton (fromIntegral (0x100 + n))
  | otherwise = BS.pack (0xd3 : be64 (fromIntegral n))

encodeUtf8Char :: Char -> [Word8]
encodeUtf8Char c =
  let cp = ord c
  in if cp <= 0x7f
       then [fromIntegral cp]
       else if cp <= 0x7ff
         then [ fromIntegral (0xc0 .|. shiftR cp 6)
              , fromIntegral (0x80 .|. (cp .&. 0x3f))
              ]
         else if cp <= 0xffff
           then [ fromIntegral (0xe0 .|. shiftR cp 12)
                , fromIntegral (0x80 .|. (shiftR cp 6 .&. 0x3f))
                , fromIntegral (0x80 .|. (cp .&. 0x3f))
                ]
           else [ fromIntegral (0xf0 .|. shiftR cp 18)
                , fromIntegral (0x80 .|. (shiftR cp 12 .&. 0x3f))
                , fromIntegral (0x80 .|. (shiftR cp 6 .&. 0x3f))
                , fromIntegral (0x80 .|. (cp .&. 0x3f))
                ]

encodeUtf8 :: String -> BS.ByteString
encodeUtf8 = BS.pack . concatMap encodeUtf8Char

decodeUtf8Bytes :: [Word8] -> Either String String
decodeUtf8Bytes [] = Right []
decodeUtf8Bytes (b0 : rest)
  | b0 <= 0x7f = fmap (chr (fromIntegral b0) :) (decodeUtf8Bytes rest)
  | b0 >= 0xc2 && b0 <= 0xdf = case rest of
      (b1 : r) | (b1 .&. 0xc0) == 0x80 ->
        let cp = shiftL (fromIntegral (b0 .&. 0x1f)) 6 .|. fromIntegral (b1 .&. 0x3f)
        in fmap (chr cp :) (decodeUtf8Bytes r)
      _ -> Left "invalid 2-byte UTF-8 sequence"
  | b0 >= 0xe0 && b0 <= 0xef = case rest of
      (b1 : b2 : r) | (b1 .&. 0xc0) == 0x80 && (b2 .&. 0xc0) == 0x80 ->
        let cp = shiftL (fromIntegral (b0 .&. 0x0f)) 12
                 .|. shiftL (fromIntegral (b1 .&. 0x3f)) 6
                 .|. fromIntegral (b2 .&. 0x3f)
        in fmap (chr cp :) (decodeUtf8Bytes r)
      _ -> Left "invalid 3-byte UTF-8 sequence"
  | b0 >= 0xf0 && b0 <= 0xf4 = case rest of
      (b1 : b2 : b3 : r) | (b1 .&. 0xc0) == 0x80 && (b2 .&. 0xc0) == 0x80 && (b3 .&. 0xc0) == 0x80 ->
        let cp = shiftL (fromIntegral (b0 .&. 0x07)) 18
                 .|. shiftL (fromIntegral (b1 .&. 0x3f)) 12
                 .|. shiftL (fromIntegral (b2 .&. 0x3f)) 6
                 .|. fromIntegral (b3 .&. 0x3f)
        in fmap (chr cp :) (decodeUtf8Bytes r)
      _ -> Left "invalid 4-byte UTF-8 sequence"
  | otherwise = Left ("invalid UTF-8 lead byte: " ++ show b0)

encodeStr :: String -> BS.ByteString
encodeStr s =
  let raw = encodeUtf8 s
      len = BS.length raw
      hdr
        | len <= 31    = BS.singleton (fromIntegral (0xa0 + len))
        | len <= 255   = BS.pack [0xd9, fromIntegral len]
        | len <= 65535 = BS.pack (0xda : be16 len)
        | otherwise    = BS.pack (0xdb : be32 (fromIntegral len))
  in BS.append hdr raw

encodeArr :: [MpVal] -> BS.ByteString
encodeArr xs =
  let len = length xs
      hdr
        | len <= 15    = BS.singleton (fromIntegral (0x90 + len))
        | len <= 65535 = BS.pack (0xdc : be16 len)
        | otherwise    = BS.pack (0xdd : be32 (fromIntegral len))
  in BS.concat (hdr : map encodeMp xs)

encodeMap :: [(String, MpVal)] -> BS.ByteString
encodeMap kvs =
  let len = length kvs
      hdr
        | len <= 15    = BS.singleton (fromIntegral (0x80 + len))
        | len <= 65535 = BS.pack (0xde : be16 len)
        | otherwise    = BS.pack (0xdf : be32 (fromIntegral len))
      encPair (k, v) = BS.append (encodeStr k) (encodeMp v)
  in BS.concat (hdr : map encPair kvs)

encodeMp :: MpVal -> BS.ByteString
encodeMp val = case val of
  MpBin raw  -> BS.append (BS.pack (0xc6 : be32 (fromIntegral (BS.length raw)))) raw
  MpNil      -> BS.singleton 0xc0
  MpBool b   -> BS.singleton (if b then 0xc3 else 0xc2)
  MpUInt n   -> encodeUInt n
  MpInt n    -> encodeInt n
  MpFloat d  -> BS.pack (0xcb : be64 (castDoubleToWord64 d))
  MpStr s    -> encodeStr s
  MpArr xs   -> encodeArr xs
  MpMap kvs  -> encodeMap kvs

takeBytes :: Int -> BS.ByteString -> Either String (BS.ByteString, BS.ByteString)
takeBytes n bs
  | BS.length bs < n = Left "unexpected EOF while decoding MessagePack"
  | otherwise        = Right (BS.splitAt n bs)

readU16 :: BS.ByteString -> Either String (Int, BS.ByteString)
readU16 bs = do
  (h, rest) <- takeBytes 2 bs
  let b0 = fromIntegral (BS.index h 0) :: Int
      b1 = fromIntegral (BS.index h 1) :: Int
  Right (shiftL b0 8 .|. b1, rest)

readU32 :: BS.ByteString -> Either String (Word32, BS.ByteString)
readU32 bs = do
  (h, rest) <- takeBytes 4 bs
  let b i = fromIntegral (BS.index h i) :: Word32
      v = shiftL (b 0) 24 .|. shiftL (b 1) 16 .|. shiftL (b 2) 8 .|. b 3
  Right (v, rest)

readU64 :: BS.ByteString -> Either String (Word64, BS.ByteString)
readU64 bs = do
  (h, rest) <- takeBytes 8 bs
  let b i = fromIntegral (BS.index h i) :: Word64
      v = shiftL (b 0) 56 .|. shiftL (b 1) 48 .|. shiftL (b 2) 40 .|. shiftL (b 3) 32
          .|. shiftL (b 4) 24 .|. shiftL (b 5) 16 .|. shiftL (b 6) 8 .|. b 7
  Right (v, rest)

decodeBin :: Integral a => a -> BS.ByteString -> Either String (MpVal, BS.ByteString)
decodeBin n bs = do
  (raw, rest) <- takeBytes (fromIntegral n) bs
  Right (MpBin raw, rest)

decodeStrLen :: Int -> BS.ByteString -> Either String (MpVal, BS.ByteString)
decodeStrLen n bs = do
  (raw, rest) <- takeBytes n bs
  str <- decodeUtf8Bytes (BS.unpack raw)
  Right (MpStr str, rest)

decodeArrItems :: Int -> BS.ByteString -> Either String ([MpVal], BS.ByteString)
decodeArrItems 0 bs = Right ([], bs)
decodeArrItems n bs = do
  (x, rest1) <- decodeOne bs
  (xs, rest2) <- decodeArrItems (n - 1) rest1
  Right (x : xs, rest2)

decodeArrLen :: Int -> BS.ByteString -> Either String (MpVal, BS.ByteString)
decodeArrLen n bs = do
  (xs, rest) <- decodeArrItems n bs
  Right (MpArr xs, rest)

decodeMapItems :: Int -> BS.ByteString -> Either String ([(String, MpVal)], BS.ByteString)
decodeMapItems 0 bs = Right ([], bs)
decodeMapItems n bs = do
  (kVal, rest1) <- decodeOne bs
  k <- expectStr kVal
  (v, rest2) <- decodeOne rest1
  (kvs, rest3) <- decodeMapItems (n - 1) rest2
  Right ((k, v) : kvs, rest3)

decodeMapLen :: Int -> BS.ByteString -> Either String (MpVal, BS.ByteString)
decodeMapLen n bs = do
  (kvs, rest) <- decodeMapItems n bs
  Right (MpMap kvs, rest)

decodeTag :: Word8 -> BS.ByteString -> Either String (MpVal, BS.ByteString)
decodeTag tag rest
  | tag <= 0x7f               = Right (MpUInt (fromIntegral tag), rest)
  | tag >= 0x80 && tag <= 0x8f = decodeMapLen (fromIntegral (tag .&. 0x0f)) rest
  | tag >= 0x90 && tag <= 0x9f = decodeArrLen (fromIntegral (tag .&. 0x0f)) rest
  | tag >= 0xa0 && tag <= 0xbf = decodeStrLen (fromIntegral (tag .&. 0x1f)) rest
  | tag >= 0xe0               = Right (MpInt (fromIntegral tag - 256), rest)
  | tag == 0xc0               = Right (MpNil, rest)
  | tag == 0xc2               = Right (MpBool False, rest)
  | tag == 0xc3               = Right (MpBool True, rest)
  | tag == 0xcb               = do (w, r) <- readU64 rest; Right (MpFloat (castWord64ToDouble w), r)
  | tag == 0xc4               = do (h, r) <- takeBytes 1 rest; decodeBin (BS.index h 0) r
  | tag == 0xc5               = do (n, r) <- readU16 rest; decodeBin n r
  | tag == 0xc6               = do (n, r) <- readU32 rest; decodeBin n r
  | tag == 0xcc               = do (h, r) <- takeBytes 1 rest; Right (MpUInt (fromIntegral (BS.index h 0)), r)
  | tag == 0xcd               = do (n, r) <- readU16 rest; Right (MpUInt (fromIntegral n), r)
  | tag == 0xce               = do (n, r) <- readU32 rest; Right (MpUInt (fromIntegral n), r)
  | tag == 0xcf               = do (n, r) <- readU64 rest; Right (MpUInt n, r)
  | tag == 0xd9               = do (h, r) <- takeBytes 1 rest; decodeStrLen (fromIntegral (BS.index h 0)) r
  | tag == 0xda               = do (n, r) <- readU16 rest; decodeStrLen n r
  | tag == 0xdb               = do (n, r) <- readU32 rest; decodeStrLen (fromIntegral n) r
  | tag == 0xdc               = do (n, r) <- readU16 rest; decodeArrLen n r
  | tag == 0xde               = do (n, r) <- readU16 rest; decodeMapLen n r
  | otherwise                 = Left ("unsupported MessagePack tag: " ++ show tag)

decodeOne :: BS.ByteString -> Either String (MpVal, BS.ByteString)
decodeOne bs = do
  (h, rest) <- takeBytes 1 bs
  decodeTag (BS.index h 0) rest

decodeMp :: BS.ByteString -> Either String MpVal
decodeMp bs = do
  (val, _) <- decodeOne bs
  Right val

lookupKey :: String -> [(String, MpVal)] -> Either String MpVal
lookupKey key kvs = case lookup key kvs of
  Just v  -> Right v
  Nothing -> Left ("missing MessagePack map key: " ++ key)

expectUInt :: MpVal -> Either String Word64
expectUInt val = case val of
  MpUInt n -> Right n
  MpInt n | n >= 0 -> Right (fromIntegral n)
  _ -> Left ("expected unsigned int, got: " ++ show val)

expectDouble :: MpVal -> Either String Double
expectDouble val = case val of
  MpFloat d -> Right d
  MpUInt n  -> Right (fromIntegral n)
  MpInt n   -> Right (fromIntegral n)
  _ -> Left ("expected float, got: " ++ show val)

expectStr :: MpVal -> Either String String
expectStr val = case val of
  MpStr s -> Right s
  _ -> Left ("expected string, got: " ++ show val)

expectMap :: MpVal -> Either String [(String, MpVal)]
expectMap val = case val of
  MpMap kvs -> Right kvs
  _ -> Left ("expected map, got: " ++ show val)
