-- Stress boundary exploration: 30 fps x 10 s (300 frames) Mandelbrot deep-zoom
-- via MathDraw's native MDVA v1.1 pipeline (assetPixels + PolicyPreserveAssets +
-- cached LaTeX HUD). Demonstrates that vector HUD compresses compactly while
-- per-frame high-entropy lossless PNG rasters dominate MDVA size and throughput.
module Main (main) where

import qualified Data.ByteString as BS
import Data.ByteString.Internal (unsafeCreate)
import Data.Word (Word8)
import Foreign.Ptr (Ptr)
import Foreign.Storable (pokeByteOff)
import GHC.Clock (getMonotonicTime)
import qualified MathDraw.Core as C
import MathDraw.Lab (rgba, strokeOf)
import MathDraw.Lab.Runner
  ( daemonSocketFromEnv
  , defaultMdvaSpec
  , exportAnimHtmlParWith
  )
import System.Directory (createDirectoryIfMissing)
import System.Environment (getArgs)
import System.Exit (die)
import Text.Printf (printf)

pxW, pxH :: Int
pxW = 480
pxH = 300

vpW, vpH :: Double
vpW = fromIntegral pxW
vpH = fromIntegral pxH

-- Verified Seahorse Valley double-spiral coordinate (explosive filigree at 10^8x)
targetRe, targetIm :: Double
targetRe = -0.743643887037151
targetIm =  0.131825904205330

maxLogZoom :: Double
maxLogZoom = 8.0

frameParams :: Int -> Int -> (Double, Double, Double, Int)
frameParams nFrames k =
  let u = if nFrames <= 1 then 0.0 else fromIntegral k / fromIntegral (nFrames - 1)
      lz = maxLogZoom * u
      halfW = 1.65 * (10.0 ** (-lz))
      maxIt = 96 + floor (1180.0 * (u ** 1.30))
  in u `seq` lz `seq` halfW `seq` maxIt `seq` (u, lz, halfW, maxIt)

renderMandelbrotRGB :: Int -> Int -> BS.ByteString
renderMandelbrotRGB nFrames k =
  let (u, _, halfW, maxIt) = frameParams nFrames k
      halfH = halfW * (fromIntegral pxH / fromIntegral pxW)
      reMin = targetRe - halfW
      imMax = targetIm + halfH
      dRe = (2.0 * halfW) / fromIntegral pxW
      dIm = (2.0 * halfH) / fromIntegral pxH
      invLog2 = 1.0 / log 2.0
      phaseShift = 0.35 * u
  in unsafeCreate (pxW * pxH * 3) $ \ptr ->
       let goRow iy
             | iy >= pxH = pure ()
             | otherwise = do
                 let ci = imMax - (fromIntegral iy + 0.5) * dIm
                     rowOff = iy * pxW * 3
                 ci `seq` rowOff `seq` goCol rowOff ci 0
                 goRow (iy + 1)
           goCol rowOff ci ix
             | ix >= pxW = pure ()
             | otherwise = do
                 let cr = reMin + (fromIntegral ix + 0.5) * dRe
                     (r, g, b) = pixelColor cr ci maxIt invLog2 phaseShift
                     off = rowOff + ix * 3
                 cr `seq` off `seq` r `seq` g `seq` b `seq` do
                   pokeByteOff (ptr :: Ptr Word8) off r
                   pokeByteOff (ptr :: Ptr Word8) (off + 1) g
                   pokeByteOff (ptr :: Ptr Word8) (off + 2) b
                 goCol rowOff ci (ix + 1)
       in goRow 0

