-- Ordered formula components. Only the IO adapter knows about live TeX.
module MathDraw.Lab.Formula
  ( SimpleRenderer, latex, typst, liftSimple
  , FormulaRenderer, FormulaError (..), Formula (..), FormulaMetrics (..), FormulaItem (..)
  , TeXConfig (..), TeXSession, withTeXSession, realtimeTeX, fromRecording
  , formulaToOverlay, formulaToBox, formulaToPaths
  ) where

import Control.Concurrent.MVar (MVar, newMVar, withMVar)
import Control.Exception (bracket)
import qualified MathDraw.Core as C
import MathDraw.Lab.Base (Figure, labError)
import MathDraw.Lab.Geometry (defaultView)
import System.IO (Handle, hPutStrLn, hGetLine, hFlush, hClose)
import System.IO.Error (tryIOError)
import System.Process
import System.Timeout (timeout)
import Text.Read (readMaybe)

type SimpleRenderer = String -> C.Draw C.Asset2D

latex, typst :: SimpleRenderer
latex = C.assetFormula C.FormulaLaTeX
typst = C.assetFormula C.FormulaTypst

data FormulaMetrics = BaselineMetrics Double Double Double | InkOnly Double Double deriving (Eq, Show)
data FormulaItem = FormulaGlyphs C.Pt2 C.Color C.GlyphRun | FormulaPath C.Path2DItem
                 | FormulaStamp C.StampedAsset2D deriving (Eq, Show)
data Formula = Formula FormulaMetrics [FormulaItem] deriving (Eq, Show)
newtype FormulaError = FormulaError String deriving (Eq, Show)
type FormulaRenderer = String -> IO (Either FormulaError (C.Draw Formula))

liftSimple :: SimpleRenderer -> FormulaRenderer
liftSimple render source = pure $ Right $ do
  asset <- render source
  let (w,h) = C.assetSizePt asset
  pure (Formula (InkOnly w h) [FormulaStamp (C.StampedAsset2D 0 0 w h asset Nothing)])

type Placement = (Int,Double,Double,Double,Double,Double,Double,Double)
data Part = Run [Double] (FilePath,Int,Double) [Placement]
          | Rule [Double] Double Double Double Double deriving Read
data Result = Layout (Double,Double,Double) [Part] | Page (Double,Double,Double) FilePath String
            | Failure String deriving Read
newtype TeXConfig = TeXConfig FilePath
newtype TeXSession = TeXSession (MVar (Handle,Handle,ProcessHandle))

withTeXSession :: TeXConfig -> (TeXSession -> IO a) -> IO a
withTeXSession (TeXConfig bridge) use = bracket start stop (\handles -> newMVar handles >>= use . TeXSession)
  where
    start = do
      (Just input,Just output,_,child) <- createProcess
        (proc "python3" ["-B",bridge]) { std_in=CreatePipe, std_out=CreatePipe }
      pure (input,output,child)
    stop (input,output,child) = do
      _ <- tryIOError (hClose input)
      done <- timeout 12000000 (waitForProcess child)
      case done of
        Just _ -> pure ()
        Nothing -> terminateProcess child >> waitForProcess child >> pure ()
      hClose output

realtimeTeX :: TeXSession -> FormulaRenderer
realtimeTeX (TeXSession lock) source
  | any (`elem` "\r\n") source = pure (Left (FormulaError "Expected a single inline formula"))
  | otherwise = withMVar lock $ \(input,output,_) -> do
      result <- tryIOError (hPutStrLn input source >> hFlush input >> hGetLine output)
      pure (either (Left . FormulaError . show) fromRecording result)

fromRecording :: String -> Either FormulaError (C.Draw Formula)
fromRecording packet = case readMaybe packet of
  Just (Layout (w,h,d) parts) -> Right (Formula (BaselineMetrics w h d) <$> mapM build parts)
  Just (Page (w,h,d) path _) -> Right $ do
    asset <- C.pdfDocOpen path >>= C.pdfDocPage 1
    pure (Formula (BaselineMetrics w h d) [FormulaStamp (C.StampedAsset2D 0 (-d) w (h+d) asset Nothing)])
  Just (Failure msg) -> Left (FormulaError msg)
  Nothing -> Left (FormulaError "Invalid formula recording")

