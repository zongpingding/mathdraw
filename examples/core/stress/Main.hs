module Main where

import Control.Exception (finally)
import Data.List (intercalate)
import Data.Maybe (fromMaybe)
import MathDraw.Core
import System.Directory (createDirectoryIfMissing, doesDirectoryExist, makeAbsolute, removeDirectoryRecursive)
import System.Environment (getArgs, lookupEnv)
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
import qualified DodecaNetDemo
import qualified Region2Demo
import qualified ChainedBoolDemo

figures :: [(String, Draw Box2D)]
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
  , ("10", DodecaNetDemo.buildNetPage)
  , ("11", Region2Demo.buildScene)
  , ("12", ChainedBoolDemo.buildScene)
  ]

select :: [String] -> Maybe (Draw Box2D)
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
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  case args of
    [dir, fmt, "10-anim"] | fmt `elem` ["pdf", "svg"] -> do
      root <- makeAbsolute dir
      createDirectoryIfMissing True root
      let path = root </> "10-anim" <.> fmt
          tmpDir = root </> ".dodeca-anim-tmp"
      createDirectoryIfMissing True tmpDir
      let cleanup = do
            ex <- doesDirectoryExist tmpDir
            if ex then removeDirectoryRecursive tmpDir else pure ()
      finally
        (do result <- runMathDraw sock (DodecaNetDemo.renderAnimFrames tmpDir fmt)
            either (die . show) pure result
            DodecaNetDemo.packageAnim tmpDir fmt path
            putStrLn path)
        cleanup
    [dir, fmt, "05-relief"] | fmt `elem` ["pdf", "svg"] -> do
      root <- makeAbsolute dir
      createDirectoryIfMissing True root
      let path = root </> "05-relief" <.> fmt
      result <- runMathDraw sock $ do
        (scene, view) <- MollySpiralDemo.reliefScene
        page <- renderScene view (Viewport (174.0 * 72.0 / 25.4) (70.0 * 72.0 / 25.4)) scene
        if fmt == "svg" then shipoutSvg path page else do
          shipoutPdf path Nothing page
          shipoutGlb (root </> "05-relief.glb") scene
      either (die . show) (const (putStrLn path)) result
    dir : fmt : params | Just build <- select params, fmt `elem` ["pdf", "svg"] -> do
      root <- makeAbsolute dir
      createDirectoryIfMissing True root
      let path = root </> intercalate "-" params <.> fmt
          export
            | fmt == "svg" = shipoutSvg
            | params == ["04"] = outputPdfTexWithLabels
            | otherwise = \file page -> shipoutPdf file Nothing page
          outputPdfTexWithLabels file diagram = do
            shipoutPdf file Nothing diagram
            (base, labels) <- SignpostDemo.panels True True
            shipoutPdf (root </> "04-publication.pdf") (Just labels) base
      result <- runMathDraw sock (build >>= export path)
      either (die . show) (const (putStrLn path)) result
    _ -> die "Usage: mathdraw-stress DIR pdf|svg (01..08 | 09 overlay|gouraud|raster GRID ITERATIONS | 10 | 10-anim | 11 | 12)"
