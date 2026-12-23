module Main (main) where

import Control.Monad (unless, forM_)
import GHC.Clock (getMonotonicTimeNSec)
import System.IO (hFlush, stdout, isEOF)
import qualified MathDraw.Core as C
import MathDraw.Lab.Base (Figure, labError)
import MathDraw.Lab.Formula
import System.Environment (getArgs)
import System.Exit (die)

source :: String
source = "\\frac{x_i^2}{\\sqrt{1+x}}"

paper :: FilePath -> Figure -> C.Draw C.PdfReport
paper path action = do
  page <- C.withScope (C.TransferToParent C.boxResources) action
  C.shipoutSvg (path ++ ".svg") page
  outlines <- C.shipoutPdf (path ++ "-outlines.pdf") (C.PdfSpec C.PdfOutlines Nothing) page
  unless (null (C.pdfFonts outlines)) (labError "LAB_PDF" "Unexpected outline font")
  C.shipoutPdf (path ++ ".pdf") (C.PdfSpec C.PdfRequireEmbedded Nothing) page

figure :: Formula -> Figure
figure formula = do
  paths <- formulaToPaths formula
  case paths of
    Left err -> labError "LAB_FORMULA" (show err)
    Right items -> unless (length items == 9) (labError "LAB_FORMULA" "Expected seven glyphs and two rules")
  formulaToBox formula

proof :: FilePath -> C.Draw Formula -> C.Draw C.PdfReport
proof path action = C.withScope C.ReleaseAll $ do
  formula <- action
  report <- paper path (figure formula)
  unless (C.pdfEmbeddedGlyphs report == 7 && C.pdfUnmappedGlyphs report == 7
          && C.pdfOutlinedGlyphs report == 0 && length (C.pdfFonts report) == 1)
    (labError "LAB_FORMULA" "Expected one STIX subset and seven externally positioned glyphs")
  pure report

label :: String -> Figure
label text = do
  let spec = C.TextSpec (C.FontSpec C.BundledFont 0 []) (C.ShapingSpec [] Nothing Nothing Nothing) 9
  ink <- C.shapeText spec text >>= C.assetGlyphRun (C.Color 0.08 0.17 0.31 1)
  let (w,h) = C.assetSizePt ink
  C.renderOverlay (C.Viewport 178 18) (C.Overlay2DLayer Nothing C.FillNonZero 1.0 [C.OverlayStamp (C.StampedAsset2D 6 5 w h ink Nothing)])

comparison :: Formula -> Formula -> Formula -> Figure
comparison a b c = do
  let row title f = do
        desc <- label title
        content <- formulaToBox f
        pure (C.hcat [desc,C.strutX 8,content])
  rows <- sequence [row "LaTeX / paths / baseline unknown" a, row "Typst / paths / baseline unknown" b,
                    row "rtex / embedded STIX / baseline known" c]
  pure (C.vcat rows)

timings :: String -> FilePath -> String -> FormulaRenderer -> (String -> String) -> IO ()
timings socket dir name render encode = do
  let values = ["1","2","3","4","5","6","6","6","6","6","6"]
  forM_ (zip [0::Int ..] values) $ \(i,n) -> do
    start <- getMonotonicTimeNSec
    build <- render (encode n) >>= either (die . show) pure
    ready <- getMonotonicTimeNSec
    let path = dir ++ "/" ++ name ++ "-timed.pdf"
    status <- C.runMathDraw socket $ C.withScope C.ReleaseAll $ do
      page <- build >>= formulaToBox
      C.shipoutPdf path (C.PdfSpec C.PdfRequireEmbedded Nothing) page
    _ <- either (die . show) pure status
    end <- getMonotonicTimeNSec
    putStrLn (unwords ["time",name,show i,show (ready-start),show (end-ready),show (end-start)])

previews :: String -> FilePath -> IO ()
previews socket dir = do
  stop <- isEOF
  unless stop $ do
    action <- getLine >>= either (die . show) pure . fromRecording
    result <- C.runMathDraw socket $ C.withScope C.ReleaseAll $ do
      page <- action >>= formulaToBox
      C.shipoutPdf (dir ++ "/preview.pdf") (C.PdfSpec C.PdfRequireEmbedded Nothing) page
    either (die . show) (\r -> print (C.pdfEmbeddedGlyphs r)) result
    hFlush stdout
    previews socket dir

exercise :: String -> FilePath -> TeXSession -> IO ()
exercise socket dir session = do
  let tex n = "\\frac{x_i^2}{\\sqrt{" ++ n ++ "+x}}"
  timings socket dir "latex" (liftSimple latex) (\n -> "$" ++ tex n ++ "$")
  timings socket dir "typst" (liftSimple typst) (\n -> "$frac(x_i^2, sqrt(" ++ n ++ "+x))$")
  timings socket dir "stix" (realtimeTeX session) tex
  let run name str = do
        act <- realtimeTeX session str >>= either (die . show) pure
        res <- C.runMathDraw socket $ C.withScope C.ReleaseAll $ do
          f <- act
          paper (dir ++ "/" ++ name) (formulaToBox f)
        either (die . show) pure res
  mixed <- run "delimiters" ("\\left(" ++ source ++ "\\right)\\text{ mass}")
  unless (length (C.pdfFonts mixed)==2) (die "Expected STIX math and text")
  page <- run "whole" "x\\pdfextension literal direct {q Q}+y"
  unless (null (C.pdfOccurrences page)) (die "Duplicate semantic text in fallback")
  failure <- realtimeTeX session "\\UnknownMathDrawControl"
  case failure of
    Right _ -> die "Unexpected successful layout"
    Left reason -> print reason
  fixed <- run "recovered" "x_i^2"
  unless (C.pdfEmbeddedGlyphs fixed==3) (die "No recovery")

live :: String -> FilePath -> IO ()
live socket dir = withTeXSession (TeXConfig "lab/scripts/formula_bridge.py") $ \session -> do
  exercise socket dir session
  let get renderer s = renderer s >>= either (die . show) pure
  native <- get (realtimeTeX session) source
  cached <- get (realtimeTeX session) source
  simple <- get (liftSimple typst) "$frac(x_i^2, sqrt(1+x))$"
  result <- C.runMathDraw socket $ C.withScope C.ReleaseAll $ do
    report <- proof (dir ++ "/rtex") native
    a <- latex ("$" ++ source ++ "$")
    let (w,h) = C.assetSizePt a
        fa = Formula (InkOnly w h) [FormulaStamp (C.StampedAsset2D 0 0 w h a Nothing)]
    fb <- simple
    fc <- cached
    let Formula metrics parts = fc
        bar = C.Path2DItem [C.MoveTo (0,0),C.LineTo (22,0),C.LineTo (22,8),C.LineTo (0,8),C.ClosePath]
                            (Just (C.Color 0.1 0.4 0.8 0.5)) C.FillNonZero Nothing
    _ <- paper (dir ++ "/interleaved") (formulaToBox (Formula metrics (take 1 parts ++ [FormulaPath bar] ++ drop 1 parts)))
    comparisonReport <- paper (dir ++ "/backends") (comparison fa fb fc)
    let metricsOf (Formula m _) = m
    pure (report,comparisonReport,map metricsOf [fa,fb,fc])
  either (die . show) print result

main :: IO ()
main = do
  [mode,socket,dir] <- getArgs
  if mode == "preview" then previews socket dir else if mode == "live" then live socket dir else do
    packet <- readFile (dir ++ "/recording.txt")
    formula <- either (die . show) pure (fromRecording packet)
    result <- C.runMathDraw socket (proof (dir ++ "/rtex-replay") formula)
    either (die . show) print result
