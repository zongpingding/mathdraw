module MathDraw.Core.Text
  ( shapeText, glyphRunFromPositioned, glyphRunResource, glyphRunMetrics
  , glyphRunItems, assetGlyphRun, glyphOutline, glyphRunOutlines
  ) where

import Data.Char (isControl, isAscii, isAlpha, isAlphaNum)
import Data.List (nub, sort)
import MathDraw.Core.Encode (encPt2, encColor, encMaybe, parseAssetInfo)
import MathDraw.Core.Session (rpcDraw)
import MathDraw.Core.Types
import MathDraw.Core.Wire (expectArr, decodePoint2)
import MathDraw.Wire.MsgPack
import System.Directory (makeAbsolute)

type Fields = [(String, MpVal)]

finite :: Double -> Bool
finite x = not (isNaN x || isInfinite x)

validPoint :: Pt2 -> Bool
validPoint (x,y) = finite x && finite y

invalid :: String -> String -> Draw a
invalid code = drawError . DrawError code

validTags :: Int -> [(String,a)] -> Bool
validTags cap pairs = length pairs <= cap && nub tags == tags && all valid tags
  where
    tags = map fst pairs
    valid s = length s == 4 && head s /= ' ' && all (\c -> c >= ' ' && c <= '~') s

uint :: Int -> MpVal
uint = MpUInt . fromIntegral

u32 :: Int -> Bool
u32 i = i >= 0 && i <= 4294967295

withFont :: FontSpec -> (MpVal -> Draw a) -> Draw a
withFont (FontSpec src face axes) next
  | not (u32 face) = invalid "INVALID_FONT_FACE" "Invalid face index"
  | not (validTags 63 axes && all (finite . snd) axes) = invalid "INVALID_FONT_AXIS" "Invalid variation list"
  | otherwise = Draw $ \conn -> do
      path <- case src of
        BundledFont -> pure MpNil
        FontFile p -> MpStr <$> makeAbsolute p
      let axis (k,v) = MpArr [MpStr k, MpFloat v]
      unDraw (next (MpMap [("path",path), ("face_index",uint face), ("variations",MpArr (map axis axes))])) conn

validLanguage :: String -> Bool
validLanguage s = not (null s) && length s <= 63 && isAlpha (head s) && parts s
  where
    parts xs = let (a,b) = break (== '-') xs
               in not (null a) && length a <= 8 && all (\c -> isAscii c && isAlphaNum c) a
                  && (null b || parts (tail b))

validScript :: String -> Bool
validScript s = length s == 4 && all (\c -> isAscii c && isAlpha c) s

shapeText :: TextSpec -> String -> Draw GlyphRun
shapeText (TextSpec font (ShapingSpec features lang script dir) size) str
  | not (finite size && size > 0) = invalid "INVALID_TEXT_SIZE" "Expected a finite positive point size"
  | not (validTags 128 features && all (u32 . snd) features) = invalid "INVALID_FEATURE" "Invalid feature list"
  | not (maybe True validLanguage lang) = invalid "INVALID_LANGUAGE" "Invalid language tag"
  | not (maybe True validScript script) = invalid "INVALID_SCRIPT" "Invalid script tag"
  | length (take 65537 str) > 65536 = invalid "TEXT_LIMIT" "Single run exceeds 65536 characters"
  | otherwise = case break (\c -> isControl c || c == '\x2028' || c == '\x2029') str of
      (prefix,_:_) -> invalid "INVALID_TEXT" ("Control or line break at byte " ++ show (byteLength prefix))
      _ -> withFont font $ \f ->
        let feature (k,v) = MpArr [MpStr k, uint v]
            opts = MpMap [("features",MpArr (map feature features)), ("language",encMaybe MpStr lang)
                         ,("script",encMaybe MpStr script), ("direction",encMaybe (MpStr . show) dir)]
            spec = MpMap [("font",f), ("shaping",opts), ("size_pt",MpFloat size)]
        in rpcDraw (MpMap [("op",MpStr "ShapeText"), ("text_spec",spec), ("text",MpStr str)]) parseRun

