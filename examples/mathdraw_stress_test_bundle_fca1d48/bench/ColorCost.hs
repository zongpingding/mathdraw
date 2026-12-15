module Main where

import Control.Exception (evaluate)
import Data.Array (Array, listArray, (!))
import Data.List (foldl')
import MathDraw.Core
import System.CPUTime (getCPUTime)
import System.Environment (getArgs)

mix :: Double -> Color -> Color -> Color
mix f (Color r g b _) (Color x y z _) = rgb (r+f*(x-r)) (g+f*(y-g)) (b+f*(z-b))

interpolate :: Int -> (Int -> Color) -> Double -> Color
interpolate n sample t =
  let x = max 0 (min 1 t) * fromIntegral n
      i = min (n-1) (floor x)
  in mix (x-fromIntegral i) (sample i) (sample (i+1))

table :: Int -> (Double -> Color) -> Double -> Color
table n f =
  let lut = listArray (0,n) [f (fromIntegral i/fromIntegral n) | i <- [0..n]] :: Array Int Color
  in interpolate n (lut !)

source :: String -> Double -> Color
source "builtin" = evalColormapHs Viridis
source "constant" = const coral
source "long" = interpolate 256 (stops !!)
  where stops = [rgb (sin x * 0.5 + 0.5) (cos x * 0.5 + 0.5) 0 | i <- [0..256::Int], let x = fromIntegral i / 8]
source _ = error "unknown palette"

errorAt :: (Double -> Color) -> (Double -> Color) -> Double -> Double
errorAt direct lut t =
  let Color r g b _ = direct t
      Color x y z _ = lut t
  in maximum [abs (x-r), abs (y-g), abs (z-b)]

main :: IO ()
main = do
  [name,method] <- getArgs
  let direct = source name
      lut = table 256 direct
      sample = case method of
        "direct" -> direct
        "table" -> lut
        _ -> error "unknown method"
      accumulate acc i = case sample (fromIntegral i/1000000) of
        Color r g b _ -> acc+r+g+b
  start <- getCPUTime
  result <- evaluate (foldl' accumulate 0 [0..999999::Int])
  end <- getCPUTime
  let err = maximum [errorAt direct lut (fromIntegral i/4096) | i <- [-1..4097::Int]]
  print (name,method,result,fromIntegral (end-start)/1e9 :: Double,err)
