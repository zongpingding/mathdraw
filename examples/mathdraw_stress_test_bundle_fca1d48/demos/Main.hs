module Main where

import MathDraw.Core
import Data.List (intercalate)
import System.Directory (createDirectoryIfMissing, makeAbsolute)
import System.Environment (getArgs)
import System.Exit (die)
import System.FilePath ((</>), (<.>))
import Text.Read (readMaybe)
import qualified NormalSectionDemo
import qualified RuledRodsDemo
import qualified BlowupDemo
import qualified SignpostDemo
import qualified MollySpiralDemo
import qualified OctaMoleculeDemo
import qualified KeplerDemo
import qualified PerforatedCubeDemo
import qualified MandelbrotDemo

figures :: [(String, Draw Diagram2D)]
figures =
  [ ("01", NormalSectionDemo.buildScene)
  , ("02", RuledRodsDemo.buildScene Faceted)
  , ("02-gouraud", RuledRodsDemo.buildScene Gouraud)
  , ("03", BlowupDemo.buildScene False)
  , ("03-grid", BlowupDemo.buildScene True)
  , ("04", SignpostDemo.buildScene True)
  , ("04-default", SignpostDemo.buildScene False)
  , ("04-markers", SignpostDemo.markerProof)
  , ("05", MollySpiralDemo.buildScene False)
  , ("05-reverse", MollySpiralDemo.buildScene True)
  , ("06", OctaMoleculeDemo.buildScene OctaMoleculeDemo.Shaded)
  , ("06-clear", OctaMoleculeDemo.buildScene OctaMoleculeDemo.Clear)
  , ("06-premix", OctaMoleculeDemo.buildScene OctaMoleculeDemo.Premixed)
  , ("07", KeplerDemo.buildScene KeplerDemo.TwoColor)
  , ("07-single", KeplerDemo.buildScene KeplerDemo.Single)
  , ("07-double", KeplerDemo.buildScene KeplerDemo.DoubleWall)
  , ("08", PerforatedCubeDemo.buildScene False)
  , ("08-double", PerforatedCubeDemo.buildScene True)
  ]

select :: [String] -> Maybe (Draw Diagram2D)
select [fig] = lookup fig figures
select ["09", mode, grid, limit] = do
  n <- readMaybe grid
  k <- readMaybe limit
  if mode `elem` ["overlay", "gouraud", "raster"] && n > 0 && k > 0
    then Just (MandelbrotDemo.buildScene mode n k)
    else Nothing
select _ = Nothing

main :: IO ()
main = do
  args <- getArgs
  case args of
    [dir,fmt,"05-relief"] | fmt `elem` ["pdf","svg"] -> do
      root <- makeAbsolute dir
      createDirectoryIfMissing True root
      let path = root </> "05-relief" <.> fmt
      result <- runMathDrawDefault $ do
        scene <- MollySpiralDemo.reliefScene
        page <- renderWith defaultRender (viewport (mm 174) (mm 70)) scene
        if fmt == "svg" then outputSvg path page else do
          outputPdf path page
          outputGlb (root </> "05-relief.glb") scene
      either (die . show) (const (putStrLn path)) result
    dir:fmt:params | Just build <- select params, fmt `elem` ["pdf", "svg"] -> do
      root <- makeAbsolute dir
      createDirectoryIfMissing True root
      let path = root </> intercalate "-" params <.> fmt
          export
            | fmt == "svg" = outputSvg
            | params == ["04"] = outputPdfTexWithLabels
            | otherwise = outputPdf
          outputPdfTexWithLabels file diagram = do
            outputPdf file diagram
            (base, labels) <- SignpostDemo.panels True True
            outputPdfTex (root </> "04-publication.pdf") labels base
      result <- runMathDrawDefault (build >>= export path)
      either (die . show) (const (putStrLn path)) result
    _ -> die "Usage: mathdraw-stress DIR pdf|svg (01..08 | 09 overlay|gouraud|raster GRID ITERATIONS)"
