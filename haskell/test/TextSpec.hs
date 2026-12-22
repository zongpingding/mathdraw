module TextSpec (testText, testTextSocket) where

import Control.Monad (unless)
import qualified MathDraw.Core as C
import MathDraw.Core.Types (unDraw)
import qualified MathDraw.Plain as P
import System.Exit (die)

splitLines :: String -> [String]
splitLines s = case break (== '\n') s of
  (a,[]) -> [a]
  (a,_:rest) -> reverse (dropCR (reverse a)) : splitLines rest
  where
    dropCR ('\r':xs) = xs
    dropCR xs = xs

testText :: IO ()
testText = do
  unless (splitLines "First\r\n\nNext\n" == ["First","","Next",""]) (die "CRLF and empty lines")
  let bad = P.defaultTextSpec {C.textSizePt=0}
      font = C.textFont bad
      item = C.PositionedGlyph 0 (0,0) (0,0) (C.GlyphTransform 1 0 0 0) (0,0) Nothing Nothing
      pos = C.PositionedRunSpec font 10 (0,0) Nothing
      reject code action = do
        result <- unDraw action (error "invalid input reached the socket")
        case result of
          Left (C.DrawError actual _) | code == actual -> pure ()
          _ -> die ("Expected " ++ code)
  reject "INVALID_TEXT_SIZE" (C.shapeText bad "AV")
  reject "INVALID_TEXT" (C.shapeText P.defaultTextSpec "x\ty")
  reject "INVALID_GLYPH" (C.glyphOutline font (-1))
  reject "INVALID_POSITION" (C.glyphRunFromPositioned pos [item])
  reject "INVALID_CLUSTER" (C.glyphRunFromPositioned (pos {C.runTextMap=Just (C.TextMapping "x")}) [item])

multiline :: String -> C.Draw C.Box2D
multiline input = do
  let spec = P.defaultTextSpec {C.textSizePt=12}
      rows = splitLines input
      step = 1.25*C.textSizePt spec
      stamp (_,[]) = pure []
      stamp (y,line) = do
        run <- C.shapeText spec line
        case C.inkBounds (C.glyphRunMetrics run) of
          Nothing -> pure []
          Just (l,b,r,t) -> do
            ink <- C.assetGlyphRun P.black run
            pure [C.StampedAsset2D (6+l) (y+b) (r-l) (t-b) ink Nothing]
      height = 12+step*fromIntegral (length rows)
  stamps <- concat <$> mapM stamp (zip [height-16,height-16-step..] rows)
  C.renderOverlay (C.Viewport 130 height) (C.Overlay2DLayer Nothing C.FillNonZero 1.0 (map C.OverlayStamp stamps))

testTextSocket :: FilePath -> FilePath -> IO ()
testTextSocket socket out = do
  result <- C.runMathDraw socket $ C.withScope C.ReleaseAll $ do
    run <- C.withScope (C.TransferToParent (\r -> [C.glyphRunResource r])) $
      C.shapeText P.defaultTextSpec "AV To"
    items <- C.glyphRunItems run
    clone <- C.glyphRunFromPositioned (C.PositionedRunSpec (C.textFont P.defaultTextSpec) 10
      (C.textAdvancePt (C.glyphRunMetrics run)) (Just (C.TextMapping "AV To"))) items
    a <- C.glyphRunOutlines run
    b <- C.glyphRunOutlines clone
    box <- C.withScope (C.TransferToParent C.boxResources) (multiline "First\r\n\nNext\n")
    report <- C.shipoutPdf (out ++ "/multiline.pdf") (C.PdfSpec C.PdfRequireEmbedded Nothing) box
    pure (a==b && length a==5 && null (a!!2) && length (C.pdfOccurrences report)==2)
  unless (result==Right True) (die ("text round trip: " ++ show result))
