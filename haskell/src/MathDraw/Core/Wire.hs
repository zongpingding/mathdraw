module MathDraw.Core.Wire
  ( expectArr
  , decodePoint2
  , decodePoint3
  , decodePointList
  , decodeBranches
  , decodeSingularities
  , decodeRpcError
  , mapWireErr
  , parseResponse
  ) where

import MathDraw.Wire.MsgPack
  ( MpVal (..)
  , expectDouble
  , expectMap
  , expectStr
  , lookupKey
  )

expectArr :: MpVal -> Either String [MpVal]
expectArr (MpArr xs) = Right xs
expectArr _          = Left "expected msgpack array"

decodePoint2 :: MpVal -> Either String (Double, Double)
decodePoint2 val = do
  xs <- expectArr val
  case xs of
    [a, b] -> do
      x <- expectDouble a
      y <- expectDouble b
      Right (x, y)
    _ -> Left "expected 2-element point array"

decodePoint3 :: MpVal -> Either String (Double, Double, Double)
decodePoint3 val = do
  xs <- expectArr val
  case xs of
    [a, b, c] -> do
      x <- expectDouble a
      y <- expectDouble b
      z <- expectDouble c
      Right (x, y, z)
    _ -> Left "expected 3-element point array"

decodePointList :: MpVal -> Either String [(Double, Double, Double)]
decodePointList val = do
  xs <- expectArr val
  mapM decodePoint3 xs

decodeBranches :: [(String, MpVal)] -> Either String [[(Double, Double, Double)]]
decodeBranches kvs = do
  raw <- lookupKey "branches" kvs
  arr <- expectArr raw
  mapM decodePointList arr

decodeSingularities :: [(String, MpVal)] -> Either String [(Double, Double, Double)]
decodeSingularities kvs = do
  raw <- lookupKey "singularities" kvs
  decodePointList raw

decodeRpcError :: [(String, MpVal)] -> (String, String)
decodeRpcError kvs = case lookupKey "error" kvs >>= expectMap of
  Right errMap ->
    let code = either (const "ENGINE_ERR") id (lookupKey "code" errMap >>= expectStr)
        msg  = either (const "unknown error") id (lookupKey "message" errMap >>= expectStr)
    in (code, msg)
  Left e -> ("WIRE_ERR", e)

mapWireErr :: (String -> String -> e) -> Either String a -> Either e a
mapWireErr mkErr (Left e)  = Left (mkErr "DECODE_ERR" e)
mapWireErr _     (Right x) = Right x

parseResponse
  :: (String -> String -> e)
  -> MpVal
  -> ([(String, MpVal)] -> Either String a)
  -> Either e a
parseResponse mkErr mpVal parseOk = do
  kvs <- mapWireErr mkErr (expectMap mpVal)
  status <- mapWireErr mkErr (lookupKey "status" kvs >>= expectStr)
  if status == "Err"
    then let (c, m) = decodeRpcError kvs in Left (mkErr c m)
    else mapWireErr mkErr (parseOk kvs)
