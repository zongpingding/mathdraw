{-# LANGUAGE BangPatterns #-}
-- | 2D Nonlinear Transformation & Signed-Distance Study
--
-- Four-paradigm 4x4 comparison table built strictly on MathDraw.Core primitives
-- (including the newly unified 'regionSign' and BVH-accelerated 'regionSignedDistance'):
--   Row 1 (Raster Pullback):        assetPixels + inverse bilinear resampling
--   Row 2 (Exact Pure Vector):      regionComponents + analytic inverse / level-set contours
--   Row 3 (Black-Box Field):        regionSign vs regionSignedDistance + regionFromField
--                                   with exact RegionXor symmetric-difference error measurement
--   Row 4 (SDF Superpowers):        Offset/Halo, Smooth-Min Fillet, Equidistant Contours +
--                                   Pole of Inaccessibility, and Topological Shape Morphing
--
-- Secondary targets:
--   * 'figure'          - Full 4x4 comparison table sheet
--   * 'imageSubDemo'    - Row 1 only (raster pullback)
--   * 'vectorSubDemo'   - Row 2 only (exact pure-vector pullback)
--   * 'blackBoxSubDemo' - Row 3 only (black-box Marching Squares + RegionXor error)
--   * 'sdfSubDemo'      - Row 4 only (regionSignedDistance showcase)
module TransformComparison
  ( figure
  , imageSubDemo
  , vectorSubDemo
  , blackBoxSubDemo
  , sdfSubDemo
  ) where

import qualified Data.ByteString as BS
import qualified Data.ByteString.Builder as BSB
import qualified Data.ByteString.Lazy as LBS
import Data.List (foldl', minimumBy, sort)
import Data.Ord (comparing)
import Data.Word (Word8)
import qualified MathDraw.Core as C
import MathDraw.Lab.Base (Figure)
import TextCommon (layer, navy, panel, spec, stamp)
import Text.Printf (printf)

type Pt = (Double, Double)

data ColoredLayer = ColoredLayer
  { layerColor  :: C.Color
  , layerRegion :: C.Region2
  , layerComps  :: [C.ProfileRegion]
  }

data ErrorMetrics = ErrorMetrics
  { emSymDiffPct :: Double
  , emVerts      :: Int
  }

-- ============================================================================
-- Shared Color Palette & Stroke Helpers (Core RPC v5)
-- ============================================================================

colNavy, colAmber, colCrimson, colTeal, colInk, colMuted, colRule, colBg :: C.Color
colNavy    = C.Color 0.11 0.22 0.38 1.0
colAmber   = C.Color 0.89 0.62 0.22 1.0
colCrimson = C.Color 0.78 0.22 0.26 1.0
colTeal    = C.Color 0.04 0.50 0.46 1.0
colInk     = C.Color 0.10 0.14 0.20 1.0
colMuted   = C.Color 0.36 0.41 0.49 1.0
colRule    = C.Color 0.82 0.85 0.89 1.0
colBg      = C.Color 0.985 0.988 0.992 1.0

solidStroke :: C.Color -> Double -> C.StrokeStyle
solidStroke c w = C.StrokeStyle c w [] C.JoinMiter C.CapButt 4.0

dashedStroke :: C.Color -> Double -> [Double] -> C.StrokeStyle
dashedStroke c w ds = C.StrokeStyle c w ds C.JoinMiter C.CapButt 4.0

rectCmds :: Double -> Double -> Double -> Double -> [C.PathCmd]
rectCmds x0 y0 x1 y1 =
  [ C.MoveTo (x0, y0)
  , C.LineTo (x1, y0)
  , C.LineTo (x1, y1)
  , C.LineTo (x0, y1)
  , C.ClosePath
  ]

circleCmds :: Int -> Double -> Double -> Double -> [C.PathCmd]
circleCmds n cx cy r =
  ringToCmds
    [ (cx + r * cos a, cy + r * sin a)
    | k <- [0 .. n - 1]
    , let a = 2.0 * pi * fromIntegral k / fromIntegral n
    ]

ringToCmds :: [Pt] -> [C.PathCmd]
ringToCmds []     = []
ringToCmds (p:ps) = C.MoveTo p : map C.LineTo ps ++ [C.ClosePath]

clamp01 :: Double -> Double
clamp01 v = max 0.0 (min 1.0 v)

packFieldLE :: [Double] -> BS.ByteString
packFieldLE = LBS.toStrict . BSB.toLazyByteString . foldMap BSB.doubleLE

gridPoints :: Int -> [Pt]
gridPoints n =
  let step = 1.0 / fromIntegral (n - 1)
  in [ (fromIntegral c * step, fromIntegral r * step)
     | r <- [0 .. n - 1]
     , c <- [0 .. n - 1]
     ]

-- ============================================================================
-- Shared Nonlinear Coordinate Maps T1, T2, T3 : [0,1]^2 -> [0,1]^2
-- ============================================================================

mapT1 :: Pt -> Pt
mapT1 (x, y) =
  let sx = sin (2.0 * pi * x)
      sy = sin (2.0 * pi * y)
  in (sx * sx, sy * sy)

invT1Cell :: Int -> Int -> Pt -> Pt
invT1Cell i j (u, v) =
  let phi t = asin (sqrt (clamp01 t)) / (2.0 * pi)
      x = if even i then fromIntegral i * 0.25 + phi u
                    else fromIntegral (i + 1) * 0.25 - phi u
      y = if even j then fromIntegral j * 0.25 + phi v
                    else fromIntegral (j + 1) * 0.25 - phi v
  in (x, y)

mapT2 :: Pt -> Pt
mapT2 (x, y) =
  let s = sin (pi * x) * sin (pi * y)
  in (s, s)

swirlOmega, swirlSigma, rippleAmp, rippleFreq :: Double
swirlOmega = 1.15
swirlSigma = 0.36
rippleAmp  = 0.028
rippleFreq = 2.0

mapT3 :: Pt -> Pt
mapT3 (x, y) =
  let dx = x - 0.5
      dy = y - 0.5
      r2 = dx * dx + dy * dy
      ang = swirlOmega * exp (negate r2 / (swirlSigma * swirlSigma))
      ca = cos ang
      sa = sin ang
      x1 = 0.5 + dx * ca - dy * sa
      y1 = 0.5 + dx * sa + dy * ca
      u  = x1 + rippleAmp * sin (2.0 * pi * rippleFreq * y1)
      v  = y1 + rippleAmp * sin (2.0 * pi * rippleFreq * u)
  in (u, v)

invT3 :: Pt -> Pt
invT3 (u, v) =
  let y1 = v - rippleAmp * sin (2.0 * pi * rippleFreq * u)
      x1 = u - rippleAmp * sin (2.0 * pi * rippleFreq * y1)
      dx = x1 - 0.5
      dy = y1 - 0.5
      r2 = dx * dx + dy * dy
      ang = negate (swirlOmega * exp (negate r2 / (swirlSigma * swirlSigma)))
      ca = cos ang
      sa = sin ang
  in (0.5 + dx * ca - dy * sa, 0.5 + dx * sa + dy * ca)

-- ============================================================================
-- Sub-demo 1: Raster Image Pullback via assetPixels
-- ============================================================================

sampleProceduralRGBA :: Pt -> (Double, Double, Double)
sampleProceduralRGBA (u, v)
  | u < 0.0 || u > 1.0 || v < 0.0 || v > 1.0 = (0.96, 0.97, 0.98)
  | otherwise =
      let dx = u - 0.5
          dy = v - 0.5
          r  = sqrt (dx * dx + dy * dy)
          ang = atan2 dy dx
          bgR = 0.14 + 0.62 * u + 0.16 * sin (pi * v)
          bgG = 0.22 + 0.52 * v + 0.14 * cos (pi * u)
          bgB = 0.66 - 0.42 * u + 0.18 * (1.0 - v)
          ringMask = abs (r - 0.30) < 0.045 || abs (r - 0.14) < 0.032
          wedge    = r < 0.30 && ang > 0.25 && ang < 1.85
          dotTR    = (u - 0.78) ^ (2 :: Int) + (v - 0.78) ^ (2 :: Int) < 0.075 ^ (2 :: Int)
          dotBL    = (u - 0.22) ^ (2 :: Int) + (v - 0.22) ^ (2 :: Int) < 0.075 ^ (2 :: Int)
          border   = u < 0.05 || u > 0.95 || v < 0.05 || v > 0.95
      in if border
           then (0.11, 0.22, 0.38)
         else if dotTR
           then (0.95, 0.85, 0.25)
         else if dotBL
           then (0.10, 0.58, 0.54)
         else if ringMask
           then (0.96, 0.95, 0.92)
         else if wedge
           then (0.82, 0.24, 0.28)
         else (bgR, bgG, bgB)

toByte :: Double -> Word8
toByte x = round (255.0 * clamp01 x)

buildRasterPullback :: Int -> (Pt -> Pt) -> BS.ByteString
buildRasterPullback sz mapFn =
  let srcN = sz
      srcGrid ix iy =
        let u = (fromIntegral ix + 0.5) / fromIntegral srcN
            v = (fromIntegral iy + 0.5) / fromIntegral srcN
        in sampleProceduralRGBA (u, v)

      bilerp (u, v)
        | u < 0.0 || u > 1.0 || v < 0.0 || v > 1.0 = (0.97, 0.98, 0.99)
        | otherwise =
            let fx = clamp01 u * fromIntegral (srcN - 1)
                fy = clamp01 v * fromIntegral (srcN - 1)
                x0 = floor fx :: Int
                y0 = floor fy :: Int
                x1 = min (srcN - 1) (x0 + 1)
                y1 = min (srcN - 1) (y0 + 1)
                tx = fx - fromIntegral x0
                ty = fy - fromIntegral y0
                (r00, g00, b00) = srcGrid x0 y0
                (r10, g10, b10) = srcGrid x1 y0
                (r01, g01, b01) = srcGrid x0 y1
                (r11, g11, b11) = srcGrid x1 y1
                mix4 a b c d = (1 - tx) * (1 - ty) * a + tx * (1 - ty) * b
                             + (1 - tx) * ty * c + tx * ty * d
            in (mix4 r00 r10 r01 r11, mix4 g00 g10 g01 g11, mix4 b00 b10 b01 b11)

      emitRow row =
        let y = 1.0 - (fromIntegral row + 0.5) / fromIntegral sz
        in foldMap (\col ->
             let x = (fromIntegral col + 0.5) / fromIntegral sz
                 (r, g, b) = bilerp (mapFn (x, y))
             in BSB.word8 (toByte r) <> BSB.word8 (toByte g)
                <> BSB.word8 (toByte b) <> BSB.word8 255
           ) [0 .. sz - 1]
  in LBS.toStrict . BSB.toLazyByteString $ foldMap emitRow [0 .. sz - 1]

makeRasterAsset :: Int -> (Pt -> Pt) -> C.Draw C.Asset2D
makeRasterAsset sz mapFn =
  C.assetPixels (C.PixelSpec sz sz C.RGBA8 True) (buildRasterPullback sz mapFn)

-- ============================================================================
-- Sub-demo 2: Exact Pure-Vector Region2 Scene & Analytic Pullbacks
-- ============================================================================

normalizeRegionToBox :: Double -> Double -> Double -> Double -> [C.ProfileRegion] -> [C.PathCmd]
normalizeRegionToBox tx0 ty0 tx1 ty1 regs =
  let allPts = concatMap (\r -> C.profileOuter r ++ concat (C.profileHoles r)) regs
      (minX, maxX) = (minimum (map fst allPts), maximum (map fst allPts))
      (minY, maxY) = (minimum (map snd allPts), maximum (map snd allPts))
      w = max 1e-9 (maxX - minX)
      h = max 1e-9 (maxY - minY)
      sc = min ((tx1 - tx0) / w) ((ty1 - ty0) / h)
      ox = tx0 + 0.5 * ((tx1 - tx0) - w * sc)
      oy = ty0 + 0.5 * ((ty1 - ty0) - h * sc)
      xf (x, y) = (ox + (x - minX) * sc, oy + (y - minY) * sc)
      regCmds r = ringToCmds (map xf (C.profileOuter r))
               ++ concatMap (ringToCmds . map xf) (C.profileHoles r)
  in concatMap regCmds regs

buildGlyphB :: C.Draw C.Region2
buildGlyphB = do
  let flat = C.AssetFlattenSpec 10
  glyphAsset <- C.shapeText (spec 120) "B" >>= C.assetGlyphRun navy
  rawGlyph   <- C.regionFromAsset 1.0 glyphAsset
  rawComps   <- C.regionComponents rawGlyph
  C.regionFromPath C.FillNonZero flat (normalizeRegionToBox 0.24 0.22 0.76 0.78 rawComps)

buildVectorSourceScene :: C.Region2 -> C.Draw [ColoredLayer]
buildVectorSourceScene glyphReg = do
  let flat = C.AssetFlattenSpec 10
  outerSq    <- C.regionFromPath C.FillNonZero flat (rectCmds 0.04 0.04 0.96 0.96)
  bigCut     <- C.regionFromPath C.FillNonZero flat (circleCmds 96 0.50 0.50 0.36)
  holeBL     <- C.regionFromPath C.FillNonZero flat (circleCmds 48 0.15 0.15 0.055)
  holeTR     <- C.regionFromPath C.FillNonZero flat (circleCmds 48 0.85 0.85 0.055)
  holeTL     <- C.regionFromPath C.FillNonZero flat (circleCmds 48 0.15 0.85 0.055)
  holeBR     <- C.regionFromPath C.FillNonZero flat (circleCmds 48 0.85 0.15 0.055)
  innerDisc  <- C.regionFromPath C.FillNonZero flat (circleCmds 96 0.50 0.50 0.325)
  centerHole <- C.regionFromPath C.FillNonZero flat (circleCmds 64 0.50 0.50 0.085)

  holes12  <- C.regionBool C.RegionUnion holeBL holeTR
  holes34  <- C.regionBool C.RegionUnion holeTL holeBR
  allHoles <- C.regionBool C.RegionUnion holes12 holes34
  frame0   <- C.regionBool C.RegionDifference outerSq bigCut
  layer1R  <- C.regionBool C.RegionDifference frame0 allHoles
  layer2R  <- C.regionBool C.RegionDifference innerDisc glyphReg
  layer3R  <- C.regionBool C.RegionDifference glyphReg centerHole

  c1 <- C.regionComponents layer1R
  c2 <- C.regionComponents layer2R
  c3 <- C.regionComponents layer3R

  pure
    [ ColoredLayer colNavy    layer1R c1
    , ColoredLayer colAmber   layer2R c2
    , ColoredLayer colCrimson layer3R c3
    ]

warpRingAdaptive :: (Pt -> Pt) -> [Pt] -> [Pt]
warpRingAdaptive _ [] = []
warpRingAdaptive f ring@(p0:_) =
  concatMap (\(a, b) -> init (subdiv (0 :: Int) a (f a) b (f b))) (zip ring (drop 1 ring ++ [p0]))
  where
    distSq (x1, y1) (x2, y2) = (x1 - x2) * (x1 - x2) + (y1 - y2) * (y1 - y2)
    subdiv depth u0 q0 u1 q1
      | depth >= 7 = [q0, q1]
      | otherwise  =
          let um  = (0.5 * (fst u0 + fst u1), 0.5 * (snd u0 + snd u1))
              qm  = f um
              mid = (0.5 * (fst q0 + fst q1), 0.5 * (snd q0 + snd q1))
          in if distSq q0 q1 > 0.004 * 0.004 || distSq qm mid > 0.00025 * 0.00025
               then subdiv (depth + 1) u0 q0 um qm ++ tail (subdiv (depth + 1) um qm u1 q1)
               else [q0, q1]

compsToItems :: (Pt -> Pt) -> C.Color -> [C.ProfileRegion] -> [C.Path2DItem]
compsToItems toPage col regs =
  [ C.Path2DItem cmds (Just col) C.FillNonZero Nothing
  | reg <- regs
  , let cmds = ringToCmds (map toPage (C.profileOuter reg))
            ++ concatMap (ringToCmds . map toPage) (C.profileHoles reg)
  ]

compsToStrokeItems :: (Pt -> Pt) -> C.StrokeStyle -> [C.ProfileRegion] -> [C.Path2DItem]
compsToStrokeItems toPage st regs =
  [ C.Path2DItem cmds Nothing C.FillNonZero (Just st)
  | reg <- regs
  , let cmds = ringToCmds (map toPage (C.profileOuter reg))
            ++ concatMap (ringToCmds . map toPage) (C.profileHoles reg)
  ]

transform1VectorItems :: (Pt -> Pt) -> [ColoredLayer] -> [C.Path2DItem]
transform1VectorItems toPage layers =
  [ C.Path2DItem cmds (Just (layerColor lay)) C.FillNonZero Nothing
  | lay <- layers
  , i <- [0 .. 3], j <- [0 .. 3]
  , reg <- layerComps lay
  , let f      = invT1Cell i j
        orient = if odd (i + j) then reverse else id
        outer  = map toPage (orient (warpRingAdaptive f (C.profileOuter reg)))
        holes  = map (map toPage . orient . warpRingAdaptive f) (C.profileHoles reg)
        cmds   = ringToCmds outer ++ concatMap ringToCmds holes
  ]

diagonalCrossings :: [Pt] -> [Double]
diagonalCrossings [] = []
diagonalCrossings ring@(p0:_) =
  concatMap edgeCross (zip ring (drop 1 ring ++ [p0]))
  where
    edgeCross ((u0, v0), (u1, v1)) =
      let d0 = u0 - v0
          d1 = u1 - v1
      in if (d0 <= 0 && d1 > 0) || (d1 <= 0 && d0 > 0)
           then let s = u0 + (d0 / (d0 - d1)) * (u1 - u0)
                in [s | s >= 0.0 && s <= 1.0]
           else []

regionDiagonalIntervals :: C.ProfileRegion -> [(Double, Double)]
regionDiagonalIntervals reg =
  let xs = sort $ diagonalCrossings (C.profileOuter reg)
               ++ concatMap diagonalCrossings (C.profileHoles reg)
      pairUp (a:b:rest) = (a, b) : pairUp rest
      pairUp _          = []
  in filter (\(a, b) -> b - a > 1e-6) (pairUp xs)

superEllipseCCW :: Int -> Double -> [Pt]
superEllipseCCW n c
  | c <= 1e-7       = [(0, 0), (1, 0), (1, 1), (0, 1)]
  | c >= 1.0 - 1e-7 = []
  | otherwise       =
      let xMin = asin c / pi
          halfSpan = 0.5 - xMin
          xs = [0.5 - halfSpan * cos (pi * fromIntegral k / fromIntegral n) | k <- [0 .. n]]
          yBot x = let s = sin (pi * x) in asin (if s <= 1e-12 then 1.0 else min 1.0 (c / s)) / pi
          botPts = [(x, yBot x)       | x <- xs]
          topPts = [(x, 1.0 - yBot x) | x <- tail (init (reverse xs))]
      in botPts ++ topPts

transform2VectorItems :: (Pt -> Pt) -> [ColoredLayer] -> [C.Path2DItem]
transform2VectorItems toPage layers =
  [ C.Path2DItem cmds (Just (layerColor lay)) C.FillNonZero Nothing
  | lay <- layers
  , reg <- layerComps lay
  , (a, b) <- regionDiagonalIntervals reg
  , let outer = map toPage (superEllipseCCW 96 a)
        inner = if b >= 1.0 - 1e-6 then [] else [map toPage (reverse (superEllipseCCW 96 b))]
        cmds  = ringToCmds outer ++ concatMap ringToCmds inner
  ]

warpLayerExactT3 :: ColoredLayer -> C.Draw ColoredLayer
warpLayerExactT3 lay = do
  let flat = C.AssetFlattenSpec 8
      cmds = concatMap (\r -> ringToCmds (warpRingAdaptive invT3 (C.profileOuter r))
                           ++ concatMap (ringToCmds . warpRingAdaptive invT3) (C.profileHoles r))
                       (layerComps lay)
  warped  <- C.regionFromPath C.FillNonZero flat cmds
  clipSq  <- C.regionFromPath C.FillNonZero flat (rectCmds 0.0 0.0 1.0 1.0)
  clipped <- C.regionBool C.RegionIntersect warped clipSq
  comps   <- C.regionComponents clipped
  pure (ColoredLayer (layerColor lay) clipped comps)

-- ============================================================================
-- Sub-demo 3: Black-Box Nonlinear Pullback (regionSign vs regionSignedDistance)
-- ============================================================================

signChunked :: C.Region2 -> [Pt] -> C.Draw [C.PointClass]
signChunked reg = go
  where
    chunkSize = 16384
    go [] = pure []
    go xs = do
      let (hd, tl) = splitAt chunkSize xs
      cs  <- C.regionSign reg hd
      css <- go tl
      pure (cs ++ css)

sdfChunked :: C.Region2 -> [Pt] -> C.Draw [Double]
sdfChunked reg = go
  where
    chunkSize = 16384
    go [] = pure []
    go xs = do
      let (hd, tl) = splitAt chunkSize xs
      ds  <- C.regionSignedDistance reg hd
      dss <- go tl
      pure (ds ++ dss)

-- | Black-box pullback using either binary regionSign (O(h)) or BVH regionSignedDistance (O(h^2)).
blackBoxPullbackLayer :: Bool -> Int -> (Pt -> Pt) -> ColoredLayer -> C.Draw ColoredLayer
blackBoxPullbackLayer useSDF n mapFn lay = do
  let srcPts = map mapFn (gridPoints n)
  vals <- if useSDF
            then sdfChunked (layerRegion lay) srcPts
            else do
              cs <- signChunked (layerRegion lay) srcPts
              pure (map (\c -> case c of C.PtOutside -> 1.0; _ -> -1.0) cs)
  reg   <- C.regionFromField (C.Field2Spec n n (0.0, 0.0) (1.0, 1.0)) 0.0 (packFieldLE vals)
  comps <- C.regionComponents reg
  pure (ColoredLayer (layerColor lay) reg comps)

ringArea :: [Pt] -> Double
ringArea [] = 0.0
ringArea r@(p0:_) =
  0.5 * abs (foldl' (\acc ((x1, y1), (x2, y2)) -> acc + (x1 * y2 - x2 * y1)) 0.0 (zip r (drop 1 r ++ [p0])))

regionsArea :: [C.ProfileRegion] -> Double
regionsArea = sum . map (\r -> ringArea (C.profileOuter r) - sum (map ringArea (C.profileHoles r)))

regionsVerts :: [C.ProfileRegion] -> Int
regionsVerts = sum . map (\r -> length (C.profileOuter r) + sum (map length (C.profileHoles r)))

measureLayerError :: [ColoredLayer] -> [ColoredLayer] -> C.Draw (ErrorMetrics, [C.ProfileRegion])
measureLayerError approxLayers exactLayers = do
  xorCompsList <- sequence
    [ do xr <- C.regionBool C.RegionXor (layerRegion a) (layerRegion e)
         C.regionComponents xr
    | (a, e) <- zip approxLayers exactLayers
    ]
  let errArea = sum (map regionsArea xorCompsList)
      refArea = max 1e-12 (sum (map (regionsArea . layerComps) exactLayers))
      pct     = 100.0 * errArea / refArea
      verts   = sum (map (regionsVerts . layerComps) approxLayers)
  pure (ErrorMetrics pct verts, concat xorCompsList)

-- ============================================================================
-- Sub-demo 4: regionSignedDistance Superpowers (Pure Vector via regionFromField)
-- ============================================================================

-- | Polynomial smooth minimum (filleted metaball union of two SDFs).
smin :: Double -> Double -> Double -> Double
smin k a b =
  let h = max 0.0 (min 1.0 (0.5 + 0.5 * (b - a) / k))
  in (1.0 - h) * b + h * a - k * h * (1.0 - h)

-- | Build all 4 SDF superpower showcase cells directly via C.regionSignedDistance!
buildSdfShowcaseRow :: Double -> (Double, Double, Double, Double) -> Double -> C.Region2 -> C.Draw ([C.Path2DItem], Double)
buildSdfShowcaseRow cellSz (x1, x2, x3, x4) yRow glyphB = do
  let n = 160 :: Int
      pts = gridPoints n
      fspec = C.Field2Spec n n (0.0, 0.0) (1.0, 1.0)
      toCell px (u, v) = (px + u * cellSz, yRow + v * cellSz)

  -- Single BVH SDF query on glyph 'B' powers ALL 4 showcase cells!
  dB <- sdfChunked glyphB pts
  let dBBytes = packFieldLE dB

  -- Cell 1: Exact Dilation (+0.055), Original (0.0), and Erosion (-0.028)
  rHalo  <- C.regionFromField fspec 0.055 dBBytes >>= C.regionComponents
  rOrig  <- C.regionComponents glyphB
  rErode <- C.regionFromField fspec (-0.028) dBBytes >>= C.regionComponents

  -- Cell 2: Smooth-Min Fillet (smin k=0.13) between glyph 'B' and two orbital discs
  let dOrb (x, y) = min (sqrt ((x - 0.17) ^ (2 :: Int) + (y - 0.72) ^ (2 :: Int)) - 0.115)
                        (sqrt ((x - 0.83) ^ (2 :: Int) + (y - 0.28) ^ (2 :: Int)) - 0.115)
      dSmooth = zipWith (\db p -> smin 0.13 db (dOrb p)) dB pts
  rSmooth <- C.regionFromField fspec 0.0 (packFieldLE dSmooth) >>= C.regionComponents
  rOrbRef <- do
    let flat = C.AssetFlattenSpec 8
    o1 <- C.regionFromPath C.FillNonZero flat (circleCmds 64 0.17 0.72 0.115)
    o2 <- C.regionFromPath C.FillNonZero flat (circleCmds 64 0.83 0.28 0.115)
    C.regionBool C.RegionUnion o1 o2 >>= C.regionComponents

  -- Cell 3: Equidistant Topographic Contours + Pole of Inaccessibility (argmin dB)
  let levels = [0.035, 0.070, 0.105, 0.140, 0.175] :: [Double]
  contourRings <- mapM (\lv -> C.regionFromField fspec lv dBBytes >>= C.regionComponents) levels
  let (polePt, poleVal) = minimumBy (comparing snd) (zip pts dB)
      poleR = abs poleVal

  -- Cell 4: Topological Shape Morphing: 0-hole Circle -> 2-hole 'B' via (1-t)*dC + t*dB = 0
  let dCircle (x, y) = sqrt ((x - 0.50) ^ (2 :: Int) + (y - 0.50) ^ (2 :: Int)) - 0.34
      morphAt t =
        let vals = zipWith (\db p -> (1.0 - t) * dCircle p + t * db) dB pts
        in C.regionFromField fspec 0.0 (packFieldLE vals) >>= C.regionComponents
  m0 <- morphAt 0.00
  m1 <- morphAt 0.36
  m2 <- morphAt 0.70
  m3 <- morphAt 1.00

  let cell1Items =
        compsToItems (toCell x1) (C.Color 0.72 0.88 0.87 1.0) rHalo
        ++ compsToStrokeItems (toCell x1) (solidStroke colTeal 0.85) rHalo
        ++ compsToItems (toCell x1) colNavy rOrig
        ++ compsToItems (toCell x1) colAmber rErode

      cell2Items =
        compsToItems (toCell x2) colTeal rSmooth
        ++ compsToStrokeItems (toCell x2) (dashedStroke colInk 0.55 [2.2, 1.6]) rOrig
        ++ compsToStrokeItems (toCell x2) (dashedStroke colInk 0.55 [2.2, 1.6]) rOrbRef

      contourCols =
        [ C.Color 0.04 0.50 0.46 0.90
        , C.Color 0.10 0.44 0.52 0.72
        , C.Color 0.16 0.38 0.56 0.56
        , C.Color 0.24 0.34 0.58 0.42
        , C.Color 0.34 0.36 0.58 0.30
        ]
      cell3Items =
        concat (zipWith (\col rs -> compsToStrokeItems (toCell x3) (solidStroke col 0.8) rs) contourCols contourRings)
        ++ compsToItems (toCell x3) (C.Color 0.11 0.22 0.38 0.92) rOrig
        ++ [ C.Path2DItem (circleCmds 64 (fst (toCell x3 polePt)) (snd (toCell x3 polePt)) (poleR * cellSz))
                          (Just (C.Color 0.95 0.72 0.20 0.45)) C.FillNonZero
                          (Just (solidStroke colAmber 1.1))
           , C.Path2DItem (circleCmds 24 (fst (toCell x3 polePt)) (snd (toCell x3 polePt)) 2.1)
                          (Just colCrimson) C.FillNonZero Nothing
           ]

      cell4Items =
        compsToItems (toCell x4) (C.Color 0.86 0.89 0.93 1.0) m0
        ++ compsToStrokeItems (toCell x4) (dashedStroke colMuted 0.6 [2.0, 1.5]) m0
        ++ compsToItems (toCell x4) (C.Color 0.93 0.74 0.36 0.85) m1
        ++ compsToItems (toCell x4) (C.Color 0.88 0.45 0.30 0.85) m2
        ++ compsToItems (toCell x4) colCrimson m3

  pure (cell1Items ++ cell2Items ++ cell3Items ++ cell4Items, poleR)

-- ============================================================================
-- Table Layout & Rendering Helpers
-- ============================================================================

stampText :: Double -> C.Color -> Pt -> String -> C.Draw C.StampedAsset2D
stampText sz col pt txt = C.shapeText (spec sz) txt >>= stamp col pt

panelBoxItems :: Double -> Double -> Double -> [C.Path2DItem]
panelBoxItems x0 y0 sz =
  [ C.Path2DItem (rectCmds x0 y0 (x0 + sz) (y0 + sz)) (Just (C.Color 1 1 1 1)) C.FillNonZero Nothing ]

panelFrameItem :: Double -> Double -> Double -> C.Path2DItem
panelFrameItem x0 y0 sz =
  C.Path2DItem (rectCmds x0 y0 (x0 + sz) (y0 + sz)) Nothing C.FillNonZero (Just (solidStroke (C.Color 0.28 0.32 0.38 1.0) 0.8))

hRuleItem :: Double -> Double -> Double -> C.Path2DItem
hRuleItem x0 x1 y =
  C.Path2DItem [C.MoveTo (x0, y), C.LineTo (x1, y)] Nothing C.FillNonZero (Just (solidStroke colRule 0.7))

-- ============================================================================
-- Exported Lab Figures
-- ============================================================================

-- | Full 4x4 comparison table sheet combining all four sub-demos.
figure :: Figure
figure = do
  let pageW  = 960.0
      pageH  = 984.0
      cellSz = 166.0
      xs     = [154.0, 354.0, 554.0, 754.0]
      (x1, x2, x3, x4) = (154.0, 354.0, 554.0, 754.0)
      yRow1  = 712.0
      yRow2  = 488.0
      yRow3  = 264.0
      yRow4  = 40.0
      toCell px py (u, v) = (px + u * cellSz, py + v * cellSz)

  -- Sub-demo 1: Raster pullback assets
  rSrc <- makeRasterAsset 224 id
  rT1  <- makeRasterAsset 224 mapT1
  rT2  <- makeRasterAsset 224 mapT2
  rT3  <- makeRasterAsset 224 mapT3

  -- Sub-demo 2: Exact pure-vector source + T1 + T2 + T3 reference
  glyphB <- buildGlyphB
  vSrc   <- buildVectorSourceScene glyphB
  vExact <- mapM warpLayerExactT3 vSrc

  -- Sub-demo 3: Black-box regionSign vs regionSignedDistance + regionFromField
  bbBin96  <- mapM (blackBoxPullbackLayer False  96 mapT3) vSrc
  bbBin224 <- mapM (blackBoxPullbackLayer False 224 mapT3) vSrc
  bbSdf160 <- mapM (blackBoxPullbackLayer True  160 mapT3) vSrc

  (mBin96,  xorBin96)  <- measureLayerError bbBin96  vExact
  (mBin224, _)         <- measureLayerError bbBin224 vExact
  (mSdf160, xorSdf160) <- measureLayerError bbSdf160 vExact

  -- Sub-demo 4: regionSignedDistance superpowers row
  (row4Items, poleR) <- buildSdfShowcaseRow cellSz (x1, x2, x3, x4) yRow4 glyphB

  -- Header & row sidebar labels
  tTitle <- stampText 15.0 colInk   (24, pageH - 28) "2D Nonlinear Transformation & Signed-Distance Study"
  tSub   <- stampText 8.8  colMuted (24, pageH - 44) "Core Primitives: assetPixels  |  regionComponents  |  regionSign + regionSignedDistance (2D BVH) + regionFromField"

  sR1a <- stampText 9.5 colNavy  (24, yRow1 + 110) "Sub-demo 1"
  sR1b <- stampText 8.5 colInk   (24, yRow1 +  95) "Raster Image"
  sR1c <- stampText 7.6 colMuted (24, yRow1 +  80) "assetPixels"
  sR1d <- stampText 7.6 colMuted (24, yRow1 +  68) "Bilinear pullback"

  sR2a <- stampText 9.5 colNavy  (24, yRow2 + 110) "Sub-demo 2"
  sR2b <- stampText 8.5 colInk   (24, yRow2 +  95) "Exact Vector"
  sR2c <- stampText 7.6 colMuted (24, yRow2 +  80) "regionComponents"
  sR2d <- stampText 7.6 colMuted (24, yRow2 +  68) "Analytic inverse"

  sR3a <- stampText 9.5 colNavy  (24, yRow3 + 110) "Sub-demo 3"
  sR3b <- stampText 8.5 colInk   (24, yRow3 +  95) "Black-Box Field"
  sR3c <- stampText 7.6 colMuted (24, yRow3 +  80) "regionSign vs"
  sR3d <- stampText 7.6 colMuted (24, yRow3 +  68) "regionSignedDistance"

  sR4a <- stampText 9.5 colTeal  (24, yRow4 + 110) "Sub-demo 4"
  sR4b <- stampText 8.5 colInk   (24, yRow4 +  95) "SDF Superpowers"
  sR4c <- stampText 7.6 colMuted (24, yRow4 +  80) "regionSignedDistance"
  sR4d <- stampText 7.6 colMuted (24, yRow4 +  68) "+ regionFromField"

  -- Per-cell captions
  c11 <- stampText 8.0 colInk (x1, yRow1 - 14) "Source (224x224 RGBA)"
  c12 <- stampText 8.0 colInk (x2, yRow1 - 14) "T1: sin^2(2pi x), sin^2(2pi y)"
  c13 <- stampText 8.0 colInk (x3, yRow1 - 14) "T2: sin(pi x)sin(pi y) diag"
  c14 <- stampText 8.0 colInk (x4, yRow1 - 14) "T3: Swirl + Ripple pullback"

  c21 <- stampText 8.0 colInk (x1, yRow2 - 14) "Source RegionBool ('B' + holes)"
  c22 <- stampText 8.0 colInk (x2, yRow2 - 14) "T1: 4x4 analytic inverse"
  c23 <- stampText 8.0 colInk (x3, yRow2 - 14) "T2: exact super-ellipse rings"
  c24 <- stampText 8.0 colInk (x4, yRow2 - 14) "T3: Exact vector reference"

  c31 <- stampText 7.8 colInk (x1, yRow3 - 14) (printf "regionSign 96 | Err %.2f%%" (emSymDiffPct mBin96))
  c32 <- stampText 7.8 colInk (x2, yRow3 - 14) (printf "regionSign 224 | Err %.2f%%" (emSymDiffPct mBin224))
  c33 <- stampText 7.8 colInk (x3, yRow3 - 14) (printf "SDF 160x160 | Err %.2f%%" (emSymDiffPct mSdf160))
  c34 <- stampText 7.8 colInk (x4, yRow3 - 14) "RegionXor: Sign96 (red) vs SDF (teal)"

  c31b <- stampText 7.2 colMuted (x1, yRow3 - 25) (printf "O(h) staircasing | %d verts" (emVerts mBin96))
  c32b <- stampText 7.2 colMuted (x2, yRow3 - 25) (printf "O(h) refined | %d verts" (emVerts mBin224))
  c33b <- stampText 7.2 colMuted (x3, yRow3 - 25) (printf "O(h^2) sub-grid | %d verts" (emVerts mSdf160))
  c34b <- stampText 7.2 colMuted (x4, yRow3 - 25) (printf "SDF beats Sign224 by %.1fx" (emSymDiffPct mBin224 / max 1e-6 (emSymDiffPct mSdf160)))

  c41  <- stampText 7.8 colInk   (x1, yRow4 - 14) "Exact Dilation & Erosion"
  c42  <- stampText 7.8 colInk   (x2, yRow4 - 14) "Smooth-Min Boolean Fillet"
  c43  <- stampText 7.8 colInk   (x3, yRow4 - 14) "Contours + Pole of Inaccess."
  c44  <- stampText 7.8 colInk   (x4, yRow4 - 14) "Topological Shape Morphing"

  c41b <- stampText 7.2 colMuted (x1, yRow4 - 25) "level = +0.055 / 0 / -0.028"
  c42b <- stampText 7.2 colMuted (x2, yRow4 - 25) "smin(d_B, d_discs, k=0.13)"
  c43b <- stampText 7.2 colMuted (x3, yRow4 - 25) (printf "Max inscribed r = %.3f" poleR)
  c44b <- stampText 7.2 colMuted (x4, yRow4 - 25) "Circle (0 holes) -> 'B' (2 holes)"

  let bg = C.Path2DItem (rectCmds 0 0 pageW pageH) (Just colBg) C.FillNonZero Nothing
      allPanelBgs = concat [ panelBoxItems x y cellSz | y <- [yRow1, yRow2, yRow3, yRow4], x <- xs ]
      allFrames   = [ panelFrameItem x y cellSz | y <- [yRow1, yRow2, yRow3, yRow4], x <- xs ]
      rules       = [ hRuleItem 24 (pageW - 24) 896.0
                    , hRuleItem 24 (pageW - 24) 678.0
                    , hRuleItem 24 (pageW - 24) 454.0
                    , hRuleItem 24 (pageW - 24) 230.0
                    ]

      diagGuide = C.Path2DItem [C.MoveTo (x1, yRow2), C.LineTo (x1 + cellSz, yRow2 + cellSz)]
                               Nothing C.FillNonZero (Just (dashedStroke colTeal 0.85 [3.5, 2.5]))

      row2Items =
        concatMap (\l -> compsToItems (toCell x1 yRow2) (layerColor l) (layerComps l)) vSrc
        ++ [diagGuide]
        ++ transform1VectorItems (toCell x2 yRow2) vSrc
        ++ transform2VectorItems (toCell x3 yRow2) vSrc
        ++ concatMap (\l -> compsToItems (toCell x4 yRow2) (layerColor l) (layerComps l)) vExact

      refOverlay px py =
        concatMap (\l -> compsToStrokeItems (toCell px py) (dashedStroke (C.Color 0.08 0.12 0.18 0.65) 0.45 [2.0, 1.5]) (layerComps l)) vExact
      ghostExact =
        concatMap (\l -> compsToItems (toCell x4 yRow3) (C.Color 0.86 0.88 0.91 1.0) (layerComps l)) vExact
      row3Items =
        concatMap (\l -> compsToItems (toCell x1 yRow3) (layerColor l) (layerComps l)) bbBin96
        ++ refOverlay x1 yRow3
        ++ concatMap (\l -> compsToItems (toCell x2 yRow3) (layerColor l) (layerComps l)) bbBin224
        ++ refOverlay x2 yRow3
        ++ concatMap (\l -> compsToItems (toCell x3 yRow3) (layerColor l) (layerComps l)) bbSdf160
        ++ refOverlay x3 yRow3
        ++ ghostExact
        ++ compsToItems (toCell x4 yRow3) (C.Color 0.85 0.15 0.20 0.85) xorBin96
        ++ compsToItems (toCell x4 yRow3) (C.Color 0.02 0.62 0.54 0.95) xorSdf160

      rasterStamps =
        [ C.StampedAsset2D x1 yRow1 cellSz cellSz rSrc Nothing
        , C.StampedAsset2D x2 yRow1 cellSz cellSz rT1  Nothing
        , C.StampedAsset2D x3 yRow1 cellSz cellSz rT2  Nothing
        , C.StampedAsset2D x4 yRow1 cellSz cellSz rT3  Nothing
        ]

      textStamps =
        [ tTitle, tSub
        , sR1a, sR1b, sR1c, sR1d
        , sR2a, sR2b, sR2c, sR2d
        , sR3a, sR3b, sR3c, sR3d
        , sR4a, sR4b, sR4c, sR4d
        , c11, c12, c13, c14
        , c21, c22, c23, c24
        , c31, c32, c33, c34, c31b, c32b, c33b, c34b
        , c41, c42, c43, c44, c41b, c42b, c43b, c44b
        ]

      ov = layer (bg : allPanelBgs ++ rules ++ row2Items ++ row3Items ++ row4Items ++ allFrames)
                 (rasterStamps ++ textStamps)
  panel pageW pageH [ov]

-- | Standalone Sub-demo 1: Raster pullback row.
imageSubDemo :: Figure
imageSubDemo = do
  let w = 760.0; h = 220.0; sz = 166.0; y0 = 32.0
      xs = [24.0, 206.0, 388.0, 570.0]
      (x1, x2, x3, x4) = (24.0, 206.0, 388.0, 570.0)
  rSrc <- makeRasterAsset 224 id
  rT1  <- makeRasterAsset 224 mapT1
  rT2  <- makeRasterAsset 224 mapT2
  rT3  <- makeRasterAsset 224 mapT3
  let stamps = [ C.StampedAsset2D x1 y0 sz sz rSrc Nothing
               , C.StampedAsset2D x2 y0 sz sz rT1  Nothing
               , C.StampedAsset2D x3 y0 sz sz rT2  Nothing
               , C.StampedAsset2D x4 y0 sz sz rT3  Nothing
               ]
  panel w h [layer (C.Path2DItem (rectCmds 0 0 w h) (Just colBg) C.FillNonZero Nothing : [panelFrameItem x y0 sz | x <- xs]) stamps]

-- | Standalone Sub-demo 2: Exact pure-vector pullback row.
vectorSubDemo :: Figure
vectorSubDemo = do
  let w = 760.0; h = 220.0; sz = 166.0; y0 = 32.0
      xs = [24.0, 206.0, 388.0, 570.0]
      (x1, x2, x3, x4) = (24.0, 206.0, 388.0, 570.0)
      toCell px (u, v) = (px + u * sz, y0 + v * sz)
  glyphB <- buildGlyphB
  vSrc   <- buildVectorSourceScene glyphB
  vExact <- mapM warpLayerExactT3 vSrc
  let items = C.Path2DItem (rectCmds 0 0 w h) (Just colBg) C.FillNonZero Nothing
            : concat [ panelBoxItems x y0 sz | x <- xs ]
            ++ concatMap (\l -> compsToItems (toCell x1) (layerColor l) (layerComps l)) vSrc
            ++ transform1VectorItems (toCell x2) vSrc
            ++ transform2VectorItems (toCell x3) vSrc
            ++ concatMap (\l -> compsToItems (toCell x4) (layerColor l) (layerComps l)) vExact
            ++ [ panelFrameItem x y0 sz | x <- xs ]
  panel w h [layer items []]

-- | Standalone Sub-demo 3: Black-box field extraction + RegionXor error row.
blackBoxSubDemo :: Figure
blackBoxSubDemo = do
  let w = 760.0; h = 220.0; sz = 166.0; y0 = 32.0
      xs = [24.0, 206.0, 388.0, 570.0]
      (x1, x2, x3, x4) = (24.0, 206.0, 388.0, 570.0)
      toCell px (u, v) = (px + u * sz, y0 + v * sz)
  glyphB   <- buildGlyphB
  vSrc     <- buildVectorSourceScene glyphB
  vExact   <- mapM warpLayerExactT3 vSrc
  bbBin96  <- mapM (blackBoxPullbackLayer False  96 mapT3) vSrc
  bbBin224 <- mapM (blackBoxPullbackLayer False 224 mapT3) vSrc
  bbSdf160 <- mapM (blackBoxPullbackLayer True  160 mapT3) vSrc
  (_, xorBin96)  <- measureLayerError bbBin96  vExact
  (_, xorSdf160) <- measureLayerError bbSdf160 vExact
  let items = C.Path2DItem (rectCmds 0 0 w h) (Just colBg) C.FillNonZero Nothing
            : concat [ panelBoxItems x y0 sz | x <- xs ]
            ++ concatMap (\l -> compsToItems (toCell x1) (layerColor l) (layerComps l)) bbBin96
            ++ concatMap (\l -> compsToItems (toCell x2) (layerColor l) (layerComps l)) bbBin224
            ++ concatMap (\l -> compsToItems (toCell x3) (layerColor l) (layerComps l)) bbSdf160
            ++ concatMap (\l -> compsToItems (toCell x4) (C.Color 0.86 0.88 0.91 1.0) (layerComps l)) vExact
            ++ compsToItems (toCell x4) (C.Color 0.85 0.15 0.20 0.85) xorBin96
            ++ compsToItems (toCell x4) (C.Color 0.02 0.62 0.54 0.95) xorSdf160
            ++ [ panelFrameItem x y0 sz | x <- xs ]
  panel w h [layer items []]

-- | Standalone Sub-demo 4: regionSignedDistance superpowers row.
sdfSubDemo :: Figure
sdfSubDemo = do
  let w = 760.0; h = 220.0; sz = 166.0; y0 = 32.0
      xs = [24.0, 206.0, 388.0, 570.0]
  glyphB <- buildGlyphB
  (row4Items, _) <- buildSdfShowcaseRow sz (24.0, 206.0, 388.0, 570.0) y0 glyphB
  let items = C.Path2DItem (rectCmds 0 0 w h) (Just colBg) C.FillNonZero Nothing
            : concat [ panelBoxItems x y0 sz | x <- xs ]
            ++ row4Items
            ++ [ panelFrameItem x y0 sz | x <- xs ]
  panel w h [layer items []]
