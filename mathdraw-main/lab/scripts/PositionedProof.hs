module PositionedProof (figure) where

import qualified MathDraw.Core as C
import MathDraw.Lab.Base (Figure)
import MathDraw.Lab.Geometry (defaultView)
import TextCommon

figure :: Figure
figure = do
  let font = face "Latin" []
      style = (spec 23) {C.textFont=font}
      source = "AV To Office"
      baseline = (8,18)
  run <- C.shapeText style source
  gs <- C.glyphRunItems run
  let copy = C.glyphRunFromPositioned
        (C.PositionedRunSpec font 23 (advance run,0) (Just (C.TextMapping source)))
      alter g = g {C.glyphTransform=C.GlyphTransform 1 0 0.2 1}
      move g = g {C.glyphOriginPt=(fst (C.glyphOriginPt g),3)}
  clone <- copy gs
  edited <- copy (head gs : move (gs!!1) : map alter (drop 2 gs))
  check (C.glyphRunMetrics run==C.glyphRunMetrics clone) "Reconstruction changed ink"
  (l,b,r,t) <- inkBox run
  let guides = [fill mist (rect (8+l,18+b,8+r,18+t)),fill gold (rect (8,17.5,8+advance run,18))]
      row ink = panel 162 52 [layer guides [ink]]
      gap = C.strutX 6
  native <- stamp navy baseline run >>= row
  rebuilt <- stamp teal baseline clone >>= row
  changed <- stamp navy baseline edited >>= row
  contours <- C.glyphRunOutlines run
  let items = [fill teal (map (shift baseline) p) | p <- contours,not (null p)]
  exact <- panel 162 52 [layer (guides++items) []]
  asset <- C.assetGlyphRun navy run
  let label = C.Label3D (0,0,0) (8+l-81,18+b-26) asset (r-l) (t-b) (Just gold)
  billboard <- C.renderScene (defaultView (4,3,2) (0,0,0)) (C.Viewport 162 52)
    (mempty {C.sceneLabels=[label]})
  pure (C.vcat [C.hcat [native,gap,exact,gap,rebuilt],C.strutY 6,C.hcat [native,gap,changed,gap,billboard]])
