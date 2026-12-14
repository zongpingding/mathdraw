{-# LANGUAGE BangPatterns #-}
module Main where

import Data.Time.Clock (diffUTCTime, getCurrentTime)
import MathDraw.Core
import System.Environment (getArgs)

-- =========================================================================
-- Mandelbrot Set 2D Extreme Stress Test (Asymptote 159650 reproduction)
-- Pure MathDraw.Core API:
--   Mode "overlay": 1:1 Asymptote equivalent via `render2dOverlay` (N*N Path2DItem boxes)
--   Mode "gouraud": Flat 2D vertex-colored `paramSurfaceNum` + `Gouraud` + `orthoCamera`
-- Separate timing for Haskell Mandelbrot computation vs MathDraw Engine + PDF export!
-- =========================================================================

-- Smooth escape-time iteration matching Asymptote source (with NaN-safe interior handling)
mandelColor :: Int -> Double -> Double -> Color
mandelColor !maxIter !cx !cy = go cx cy 0
  where
    !logN = log 128.0 -- Keep exact Asymptote color scale even when maxIter = 512 / 1024!
    !log2 = log 2.0
    go !zx !zy !n =
      let !zx2 = zx * zx
          !zy2 = zy * zy
          !r2  = zx2 + zy2
      in if r2 >= 4.0 || n >= maxIter
           then
             if n >= maxIter
               then rgb 0.0 0.0 0.0
               else
                 let !zx'  = zx2 - zy2 + cx
                     !zy'  = 2.0 * zx * zy + cy
                     !r2'  = zx' * zx' + zy' * zy'
                     !nu   = if r2' > 1.0
                               then let !inner = 0.5 * log r2' / logN
                                    in if inner > 1.0e-12
                                         then fromIntegral (n + 1) - log inner / log2
                                         else fromIntegral (n + 1)
                               else fromIntegral (n + 1)
                     !res  = nu / 128.0
                     clamp01 v = max 0.0 (min 1.0 v)
                 in rgb (clamp01 (sin (res * 4.0)))
                        (clamp01 (sin (res * 5.0)))
                        (clamp01 (sin (res * 6.0)))
           else
             let !zx' = zx2 - zy2 + cx
                 !zy' = 2.0 * zx * zy + cy
             in go zx' zy' (n + 1)

-- Build N*N filled 2D rectangles (exact Asymptote fill(box((x,y),(x+2,y+2)), ...))
buildOverlayItems :: Int -> Int -> Double -> [Path2DItem]
buildOverlayItems !gridN !maxIter !sizePt =
  let !cell = sizePt / fromIntegral gridN
      !pad  = cell * 1.08 -- tiny overlap to eliminate subpixel anti-aliasing seams
      !invN = 3.0 / fromIntegral gridN
  in [ let !cx  = fromIntegral ix * invN - 2.0
           !cy  = fromIntegral iy * invN - 1.5
           !col = mandelColor maxIter cx cy
           !x0  = fromIntegral ix * cell
           !y0  = fromIntegral iy * cell
           !x1  = x0 + pad
           !y1  = y0 + pad
           !cmds = [moveTo (x0, y0), lineTo (x1, y0), lineTo (x1, y1), lineTo (x0, y1), closePath]
       in path2dItem cmds (Just col) Nothing
     | iy <- [0 .. gridN - 1]
     , ix <- [0 .. gridN - 1]
     ]

-- Run pure 2D overlay benchmark
runOverlay :: Int -> Int -> FilePath -> IO ()
runOverlay !gridN !maxIter outPdf = do
  let !sizePt = 300.0
  t0 <- getCurrentTime
  let !items = buildOverlayItems gridN maxIter sizePt
      -- Force full list evaluation before sending to daemon so compute time is cleanly separated
      !cnt   = length items
  t1 <- getCurrentTime
  res <- runMathDrawDefault $ do
    let layer = Overlay2DLayer Nothing items []
    diag <- render2dOverlay (Viewport sizePt sizePt) layer
    outputPdf outPdf diag
  t2 <- getCurrentTime
  case res of
    Left err -> putStrLn ("ERROR: " ++ show err)
    Right () -> do
      let compMs = realToFrac (diffUTCTime t1 t0) * 1000.0 :: Double
          engMs  = realToFrac (diffUTCTime t2 t1) * 1000.0 :: Double
      putStrLn $ "OVERLAY " ++ show gridN ++ "x" ++ show gridN
              ++ " (items=" ++ show cnt ++ ", N=" ++ show maxIter ++ ")"
              ++ " | Compute: " ++ show (round compMs :: Int) ++ " ms"
              ++ " | Engine+IPC+PDF: " ++ show (round engMs :: Int) ++ " ms"

-- Run flat 2D Gouraud mesh benchmark (native binary PDF Type 4 Gouraud shading!)
runGouraud :: Int -> Int -> FilePath -> IO ()
runGouraud !gridN !maxIter outPdf = do
  t0 <- getCurrentTime
  let !invN = 3.0 / fromIntegral gridN
      -- paramSurfaceNum with (gridN, gridN) produces (gridN+1)*(gridN+1) vertices in v-outer, u-inner order
      !cols =
        [ let Color r g b _ = mandelColor maxIter (fromIntegral ix * invN - 2.0) (fromIntegral iy * invN - 1.5) in (r, g, b)
        | iy <- [0 .. gridN]
        , ix <- [0 .. gridN]
        ]
      !vCnt = length cols
  t1 <- getCurrentTime
  res <- runMathDrawDefault $ do
    rawPlane <- paramSurfaceNum (\u v -> (u, v, 0.0)) (-2.0, 1.0) (-1.5, 1.5) (gridN, gridN) (False, False)
    colored  <- setVertexColors rawPlane cols
    let mat = defaultMat
          { matBaseColor = white
          , matSpecular  = 0.0
          , matShading   = Gouraud
          }
        cam = orthoCamera (-0.5, 0.0, 10.0) (-0.5, 0.0, 0.0) 1.5
        scene =
          (meshNode colored |> material mat)
          |> camera cam
          |> lighting (LightingSpec (0.0, 0.0, 1.0) 1.0 0.0)
          |> tuning (defaultTuning { tunPanelBorderWidthPt = 0.0 })
    diag <- renderWith defaultRenderOptions (Viewport 300.0 300.0) scene
    outputPdf outPdf diag
  t2 <- getCurrentTime
  case res of
    Left err -> putStrLn ("ERROR: " ++ show err)
    Right () -> do
      let compMs = realToFrac (diffUTCTime t1 t0) * 1000.0 :: Double
          engMs  = realToFrac (diffUTCTime t2 t1) * 1000.0 :: Double
      putStrLn $ "GOURAUD " ++ show gridN ++ "x" ++ show gridN
              ++ " (verts=" ++ show vCnt ++ ", tris=" ++ show (2 * gridN * gridN) ++ ", N=" ++ show maxIter ++ ")"
              ++ " | Compute: " ++ show (round compMs :: Int) ++ " ms"
              ++ " | Engine+IPC+PDF: " ++ show (round engMs :: Int) ++ " ms"

main :: IO ()
main = do
  args <- getArgs
  case args of
    [mode, gStr, nStr, outPdf] ->
      let g = read gStr
          n = read nStr
      in case mode of
           "overlay" -> runOverlay g n outPdf
           "gouraud" -> runGouraud g n outPdf
           _         -> putStrLn "Usage: mandelbrot_demo [overlay|gouraud] gridN maxIter out.pdf"
    _ -> runOverlay 300 512 "/tmp/mandelbrot_overlay_300.pdf"
