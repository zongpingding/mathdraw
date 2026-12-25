-- Stress boundary exploration: pure Haskell (-O2 -threaded) parallel RGB24
-- streaming directly into an ffmpeg H.264 MP4 encoder pipe (30 fps x 10 s).
-- Companion baseline to MandelbrotMdvaStressAnim demonstrating that high-entropy
-- pixel-stream video encoding belongs outside MathDraw's vector MDVA container.
module Main (main) where

import Control.Concurrent (forkIO, getNumCapabilities, newEmptyMVar, putMVar, takeMVar)
import Control.Monad (forM_, replicateM)
import qualified Data.ByteString as BS
import Data.ByteString.Internal (unsafeCreate)
import Data.Word (Word8)
import Foreign.Ptr (Ptr)
import Foreign.Storable (pokeByteOff)
import GHC.Clock (getMonotonicTime)
import System.Directory (createDirectoryIfMissing)
import System.Environment (getArgs)
import System.Exit (ExitCode (..), die)
import System.IO (hClose, hFlush)
import System.Process (CreateProcess (..), StdStream (..), createProcess, proc, waitForProcess)
import Text.Printf (printf)

pxW, pxH :: Int
pxW = 640
pxH = 400

-- Verified Seahorse Valley double-spiral coordinate (explosive filigree at 10^8x)
targetRe, targetIm :: Double
targetRe = -0.743643887037151
targetIm =  0.131825904205330

maxLogZoom :: Double
maxLogZoom = 8.0

renderFrameRGB :: Int -> Int -> BS.ByteString
renderFrameRGB nFrames k =
  let u = if nFrames <= 1 then 0.0 else fromIntegral k / fromIntegral (nFrames - 1)
      lz = maxLogZoom * u
      halfW = 1.65 * (10.0 ** (-lz))
      halfH = halfW * (fromIntegral pxH / fromIntegral pxW)
      maxIt = 96 + floor (1180.0 * (u ** 1.30))
      reMin = targetRe - halfW
      imMax = targetIm + halfH
      dRe = (2.0 * halfW) / fromIntegral pxW
      dIm = (2.0 * halfH) / fromIntegral pxH
      invLog2 = 1.0 / log 2.0
      phaseShift = 0.35 * u
      barLimit = floor (fromIntegral (pxW - 24) * u) :: Int
  in unsafeCreate (pxW * pxH * 3) $ \ptr ->
       let goRow iy
             | iy >= pxH = pure ()
             | otherwise = do
                 let ci = imMax - (fromIntegral iy + 0.5) * dIm
                     rowOff = iy * pxW * 3
                     inBarY = iy >= pxH - 11 && iy < pxH - 7
                 ci `seq` rowOff `seq` inBarY `seq` goCol rowOff ci inBarY 0
                 goRow (iy + 1)
           goCol rowOff ci inBarY ix
             | ix >= pxW = pure ()
             | otherwise = do
                 let cr = reMin + (fromIntegral ix + 0.5) * dRe
                     (r0, g0, b0) = pixelColor cr ci maxIt invLog2 phaseShift
                     (r, g, b) =
                       if inBarY && ix >= 12 && ix < pxW - 12
                         then if ix - 12 <= barLimit
                                then (92, 224, 250)
                                else (16, 22, 38)
                         else (r0, g0, b0)
                     off = rowOff + ix * 3
                 cr `seq` off `seq` r `seq` g `seq` b `seq` do
                   pokeByteOff (ptr :: Ptr Word8) off r
                   pokeByteOff (ptr :: Ptr Word8) (off + 1) g
                   pokeByteOff (ptr :: Ptr Word8) (off + 2) b
                 goCol rowOff ci inBarY (ix + 1)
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

main :: IO ()
main = do
  args <- getArgs
  (fps, count, dir, name) <- case args of
    []         -> pure (30, 300, "review/mandelbrot-ffmpeg-stress", "mandelbrot_ffmpeg_stress")
    ["sample"] -> pure (30, 15, "review/mandelbrot-ffmpeg-stress", "mandelbrot_ffmpeg_stress_sample")
    _          -> die "usage: mandelbrot_ffmpeg_stress [sample]"
  createDirectoryIfMissing True dir
  let outMp4 = dir ++ "/" ++ name ++ ".mp4"
      ffArgs =
        [ "-y", "-loglevel", "warning"
        , "-f", "rawvideo", "-pix_fmt", "rgb24"
        , "-s", show pxW ++ "x" ++ show pxH
        , "-r", show fps, "-i", "-"
        , "-c:v", "libx264", "-pix_fmt", "yuv420p"
        , "-crf", "18", "-preset", "veryfast", "-movflags", "+faststart"
        , outMp4
        ]
  caps <- getNumCapabilities
  let batchSz = max 2 (caps * 2)
  t0 <- getMonotonicTime
  (mIn, _, _, ph) <- createProcess (proc "ffmpeg" ffArgs) { std_in = CreatePipe }
  hIn <- case mIn of
    Nothing -> die "failed to open stdin pipe to ffmpeg"
    Just h  -> pure h
  let streamBatch k0
        | k0 >= count = pure ()
        | otherwise = do
            let ks = [k0 .. min (count - 1) (k0 + batchSz - 1)]
            mvars <- replicateM (length ks) newEmptyMVar
            forM_ (zip ks mvars) $ \(k, mv) ->
              forkIO $ do
                let bs = renderFrameRGB count k
                bs `seq` putMVar mv bs
            forM_ mvars $ \mv -> do
              bs <- takeMVar mv
              BS.hPut hIn bs
            streamBatch (k0 + batchSz)
  streamBatch 0
  hFlush hIn
  hClose hIn
  code <- waitForProcess ph
  t1 <- getMonotonicTime
  case code of
    ExitFailure c -> die ("ffmpeg exited with code " ++ show c)
    ExitSuccess -> do
      let dt = t1 - t0
      printf "FFmpeg stress: %dx%d x %d frames in %.2f s (%.2f ms/frame, %.2f fps) -> %s\n"
        pxW pxH count dt (dt * 1000.0 / fromIntegral count) (fromIntegral count / dt) outMp4
