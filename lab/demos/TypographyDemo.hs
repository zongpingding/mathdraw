-- One run can be typeset, transformed locally, or used as solid geometry.
module TypographyDemo (figure) where

import Data.Function (on)
import Data.List (groupBy, mapAccumL)
import qualified MathDraw.Core as C
import MathDraw.Lab.Base (Figure, labError)
import MathDraw.Lab.Geometry
import TextCommon
import qualified TypographyEffects

type PathSeg = (Double,Double,C.Pt2,C.Pt2)

arcTable :: [C.Pt2] -> [PathSeg]
arcTable pts = snd (mapAccumL step 0 (filter (uncurry (/=)) (zip pts (drop 1 pts))))
  where
    step start (p@(x,y),(a,b)) =
      let dx = a-x
          dy = b-y
          len = sqrt (dx*dx+dy*dy)
      in (start+len,(start,start+len,p,(dx/len,dy/len)))

arcAt :: [PathSeg] -> Double -> Maybe (C.Pt2,C.Pt2)
arcAt segments s = case dropWhile (\(_,end,_,_) -> end<s) segments of
  (a,_,(x,y),v@(u,w)):_ | s>=0 -> Just ((x+(s-a)*u,y+(s-a)*w),v)
  _ -> Nothing

bendGlyphs :: [PathSeg] -> [C.PositionedGlyph] -> Maybe [C.PositionedGlyph]
bendGlyphs segments gs = fmap (concat . snd) (foldl step (Just (0,[])) clusters)
  where
    clusters = groupBy ((==) `on` C.glyphCluster) gs
    step acc group = do
      (s,done) <- acc
      let next = s+sum (map (fst . C.glyphAdvancePt) group)
          mid = (s+next)/2
      _ <- arcAt segments next
      ((x,y),(u,v)) <- arcAt segments mid
      let move g = let (a,b) = C.glyphOriginPt g
                   in g { C.glyphOriginPt=(x+u*(a-mid)-v*b,y+v*(a-mid)+u*b)
                        , C.glyphTransform=C.GlyphTransform u v (-v) u }
      pure (next,done ++ [map move group])

wavePanel :: Figure
wavePanel = do
  let font = face "Latin" []
      text = "AV To   office   q\x0301   AV To   office   q\x0301"
      coords = [(20+x,72+31*sin (x/63)) | x <- [0..412]]
      arc = arcTable coords
  run <- C.shapeText ((spec 25) {C.textFont=font}) text
  gs <- C.glyphRunItems run
  check (null (arcTable [(0,0),(0,0)]) && bendGlyphs (take 1 arc) gs==Nothing) "Short path"
  check (arcAt (arcTable [(1,2),(1,2),(0,2)]) 0==Just ((1,2),(-1,0))) "Reversed tangent"
  case bendGlyphs arc gs of
    Nothing -> labError "LAB_TEXT" "Path too short"
    Just items -> do
      let pairs = [(a,b) | (a,b) <- zip items (tail items), C.glyphCluster a==C.glyphCluster b]
      check (not (null pairs) && all (uncurry ((==) `on` C.glyphTransform)) pairs) "Detached mark"
      r <- C.glyphRunFromPositioned (C.PositionedRunSpec font 25 (advance run,0) (Just (C.TextMapping text))) items
      ink <- stamp navy (0,0) r
      let ribbon = polygon (coords ++ reverse [(x,y-1.2) | (x,y) <- coords])
      panel 454 160 [layer [fill gold ribbon] [ink]]

solidPanel :: Figure
solidPanel = do
  b <- C.shapeText (spec 42) "B" >>= C.assetGlyphRun teal
  reg <- C.regionFromAsset 2 b
  ps <- C.regionComponents reg
  check (length (rings ps)==3) "Missing counter"
  extruded <- C.meshExtrude (C.ExtrudeSpec 0.26 1 True) reg
  cylinderMesh <- C.meshCylinder (C.CylinderSpec (0,0,0) 1.05 (-1.6) 1.6 96 4 True)
  let material col = matteMaterial col
      render view mesh col wraps =
        let node = C.MeshNode mesh (transformMatrix identity3d) (material col) (silhouetteOutline 0.5)
        in C.renderScene view (C.Viewport 205 240) (mempty {C.sceneMeshes=[node],C.sceneWrapped=wraps})
  flat <- render (defaultView (3,-2,8) (0.7,1,0.1)) extruded teal []
  wrap <- C.wrapOnto cylinderMesh (C.UVRect (-1.51) (-0.21) (-0.85) 0.85)
    (C.WrapSpec 0.016 0.045) (C.WrapStyle 1 (Just navy) C.HideBack) (C.WrapAsset b)
  curved <- render (defaultView (5.8,-6.8,2.5) (0,0,0)) cylinderMesh mist [wrap]
  pure (C.hcat [flat,C.strutX 10,curved])

figure :: Figure
figure = do
  wave <- wavePanel
  effects <- TypographyEffects.figure
  solidBox <- solidPanel
  pure (C.vcat [wave,C.strutY 12,effects,C.strutY 12,solidBox])
