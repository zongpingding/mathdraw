module MathDraw.Std.Decorations
  ( Arrow2D (..), screenArrow, adaptiveEndMarker, labelByReference ) where

import MathDraw.Core

data Arrow2D = LatexArrow2D | OpenTexArrow2D deriving (Show, Eq)

screenArrow :: Arrow2D -> Double -> Double -> Color -> Draw MarkerKind
screenArrow kind w h col
  | valid w && valid h = do
      asset <- svgPath path (Just col) Nothing
      pure (ArrowMarker asset w h col)
  | otherwise = drawError (DrawError "INVALID_MARKER" "Expected positive marker dimensions in pt")
  where
    path = case kind of
      LatexArrow2D -> "M0 0 L10 5 L0 10 L2 5 Z"
      OpenTexArrow2D -> "M0 0 L10 5 L0 10 L0 8 L6 5 L0 2 Z"

valid :: Double -> Bool
valid x = x > 0 && not (isInfinite x)

-- Project the chosen terminal chord. Suppress an undefined screen direction.
adaptiveEndMarker :: CameraSpec -> Viewport -> Double -> (Pt3,Pt3)
                  -> MarkerKind -> MarkerKind -> Scene3D -> Draw Scene3D
adaptiveEndMarker cam vp threshold (base,tip) normal fallback scene = do
  a <- projectPoint cam vp base
  b <- projectPoint cam vp tip
  let apply (x,y) (u,v)
        | d == 0 = scene
        | d < threshold = endMarker fallback scene
        | otherwise = endMarker normal scene
        where d = sqrt ((u-x)*(u-x) + (v-y)*(v-y))
  pure (case (a,b) of
          (Just p,Just q) -> apply p q
          _ -> scene)

-- Use the same font, template and backend for the reference and target assets.
labelByReference :: Asset2D -> Double -> Pt3 -> Pt2 -> Maybe Color -> Asset2D -> Draw Scene3D
labelByReference ref target anchor offset col asset
  | valid height && valid target = pure (label3dAt anchor offset height col asset)
  | otherwise = drawError (DrawError "INVALID_METRICS" "Expected a positive reference height")
  where height = target * assetHeightPt asset / assetHeightPt ref