byteLength :: String -> Int
byteLength = sum . map charBytes

charBytes :: Char -> Int
charBytes c | c < '\x80' = 1
            | c < '\x800' = 2
            | c < '\x10000' = 3
            | otherwise = 4

validMap :: Maybe TextMapping -> [PositionedGlyph] -> Bool
validMap Nothing items = all ((== Nothing) . glyphCluster) items
validMap (Just (TextMapping s)) items =
  case traverse glyphCluster items of
    Nothing -> False
    Just spans -> check 0 (scanl (+) 0 (map charBytes s)) (sort spans)
  where
    check n bs [] = bs == [n]
    check n bs ((a,b):rest) = a == n && a < b && take 1 remaining == [b]
                              && check b remaining (dropWhile (== (a,b)) rest)
      where remaining = dropWhile (< b) bs

validGid :: Int -> Bool
validGid g = g >= 0 && g <= 65535

validItem :: PositionedGlyph -> Bool
validItem (PositionedGlyph gid p v (GlyphTransform a b c d) off _ ident) =
  validGid gid && all validPoint [p,v,off] && finite det && det /= 0 && maybe True ((==32) . length) ident
  where det = a*d-b*c

encItem :: PositionedGlyph -> MpVal
encItem (PositionedGlyph gid p v (GlyphTransform a b c d) off range ident) =
  MpMap [("gid",uint gid), ("origin",encPt2 p), ("advance",encPt2 v), ("offset",encPt2 off)
        ,("transform",MpArr (map MpFloat [a,b,c,d]))
        ,("cluster",encMaybe (\(i,j) -> MpArr [uint i,uint j]) range)
        ,("font_id",encMaybe (MpArr . map (MpUInt . fromIntegral)) ident)]

glyphRunFromPositioned :: PositionedRunSpec -> [PositionedGlyph] -> Draw GlyphRun
glyphRunFromPositioned (PositionedRunSpec font size advance source) items
  | not (finite size && size > 0) = invalid "INVALID_TEXT_SIZE" "Expected a finite positive point size"
  | length (take 65537 items) > 65536 = invalid "TEXT_LIMIT" "Too many glyphs"
  | maybe False (\(TextMapping s) -> byteLength (take 262145 s) > 262144) source = invalid "TEXT_LIMIT" "Mapping too large"
  | not (validPoint advance) = invalid "INVALID_POSITION" "Invalid logical advance"
  | not (validMap source items) = invalid "INVALID_CLUSTER" "Inconsistent UTF-8 cluster mapping"
  | otherwise = case break (not . validItem) items of
      (prefix,g:_) -> invalid (if validGid (glyphId g) then "INVALID_POSITION" else "INVALID_GLYPH")
                         ("Invalid glyph at index " ++ show (length prefix))
      _ -> withFont font $ \f ->
        let spec = MpMap [("font",f), ("size_pt",MpFloat size), ("advance",encPt2 advance)
                         ,("text",encMaybe (\(TextMapping s) -> MpStr s) source)]
        in rpcDraw (MpMap [("op",MpStr "BuildPositionedGlyphRun"), ("spec",spec)
                          ,("items",MpArr (map encItem items))]) parseRun

glyphRunMetrics :: GlyphRun -> TextMetrics
glyphRunMetrics (GlyphRun _ m) = m

glyphRunResource :: GlyphRun -> ResourceRef
glyphRunResource (GlyphRun h _) = ResourceRef h

glyphRunItems :: GlyphRun -> Draw [PositionedGlyph]
glyphRunItems (GlyphRun h _) = rpcDraw (MpMap [("op",MpStr "GetGlyphRunItems"),("run",MpUInt h)]) $
  \fields -> lookupKey "items" fields >>= expectArr >>= mapM parseItem

