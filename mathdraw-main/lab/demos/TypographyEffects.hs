module TypographyEffects (study,figure) where

import qualified MathDraw.Core as C
import MathDraw.Lab.Base (Figure)
import TextCommon

row :: (String,C.FontSpec,[(String,Int)]) -> C.Draw (C.Box2D,Double,Int)
row (title,font,features) = do
  let shape = (spec 27) { C.textFont=font,C.textShaping=C.ShapingSpec features Nothing Nothing Nothing }
  run <- C.shapeText shape "AV office"
  let width = advance run
  (l,b,t,h) <- inkBox run
  gs <- C.glyphRunItems run
  label <- C.shapeText (spec 9) title >>= stamp navy (8,20)
  base <- stamp navy (96,18) run
  second <- stamp teal (255,18) run
  zoom <- stamp gold (420,8) run
  let enlarge = zoom {C.stampWidthPt=3*C.stampWidthPt zoom, C.stampHeightPt=3*C.stampHeightPt zoom}
      guides = [fill mist (rect (96+l,18+b,96+t,18+h)),fill gold (rect (96,17.6,96+width,18))]
      clip = C.Overlay2DLayer (Just (rect (416,5,500,49))) C.FillEvenOdd 1.0 [C.OverlayStamp enlarge]
  outlines <- C.glyphRunOutlines run
  let items = [fill teal (map (shift (255,18)) p) | p <- outlines, not (null p)]
  check (C.stampWidthPt base==C.stampWidthPt second) "Color changed metrics"
  page <- panel 510 54 [layer (guides++items) [base,label],clip]
  pure (page,width,length gs)

study :: Study
study = do
  let vf w d = face "Width" [("wght",w),("wdth",d)]
      latin = face "Latin" []
  results <- mapM row [("wght 400 / wdth 75",vf 400 75,[]),("400 / 125",vf 400 125,[]),
                       ("700 / 125",vf 700 125,[]),("kern + liga",latin,[]),
                       ("kern off",latin,[("kern",0)]),("liga off",latin,[("liga",0)])]
  let (pages,ws,ns) = unzip3 results
  check (head ws<ws!!1 && ws!!1/=ws!!2 && ws!!3/=ws!!4 && ns!!3<ns!!5) "Inactive axis or feature"
  pure (C.vcat pages,show (ws,ns))

figure :: Figure
figure = fst <$> study
