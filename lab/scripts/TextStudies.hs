module Main (main) where

import Control.Monad (forM_)
import qualified MathDraw.Core as C
import MathDraw.Lab.Runner (daemonSocketFromEnv)
import System.Environment (getArgs)
import System.Exit (die)
import qualified BidiParagraphDemo
import qualified PositionedProof
import qualified RegionTypesettingDemo
import qualified TypographyDemo

main :: IO ()
main = do
  [dir] <- getArgs
  socket <- daemonSocketFromEnv
  let demo fig = do box <- fig
                    pure (box,"combined")
      studies = [ ("TypographyDemo",demo TypographyDemo.figure)
                , ("RegionTypesettingDemo",demo RegionTypesettingDemo.figure)
                , ("BidiParagraphDemo",BidiParagraphDemo.study)
                ]
  resProof <- C.runMathDraw socket $ C.withScope C.ReleaseAll $ do
    box <- PositionedProof.figure
    C.shipoutSvg (dir ++ "/positioned.svg") box
    _ <- C.shipoutPdf (dir ++ "/positioned-outlines.pdf") (C.PdfSpec C.PdfOutlines Nothing) box
    C.shipoutPdf (dir ++ "/positioned.pdf") (C.PdfSpec C.PdfRequireEmbedded Nothing) box
  either (die . show) (writeFile (dir ++ "/positioned.txt") . show) resProof
  forM_ studies $ \(name,study) -> do
    putStrLn name
    let path = dir ++ "/" ++ name
    res <- C.runMathDraw socket $ C.withScope C.ReleaseAll $ do
      (box,measurement) <- study
      report <- C.shipoutPdf (path ++ ".pdf") (C.PdfSpec C.PdfRequireEmbedded Nothing) box
      C.shipoutSvg (path ++ ".svg") box
      pure (measurement,report)
    either (die . show) (writeFile (path ++ ".txt") . show) res
