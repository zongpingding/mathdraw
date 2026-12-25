module Main where

import Control.Monad (void)
import Control.Exception (finally)
import Data.List (find, intercalate)
import MathDraw.Plain
import System.Directory (createDirectoryIfMissing, doesDirectoryExist, makeAbsolute, removeDirectoryRecursive)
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
import qualified ObservatoryBuildDemo
import qualified StrokeExtremesDemo
import qualified DodecaNetDemo
import qualified Region2Demo
import qualified ChainedBoolDemo
import qualified PantheonStage1Demo
import qualified PantheonStage2Demo
import qualified GridOccludersDemo
import qualified CylinderGeodesicsDemo
import qualified BorromeanSeifertDemo
import qualified GyroidHeatExchangerDemo
import qualified SixHundredCellDemo
import qualified GothicRoseWindowDemo

data Profile = Smoke | Full | Selected
  deriving (Show)

type Run = Draw () -> IO (Either DrawError ())

data Output = Output String FilePath [FilePath] String (Run -> FilePath -> FilePath -> IO ())

data Case = Case Int [String] [Profile] [Output]

figureCase :: Int -> String -> Draw Box2D -> Case
figureCase figure name build = makeCase figure [name] [Smoke, Full] (panel build)

makeCase :: Int -> [String] -> [Profile] -> (String -> String -> Output) -> Case
makeCase figure args profiles output =
  Case figure args profiles [output fmt (intercalate "-" args <.> fmt) | fmt <- ["pdf", "svg"]]

writePanel :: String -> FilePath -> Box2D -> Draw ()
writePanel "svg" path box = shipoutSvg path box
writePanel _ path box = void (shipoutPdf path (PdfSpec PdfOutlines Nothing) box)

runDraw :: Run -> Draw () -> IO ()
runDraw run draw = run draw >>= either (die . show) pure

panel :: Draw Box2D -> String -> FilePath -> Output
panel build fmt name = Output fmt name [] "" (\run _ path -> runDraw run (build >>= writePanel fmt path))

publication :: String -> FilePath -> Output
publication "pdf" name =
  Output "pdf" name ["04-publication.pdf", "04-publication.pdf_tex"] "tex-proof" $ \run root path -> runDraw run $ do
    SignpostDemo.buildScene True >>= writePanel "pdf" path
    (base, labels) <- SignpostDemo.panels True True
    report <- shipoutPdf (root </> "04-publication.pdf") (PdfSpec PdfOutlines (Just labels)) base
    if pdfTexWritten report then pure () else error "missing publication overlay"
publication fmt name = panel (SignpostDemo.buildScene True) fmt name

relief :: String -> FilePath -> Output
relief fmt name = Output fmt name (["05-relief.glb" | fmt == "pdf"]) "" $ \run root path -> runDraw run $ do
  (scene, view) <- MollySpiralDemo.reliefScene
  page <- renderScene view (Viewport (mm 174.0) (mm 70.0)) scene
  writePanel fmt path page
  if fmt == "pdf" then shipoutGlb (root </> "05-relief.glb") scene else pure ()

animationCase :: Case
animationCase = makeCase 10 ["10-anim"] [Full, Selected] $ \fmt name ->
  Output fmt name [] "" $ \run root path -> do
    let tmpDir = root </> ".dodeca-anim-tmp"
    createDirectoryIfMissing True tmpDir
    let cleanup = do
          ex <- doesDirectoryExist tmpDir
          if ex then removeDirectoryRecursive tmpDir else pure ()
    finally
      (runDraw run (DodecaNetDemo.renderAnimFrames tmpDir fmt) >> DodecaNetDemo.packageAnim tmpDir fmt path)
      cleanup

mandelbrotModes :: [String]
mandelbrotModes = ["overlay", "gouraud", "raster"]

mandelbrot :: [Profile] -> String -> Int -> Int -> Case
mandelbrot profiles mode n k =
  makeCase 9 ["09", mode, show n, show k] profiles (panel (MandelbrotDemo.buildScene mode n k))

mandelbrotCases :: [Case]
mandelbrotCases =
  [mandelbrot [Smoke] mode 32 64 | mode <- mandelbrotModes]
  ++ [mandelbrot [Smoke] "gouraud" 300 512, mandelbrot [Smoke] "raster" 1024 512]
  ++ [mandelbrot [Full] mode n 2048 | n <- [300, 500, 800], mode <- mandelbrotModes
      , n < 800 || mode /= "overlay"]

