module Main (main) where

import Control.Exception (bracket)
import Control.Monad (unless, replicateM_)
import qualified Data.ByteString as BS
import MathDraw.Core
import System.Directory (getTemporaryDirectory, removeFile)
import System.Exit (die)
import System.IO (hClose, openBinaryTempFile)

sessionChecks :: Draw Bool
sessionChecks = do
  let ball r = sphere defaultSphere { sphRadius = r, sphUSegs = 16, sphVSegs = 8 }
      moved = translate3d (10,0,0) (ball 1)
      inst g = instancedMesh g [(mat4FromPosDirScale (0,0,0) (0,0,1) 1, Nothing)]
      extent ((lo,_,_), (hi,_,_)) = (lo,hi)
  a <- boundingBox moved
  b <- scale3d (1,1,1) moved >>= boundingBox
  c <- projectMeshOntoPlane (planeZ 0) moved >>= boundingBox
  x <- inst (ball 1) >>= scale3d (2,2,2) >>= boundingBox
  y <- inst (ball 2) >>= scale3d (2,2,2) >>= boundingBox
  pure (a == b && extent a == (9,11) && extent c == (9,11)
        && extent x == (-2,2) && extent y == (-4,4))

checkGlb :: IO ()
checkGlb = do
  tmp <- getTemporaryDirectory
  bracket (openBinaryTempFile tmp "mathdraw.glb") (removeFile . fst) $ \(path, file) -> do
    hClose file
    result <- runMathDrawDefault $ do
      shape <- cone (0,0,0) 1 0 2 12 1 True
      outputGlb path (meshNode shape)
    either (die . show) pure result
    bytes <- BS.readFile path
    unless (BS.take 8 bytes == BS.pack [103,108,84,70,2,0,0,0] && BS.length bytes > 20)
      (die "Expected a binary glTF 2.0 file")

checkSession :: IO ()
checkSession = do
  result <- runMathDrawDefault sessionChecks
  case result of
    Left err -> die (show err)
    Right ok -> unless ok (die "Translation or instance cache regression")

main :: IO ()
main = replicateM_ 2 checkSession >> checkGlb