assetGlyphRun :: Color -> GlyphRun -> Draw Asset2D
assetGlyphRun col@(Color r g b a) (GlyphRun h _)
  | not (all finite [r,g,b,a]) = invalid "INVALID_COLOR" "Expected finite components"
  | otherwise = rpcDraw (MpMap [("op",MpStr "BuildGlyphRunAsset"),("run",MpUInt h),("color",encColor col)]) parseAssetInfo

glyphOutline :: FontSpec -> GlyphId -> Draw [PathCmd]
glyphOutline font gid
  | not (validGid gid) = invalid "INVALID_GLYPH" "GID out of range"
  | otherwise = withFont font $ \f ->
      rpcDraw (MpMap [("op",MpStr "GetGlyphOutline"),("font",f),("gid",uint gid)]) $ \fields -> do
        paths <- parsePaths fields
        case paths of
          [p] -> Right p
          _ -> Left "Expected a single glyph outline"

glyphRunOutlines :: GlyphRun -> Draw [[PathCmd]]
glyphRunOutlines (GlyphRun h _) = rpcDraw (MpMap [("op",MpStr "GetRunOutlines"),("run",MpUInt h)]) parsePaths

optional :: (MpVal -> Either String a) -> MpVal -> Either String (Maybe a)
optional _ MpNil = Right Nothing
optional f v = Just <$> f v

four :: MpVal -> Either String (Double,Double,Double,Double)
four v = do
  xs <- expectArr v >>= mapM expectDouble
  case xs of
    [a,b,c,d] -> Right (a,b,c,d)
    _ -> Left "Expected four components"

parseRun :: Fields -> Either String GlyphRun
parseRun fields = do
  h <- lookupKey "handle" fields >>= expectUInt
  m <- lookupKey "metrics" fields >>= expectMap
  let number k = lookupKey k m >>= expectDouble
  GlyphRun h <$> (TextMetrics <$> (lookupKey "advance" m >>= decodePoint2)
                 <*> (lookupKey "ink" m >>= optional four)
                 <*> number "ascent" <*> number "descent" <*> number "line_gap"
                 <*> (lookupKey "baseline" m >>= decodePoint2))

parseItem :: MpVal -> Either String PositionedGlyph
parseItem val = do
  m <- expectMap val
  let pt k = lookupKey k m >>= decodePoint2
      range v = do
        xs <- expectArr v >>= mapM expectUInt
        case xs of
          [a,b] -> Right (fromIntegral a,fromIntegral b)
          _ -> Left "Invalid glyph cluster"
      bytes v = expectArr v >>= mapM (fmap fromIntegral . expectUInt)
  (a,b,c,d) <- lookupKey "transform" m >>= four
  PositionedGlyph <$> (fromIntegral <$> (lookupKey "gid" m >>= expectUInt))
                  <*> pt "origin" <*> pt "advance" <*> pure (GlyphTransform a b c d)
                  <*> pt "offset" <*> (lookupKey "cluster" m >>= optional range)
                  <*> (lookupKey "font_id" m >>= optional bytes)

parsePaths :: Fields -> Either String [[PathCmd]]
parsePaths fields = lookupKey "paths" fields >>= expectArr >>= mapM (\v -> expectArr v >>= mapM parseCmd)

parseCmd :: MpVal -> Either String PathCmd
parseCmd v = do
  m <- expectMap v
  let num k = lookupKey k m >>= expectDouble
      pt i = (,) <$> num ("x" ++ i) <*> num ("y" ++ i)
  op <- lookupKey "op" m >>= expectStr
  case op of
    "MoveTo" -> MoveTo <$> pt ""
    "LineTo" -> LineTo <$> pt ""
    "QuadTo" -> QuadTo <$> pt "1" <*> pt ""
    "CubicTo" -> CubicTo <$> pt "1" <*> pt "2" <*> pt ""
    "Close" -> Right ClosePath
    _ -> Left "Invalid glyph path command"