catalog :: [Case]
catalog =
  [ figureCase 1 "01" (NormalSectionDemo.buildScene)
  , figureCase 2 "02" (RuledRodsDemo.buildScene Faceted)
  , figureCase 2 "02-gouraud" (RuledRodsDemo.buildScene Gouraud)
  , figureCase 3 "03" (BlowupDemo.buildScene False)
  , figureCase 3 "03-grid" (BlowupDemo.buildScene True)
  , makeCase 4 ["04"] [Smoke, Full] publication
  , figureCase 4 "04-default" (SignpostDemo.buildScene False)
  , figureCase 4 "04-markers" (SignpostDemo.markerProof)
  , figureCase 5 "05" (MollySpiralDemo.buildScene False)
  , figureCase 5 "05-reverse" (MollySpiralDemo.buildScene True)
  , makeCase 5 ["05-relief"] [Smoke, Full] relief
  , figureCase 6 "06" (OctaMoleculeDemo.buildScene OctaMoleculeDemo.Shaded)
  , figureCase 6 "06-clear" (OctaMoleculeDemo.buildScene OctaMoleculeDemo.Clear)
  , figureCase 6 "06-premix" (OctaMoleculeDemo.buildScene OctaMoleculeDemo.Premixed)
  , figureCase 7 "07" (KeplerDemo.buildScene KeplerDemo.TwoColor)
  , figureCase 7 "07-single" (KeplerDemo.buildScene KeplerDemo.Single)
  , figureCase 7 "07-double" (KeplerDemo.buildScene KeplerDemo.DoubleWall)
  , figureCase 8 "08" (PerforatedCubeDemo.buildScene False)
  , figureCase 8 "08-double" (PerforatedCubeDemo.buildScene True)
  ] ++ mandelbrotCases ++
  [ figureCase 10 "10" DodecaNetDemo.buildNetPage
  , animationCase
  , figureCase 11 "11" (Region2Demo.buildScene)
  , figureCase 12 "12" (ChainedBoolDemo.buildScene)
  , Case 13 ["13-build-video"] [Selected]
      [Output "mp4" "13-build-video.mp4" [] "" (\run dir path -> ObservatoryBuildDemo.runVideo run path dir)]
  , figureCase 14 "14-matrix" StrokeExtremesDemo.matrix
  , figureCase 14 "14-needles" StrokeExtremesDemo.needles
  , figureCase 14 "14-caps" StrokeExtremesDemo.caps
  , figureCase 14 "14-seams" StrokeExtremesDemo.seams
  , figureCase 14 "14-torture" StrokeExtremesDemo.torture
  , figureCase 14 "14-spikes" StrokeExtremesDemo.spikes
  , makeCase 15 ["15-pantheon-exterior"] [Full, Selected] (panel PantheonStage1Demo.buildScene)
  , makeCase 16 ["16-pantheon-cutaway"] [Full, Selected] (panel PantheonStage2Demo.buildScene)
  , makeCase 16 ["16-pantheon-unsplit"] [Selected] (panel PantheonStage2Demo.buildUnsplitScene)
  , makeCase 17 ["17-grid-occluders"] [Full, Selected] (panel GridOccludersDemo.buildScene)
  , makeCase 18 ["18-cylinder-geodesics"] [Full, Selected] (panel CylinderGeodesicsDemo.buildScene)
  , makeCase 19 ["19-borromean-seifert"] [Full, Selected] (panel BorromeanSeifertDemo.buildScene)
  , makeCase 20 ["20-gyroid-heat-exchanger"] [Full, Selected] (panel GyroidHeatExchangerDemo.buildScene)
  , makeCase 21 ["21-six-hundred-cell"] [Full, Selected] (panel SixHundredCellDemo.buildScene)
  , makeCase 22 ["22-gothic-rose-window"] [Full, Selected] (panel GothicRoseWindowDemo.buildScene)
  ]

extraCase :: [String] -> Maybe Case
extraCase ["09", mode, grid, limit] = do
  n <- readMaybe grid
  k <- readMaybe limit
  if mode `elem` mandelbrotModes && n > 0 && k > 0
    then Just (mandelbrot [] mode n k)
    else Nothing
extraCase _ = Nothing

describe :: Case -> [String]
describe (Case figure args profiles outputs) =
  [intercalate "\t" ([show figure, intercalate "," (map show profiles), fmt, name, intercalate "," extra, recipe] ++ args)
  | Output fmt name extra recipe _ <- outputs]

selectOutput :: String -> [String] -> Maybe Output
selectOutput fmt args = do
  let match (Case _ params _ _) = params == args
  Case _ _ _ outputs <- case find match catalog of
    Just entry -> Just entry
    Nothing -> extraCase args
  find (\(Output f _ _ _ _) -> fmt == f) outputs

runStress :: Run -> IO ()
runStress run = do
  args <- getArgs
  case args of
    ["--list-cases"] -> putStr (unlines ("mathdraw-stress-catalog-v1" : concatMap describe catalog))
    dir : fmt : params | Just (Output _ name _ _ render) <- selectOutput fmt params -> do
      root <- makeAbsolute dir
      createDirectoryIfMissing True root
      let path = root </> name
      render run root path
      putStrLn path
    _ -> die "Usage: stress executable --list-cases | DIR FORMAT CASE [ARG ...]"

main :: IO ()
main = do
  runStress runMathDrawDefault
