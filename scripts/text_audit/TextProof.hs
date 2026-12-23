module Main (main) where

import Control.Monad (unless)
import qualified MathDraw.Core as C
import System.Environment (getArgs)

proof :: FilePath -> C.Draw ()
proof dir = C.withScope C.ReleaseAll $ do
  panel <- C.withScope (C.TransferToParent C.boxResources) $ do
    let font = C.FontSpec C.BundledFont 0 []
        shaping = C.ShapingSpec [("kern",1),("liga",1)] (Just "en") (Just "Latn") (Just C.LeftToRight)
        str = "AV To Office"
    run <- C.shapeText (C.TextSpec font shaping 12) str
    let advance = C.textAdvancePt (C.glyphRunMetrics run)
        spec = C.PositionedRunSpec font 12 advance (Just (C.TextMapping str))
    items <- C.glyphRunItems run
    clone <- C.glyphRunFromPositioned spec items
    paths <- C.glyphRunOutlines run
    copies <- C.glyphRunOutlines clone
    em <- C.glyphOutline font (C.glyphId (head items))
    unless (paths == copies && not (null em) && length paths == length items
            && C.glyphRunMetrics run == C.glyphRunMetrics clone) (error "glyph round trip")
    ink <- C.assetGlyphRun (C.Color 0 0 0 1) clone
    let (w,h) = C.assetSizePt ink
        item = C.StampedAsset2D 8 8 w h ink Nothing
    C.renderOverlay (C.Viewport (w+16) (h+16)) (C.Overlay2DLayer Nothing C.FillNonZero 1 [C.OverlayStamp item])
  let sheet = C.hcat [panel,panel]
  C.shipoutSvg (dir ++ "/outlines.svg") sheet
  outline <- C.shipoutPdf (dir ++ "/outlines.pdf") (C.PdfSpec C.PdfOutlines Nothing) sheet
  unless (null (C.pdfFonts outline) && C.pdfOutlinedGlyphs outline > 0) (error "outline policy")
  native <- C.shipoutPdf (dir ++ "/native.pdf") (C.PdfSpec C.PdfRequireEmbedded Nothing) sheet
  preferred <- C.shipoutPdf (dir ++ "/preferred.pdf") (C.PdfSpec C.PdfPreferEmbedded Nothing) sheet
  C.shipoutSvg (dir ++ "/reverse.svg") sheet
  unless (preferred == native && length (C.pdfFonts native) == 1
          && C.pdfEmbeddedGlyphs native == C.pdfOutlinedGlyphs outline
          && C.pdfUnmappedGlyphs native == 0 && not (C.pdfTexWritten native)) (error "embedding policy")

main :: IO ()
main = do
  [socket,dir] <- getArgs
  result <- C.runMathDraw socket (proof dir)
  either (fail . show) pure result
