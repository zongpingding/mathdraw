module TextCommon where

import Control.Monad (unless)
import qualified MathDraw.Core as C
import MathDraw.Lab.Base (labError)
import MathDraw.Lab.Geometry (defaultView)

type Study = C.Draw (C.Box2D,String)
type Rect = (Double,Double,Double,Double)

check :: Bool -> String -> C.Draw ()
check ok msg = unless ok (labError "LAB_TEXT" msg)

navy, teal, gold, mist :: C.Color
navy = C.Color 0.08 0.16 0.30 1
teal = C.Color 0.00 0.43 0.43 1
gold = C.Color 0.88 0.34 0.12 1
mist = C.Color 0.88 0.94 0.95 1

spec :: Double -> C.TextSpec
spec = C.TextSpec (C.FontSpec C.BundledFont 0 []) (C.ShapingSpec [] Nothing Nothing Nothing)

face :: String -> [(String,Double)] -> C.FontSpec
face name = C.FontSpec (C.FontFile ("assets/text/" ++ name ++ ".ttf")) 0

advance :: C.GlyphRun -> Double
advance = fst . C.textAdvancePt . C.glyphRunMetrics

inkBox :: C.GlyphRun -> C.Draw Rect
inkBox r = maybe (labError "LAB_TEXT" "Expected ink") pure (C.inkBounds (C.glyphRunMetrics r))

stamp :: C.Color -> C.Pt2 -> C.GlyphRun -> C.Draw C.StampedAsset2D
stamp col (x,y) run = do
  (l,b,r,t) <- inkBox run
  asset <- C.assetGlyphRun col run
  pure (C.StampedAsset2D (x+l) (y+b) (r-l) (t-b) asset Nothing)

polygon :: [C.Pt2] -> [C.PathCmd]
polygon [] = []
polygon (p:ps) = C.MoveTo p : map C.LineTo ps ++ [C.ClosePath]

rect :: Rect -> [C.PathCmd]
rect (l,b,r,t) = polygon [(l,b),(r,b),(r,t),(l,t)]

fill :: C.Color -> [C.PathCmd] -> C.Path2DItem
fill col cmds = C.Path2DItem cmds (Just col) C.FillNonZero Nothing

layer :: [C.Path2DItem] -> [C.StampedAsset2D] -> C.Overlay2DLayer
layer ps ss = C.Overlay2DLayer Nothing C.FillNonZero 1.0 (map C.OverlayPath ps ++ map C.OverlayStamp ss)

panel :: Double -> Double -> [C.Overlay2DLayer] -> C.Draw C.Box2D
panel w h layers = C.renderScene (defaultView (4,3,2) (0,0,0)) (C.Viewport w h) (mempty {C.sceneOverlays2d=layers})

shift :: C.Pt2 -> C.PathCmd -> C.PathCmd
shift (x,y) cmd =
  let mv (a,b) = (x+a,y+b)
  in case cmd of
    C.MoveTo p -> C.MoveTo (mv p)
    C.LineTo p -> C.LineTo (mv p)
    C.QuadTo a b -> C.QuadTo (mv a) (mv b)
    C.CubicTo a b c -> C.CubicTo (mv a) (mv b) (mv c)
    C.ArcTo a b c d e p -> C.ArcTo a b c d e (mv p)
    C.ClosePath -> C.ClosePath

paths :: C.Pt2 -> C.GlyphRun -> C.Draw [C.PathCmd]
paths p r = map (shift p) . concat <$> C.glyphRunOutlines r

region :: [C.PathCmd] -> C.Draw C.Region2
region = C.regionFromPath C.FillNonZero (C.AssetFlattenSpec 12)

rings :: [C.ProfileRegion] -> [[C.Pt2]]
rings = concatMap (\c -> C.profileOuter c : C.profileHoles c)

emptyBool :: C.RegionOp -> C.Region2 -> C.Region2 -> C.Draw Bool
emptyBool op a b = null <$> (C.regionBool op a b >>= C.regionComponents)

capital :: C.Draw (C.Region2,[C.ProfileRegion])
capital = do
  asset <- C.shapeText (spec 90) "B" >>= C.assetGlyphRun navy
  container <- C.regionFromAsset 210 asset
  ps <- C.regionComponents container
  check (length ps==1 && length (rings ps)==3) "Expected two counters"
  pure (container,ps)