{-# INLINE pixelColor #-}
pixelColor :: Double -> Double -> Int -> Double -> Double -> (Word8, Word8, Word8)
pixelColor cr ci maxIt invLog2 phaseShift =
  let q = (cr - 0.25) * (cr - 0.25) + ci * ci
      inCardioid = q * (q + (cr - 0.25)) <= 0.25 * ci * ci
      inBulb = (cr + 1.0) * (cr + 1.0) + ci * ci <= 0.0625
  in q `seq` if inCardioid || inBulb
       then (6, 8, 16)
       else iterateZ 0 0.0 0.0 0.0 0.0 0.0 0.0 8
  where
    iterateZ n zr zi zr2 zi2 oldR oldI period
      | n >= maxIt = (6, 8, 16)
      | zr2 + zi2 > 64.0 =
          let r2 = zr2 + zi2
              nu = fromIntegral n + 1.0 - log (0.5 * log r2 * invLog2) * invLog2
              t = 0.055 * nu + phaseShift
              rr = clampByte (0.50 + 0.48 * cos (6.28318530718 * (t + 0.00)))
              gg = clampByte (0.48 + 0.48 * cos (6.28318530718 * (t + 0.14)))
              bb = clampByte (0.56 + 0.44 * cos (6.28318530718 * (t + 0.34)))
          in rr `seq` gg `seq` bb `seq` (rr, gg, bb)
      | otherwise =
          let zi' = 2.0 * zr * zi + ci
              zr' = zr2 - zi2 + cr
              zr2' = zr' * zr'
              zi2' = zi' * zi'
          in zr' `seq` zi' `seq` zr2' `seq` zi2' `seq`
               if abs (zr' - oldR) < 1.0e-12 && abs (zi' - oldI) < 1.0e-12
                 then (6, 8, 16)
                 else if n >= period
                   then iterateZ (n + 1) zr' zi' zr2' zi2' zr' zi' (period * 2)
                   else iterateZ (n + 1) zr' zi' zr2' zi2' oldR oldI period

{-# INLINE clampByte #-}
clampByte :: Double -> Word8
clampByte v
  | v <= 0.0 = 0
  | v >= 1.0 = 255
  | otherwise = floor (v * 255.0 + 0.5)

-- Pre-rendered LaTeX glyph cache (compiled once per worker: zero per-frame pdflatex overhead).
data HudCache = HudCache
  { hcTitle :: C.Asset2D
  , hcIter  :: C.Asset2D
  , hcDot   :: C.Asset2D
  , hcMult  :: C.Asset2D
  , hcDigs  :: [C.Asset2D]
  }

initHudCache :: C.Draw HudCache
initHudCache = do
  titleA <- C.assetFormula C.FormulaLaTeX "$z_{n+1} = z_n^2 + c$"
  iterA <- C.assetFormula C.FormulaLaTeX "$N_{\\max} =$"
  dotA <- C.assetFormula C.FormulaLaTeX "$.$"
  multA <- C.assetFormula C.FormulaLaTeX "$\\times$"
  digsA <- mapM (\d -> C.assetFormula C.FormulaLaTeX ("$" ++ show d ++ "$")) ([0 .. 9] :: [Int])
  pure (HudCache titleA iterA dotA multA digsA)

rectPath :: Double -> Double -> Double -> Double -> Maybe C.Color -> Maybe C.StrokeStyle -> C.OverlayNode
rectPath x y w h mFill mStroke =
  C.OverlayPath $ C.Path2DItem
    [ C.MoveTo (x, y)
    , C.LineTo (x + w, y)
    , C.LineTo (x + w, y + h)
    , C.LineTo (x, y + h)
    , C.ClosePath
    ]
    mFill C.FillNonZero mStroke

segPath :: C.Color -> Double -> C.Pt2 -> C.Pt2 -> C.OverlayNode
segPath col w a b =
  C.OverlayPath $ C.Path2DItem [C.MoveTo a, C.LineTo b] Nothing C.FillNonZero (Just (strokeOf col w))

stampGlyph :: C.Asset2D -> Double -> Double -> Double -> C.Color -> (C.OverlayNode, Double)
stampGlyph a x y sc col =
  let (w0, h0) = C.assetSizePt a
      w = w0 * sc
      h = h0 * sc
  in (C.OverlayStamp (C.StampedAsset2D x y w h a (Just col)), w)

stampNumber :: HudCache -> String -> Double -> Double -> Double -> C.Color -> ([C.OverlayNode], Double)
stampNumber hc str x0 y sc col = go str x0 []
  where
    go [] x acc = (reverse acc, x - x0)
    go (ch : rest) x acc =
      let mAsset = case ch of
            '.' -> Just (hcDot hc)
            c | c >= '0' && c <= '9' -> Just (hcDigs hc !! (fromEnum c - fromEnum '0'))
            _ -> Nothing
      in case mAsset of
           Nothing -> go rest x acc
           Just a ->
             let (nd, w) = stampGlyph a x y sc col
             in go rest (x + w + 0.6) (nd : acc)

renderFrame :: Int -> HudCache -> Int -> C.Draw C.Box2D
renderFrame nFrames hc k = do
  let (u, lz, _, maxIt) = frameParams nFrames k
      rgb = renderMandelbrotRGB nFrames k
  pixAsset <- rgb `seq` C.assetPixels (C.PixelSpec pxW pxH C.RGB8 True) rgb
  let imgNode = C.OverlayStamp (C.StampedAsset2D 0.0 0.0 vpW vpH pixAsset Nothing)
      hudBg = rgba 0.04 0.06 0.12 0.72
      hudEdge = strokeOf (rgba 0.85 0.92 1.0 0.30) 0.55
      white = rgba 0.96 0.98 1.0 0.96
      cyan = rgba 0.42 0.88 0.98 0.96
      gold = rgba 0.98 0.80 0.36 0.96

      -- Bottom-left formula pill (y increases upward in Overlay2D)
      (titleNode, titleW) = stampGlyph (hcTitle hc) 15.0 13.0 0.72 white
      blPill = rectPath 8.0 8.0 (titleW + 14.0) 20.0 (Just hudBg) (Just hudEdge)

      -- Bottom-right live Zoom (10^{k.kk}x) and MaxIter pill
      brW = 152.0
      brX = vpW - brW - 8.0
      brPill = rectPath brX 8.0 brW 20.0 (Just hudBg) (Just hudEdge)
      (nTen, wTen) = stampNumber hc "10" (brX + 7.0) 12.5 0.68 cyan
      lzStr = printf "%.2f" lz
      (nExp, wExp) = stampNumber hc lzStr (brX + 7.0 + wTen + 0.6) 17.5 0.46 gold
      (nMult, _) = stampGlyph (hcMult hc) (brX + 7.0 + wTen + wExp + 2.0) 13.0 0.62 cyan
      (nEq, wEq) = stampGlyph (hcIter hc) (brX + 70.0) 12.5 0.62 white
      (nIt, _) = stampNumber hc (show maxIt) (brX + 70.0 + wEq + 1.5) 13.0 0.62 white

      -- Subtle center reticle with open gap
      cx = 0.5 * vpW
      cy = 0.5 * vpH
      retCol = rgba 1.0 1.0 1.0 0.38
      reticle =
        [ segPath retCol 0.55 (cx - 14.0, cy) (cx - 5.0, cy)
        , segPath retCol 0.55 (cx + 5.0, cy) (cx + 14.0, cy)
        , segPath retCol 0.55 (cx, cy - 14.0) (cx, cy - 5.0)
        , segPath retCol 0.55 (cx, cy + 5.0) (cx, cy + 14.0)
        ]

      -- Top log-zoom progress bar
      barW = vpW - 24.0
      barX = 12.0
      barY = vpH - 12.0
      barTrack = rectPath barX barY barW 3.2 (Just (rgba 0.04 0.06 0.12 0.65)) Nothing
      barFill = rectPath barX barY (max 2.0 (barW * u)) 3.2 (Just cyan) Nothing

      nodes = [imgNode, blPill, titleNode, brPill]
              ++ nTen ++ nExp ++ [nMult, nEq] ++ nIt
              ++ reticle
              ++ [barTrack, barFill]
  C.renderOverlay (C.Viewport vpW vpH) (C.Overlay2DLayer Nothing C.FillNonZero 1.0 nodes)

main :: IO ()
main = do
  args <- getArgs
  (fps, count, dir, name) <- case args of
    []         -> pure (30, 300, "review/mandelbrot-mdva-stress", "mandelbrot_mdva_stress")
    ["sample"] -> pure (2, 6, "review/mandelbrot-mdva-stress", "mandelbrot_mdva_stress_sample")
    _          -> die "usage: mandelbrot_mdva_stress [sample]"
  createDirectoryIfMissing True dir
  sock <- daemonSocketFromEnv
  let outHtml = dir ++ "/" ++ name ++ ".html"
      spec = (defaultMdvaSpec fps)
        { C.mdvaExportPolicy = C.PolicyPreserveAssets
        , C.mdvaPlaybackMode = C.PlaybackLoop
        , C.mdvaBackground = C.Color 0.02 0.03 0.06 1.0
        }
  t0 <- getMonotonicTime
  res <- exportAnimHtmlParWith sock outHtml
           (Just "Mandelbrot Deep Zoom Stress (Native MDVA + Cached LaTeX HUD)")
           spec count initHudCache (renderFrame count)
  t1 <- getMonotonicTime
  let elapsed = t1 - t0
  case res of
    Left err -> die ("MDVA stress animation failed: " ++ show err)
    Right rep -> do
      printf "MDVA stress: %d frames in %.2f s (%.2f ms/frame, %.2f fps)\n"
        count elapsed (elapsed * 1000.0 / fromIntegral count) (fromIntegral count / elapsed)
      putStrLn ("MDVA report: unique_rasters=" ++ show (C.animUniqueRasters rep)
                ++ ", total_bytes=" ++ show (C.animTotalFileBytes rep))