build :: Part -> C.Draw FormulaItem
build (Run [r,g,b] (path,face,size) items) = do
  let place (gid,x,y,w,a,u,c,d) = C.PositionedGlyph gid (x,y) (w,0)
        (C.GlyphTransform a u c d) (0,0) Nothing Nothing
      glyphs = map place items
      advance = case reverse glyphs of
        [] -> 0
        lastGlyph:_ -> fst (C.glyphOriginPt lastGlyph) + fst (C.glyphAdvancePt lastGlyph)
      spec = C.PositionedRunSpec (C.FontSpec (C.FontFile path) face []) size (advance,0) Nothing
  run <- C.glyphRunFromPositioned spec glyphs
  pure (FormulaGlyphs (0,0) (C.Color r g b 1) run)
build (Rule [r,g,b] x y w h) =
  let rect = [C.MoveTo (x,y),C.LineTo (x+w,y),C.LineTo (x+w,y+h),C.LineTo (x,y+h),C.ClosePath]
  in pure (FormulaPath (C.Path2DItem rect (Just (C.Color r g b 1)) C.FillNonZero Nothing))
build _ = labError "LAB_FORMULA" "Invalid color"

move :: C.Pt2 -> C.PathCmd -> C.PathCmd
move (x,y) cmd =
  let shift (a,b) = (a+x,b+y)
  in case cmd of
    C.MoveTo p -> C.MoveTo (shift p)
    C.LineTo p -> C.LineTo (shift p)
    C.QuadTo p q -> C.QuadTo (shift p) (shift q)
    C.CubicTo p q r -> C.CubicTo (shift p) (shift q) (shift r)
    C.ArcTo a b c d e p -> C.ArcTo a b c d e (shift p)
    C.ClosePath -> C.ClosePath

formulaToPaths :: Formula -> C.Draw (Either FormulaError [C.Path2DItem])
formulaToPaths (Formula _ items)
  | any opaque items = pure (Left (FormulaError "A stamp has no accessible exact contour"))
  | otherwise = Right . concat <$> mapM paths items
  where
    opaque (FormulaStamp _) = True
    opaque _ = False
    paths (FormulaPath p) = pure [p]
    paths (FormulaGlyphs origin ink run) = do
      gs <- C.glyphRunOutlines run
      pure [C.Path2DItem (map (move origin) g) (Just ink) C.FillNonZero Nothing | g <- gs, not (null g)]
    paths (FormulaStamp _) = labError "LAB_FORMULA" "Opaque stamp"

formulaToOverlay :: C.Pt2 -> Formula -> C.Draw [C.Overlay2DLayer]
formulaToOverlay origin@(x,y) (Formula _ items) = mapM layer items
  where
    stamp s = C.Overlay2DLayer Nothing C.FillNonZero 1.0 [C.OverlayStamp s]
    layer (FormulaStamp s) = pure (stamp (s {C.stampXPt=x+C.stampXPt s,C.stampYPt=y+C.stampYPt s}))
    layer (FormulaPath p) = pure (C.Overlay2DLayer Nothing C.FillNonZero 1.0 [C.OverlayPath (p {C.pathCmds=map (move origin) (C.pathCmds p)})])
    layer (FormulaGlyphs (dx,dy) ink run) = case C.inkBounds (C.glyphRunMetrics run) of
      Nothing -> pure (C.Overlay2DLayer Nothing C.FillNonZero 1.0 [])
      Just (l,b,r,t) -> do
        asset <- C.assetGlyphRun ink run
        pure (stamp (C.StampedAsset2D (x+dx+l) (y+dy+b) (r-l) (t-b) asset Nothing))

formulaToBox :: Formula -> Figure
formulaToBox formula@(Formula metrics _) = do
  let (w,h,d) = case metrics of
        InkOnly width height -> (width,height,0)
        BaselineMetrics width height depth -> (width,height,depth)
  layers <- formulaToOverlay (4,4+d) formula
  C.renderScene (defaultView (4,3,2) (0,0,0)) (C.Viewport (w+8) (h+d+8)) (mempty {C.sceneOverlays2d=layers})
