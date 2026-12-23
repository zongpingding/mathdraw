module TextOnPath (figure,study) where

import Data.Function (on)
import Data.List (groupBy, mapAccumL)
import qualified MathDraw.Core as C
import MathDraw.Lab.Base (Figure,labError)
import TextCommon

type Segment = (Double,Double,C.Pt2,C.Pt2)

table :: [C.Pt2] -> [Segment]
table pts = snd (mapAccumL step 0 (filter (uncurry (/=)) (zip pts (drop 1 pts))))
  where
    step start (p@(x,y),(a,b)) =
      let dx = a-x
          dy = b-y
          len = sqrt (dx*dx+dy*dy)
      in (start+len,(start,start+len,p,(dx/len,dy/len)))

at :: [Segment] -> Double -> Maybe (C.Pt2,C.Pt2)
at segments s = case dropWhile (\(_,end,_,_) -> end<s) segments of
  (a,_,(x,y),v@(u,w)):_ | s>=0 -> Just ((x+(s-a)*u,y+(s-a)*w),v)
  _ -> Nothing

bend :: [Segment] -> [C.PositionedGlyph] -> Maybe [C.PositionedGlyph]
bend segments gs = fmap (concat . snd) (foldl step (Just (0,[])) clusters)
  where
    clusters = groupBy ((==) `on` C.glyphCluster) gs
    step acc group = do
      (s,done) <- acc
      let next = s+sum (map (fst . C.glyphAdvancePt) group)
          mid = (s+next)/2
      _ <- at segments next
      ((x,y),(u,v)) <- at segments mid
      let move g = let (a,b) = C.glyphOriginPt g
                   in g { C.glyphOriginPt=(x+u*(a-mid)-v*b,y+v*(a-mid)+u*b)
                        , C.glyphTransform=C.GlyphTransform u v (-v) u }
      pure (next,done ++ [map move group])

study :: Study
study = do
  let font = face "Latin" []
      text = "AV To   office   q\x0301   AV To   office   q\x0301"
      coords = [(20+x,72+31*sin (x/63)) | x <- [0..412]]
      arc = table coords
  run <- C.shapeText ((spec 25) {C.textFont=font}) text
  gs <- C.glyphRunItems run
  check (null (table [(0,0),(0,0)]) && bend (take 1 arc) gs==Nothing) "Short path"
  check (at (table [(1,2),(1,2),(0,2)]) 0==Just ((1,2),(-1,0))) "Reversed tangent"
  case bend arc gs of
    Nothing -> labError "LAB_TEXT" "Path too short"
    Just items -> do
      let pairs = [(a,b) | (a,b) <- zip items (tail items), C.glyphCluster a==C.glyphCluster b]
      check (not (null pairs) && all (uncurry ((==) `on` C.glyphTransform)) pairs) "Detached mark"
      r <- C.glyphRunFromPositioned (C.PositionedRunSpec font 25 (advance run,0) (Just (C.TextMapping text))) items
      ink <- stamp navy (0,0) r
      let ribbon = polygon (coords ++ reverse [(x,y-1.2) | (x,y) <- coords])
      page <- panel 454 160 [layer [fill gold ribbon] [ink]]
      pure (page,show (advance run,length items,length pairs))

figure :: Figure
figure = fst <$> study
