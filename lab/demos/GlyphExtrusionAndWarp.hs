module GlyphExtrusionAndWarp (study,figure) where

import qualified MathDraw.Core as C
import MathDraw.Lab.Base (Figure)
import MathDraw.Lab.Geometry
import TextCommon

study :: Study
study = do
  b <- C.shapeText (spec 42) "B" >>= C.assetGlyphRun teal
  reg <- C.regionFromAsset 2 b
  ps <- C.regionComponents reg
  check (length (rings ps)==3) "Missing counter"
  extruded <- C.meshRegion (Just (C.ExtrudeSpec 0.26 1 True)) reg
  cylinderMesh <- C.meshCylinder (C.CylinderSpec (0,0,0) 1.05 (-1.6) 1.6 96 4 True)
  let material col = matteMaterial col
      render view mesh col wraps =
        let node = C.MeshNode mesh (transformMatrix identity3d) (material col) (silhouetteOutline 0.5)
        in C.renderScene view (C.Viewport 205 240) (mempty {C.sceneMeshes=[node],C.sceneWrapped=wraps})
  flat <- render (defaultView (3,-2,8) (0.7,1,0.1)) extruded teal []
  wrap <- C.wrapOnto cylinderMesh (C.UVRect (-1.51) (-0.21) (-0.85) 0.85)
    (C.WrapSpec 0.016 0.045) (C.WrapStyle 1 (Just navy) C.HideBack) (C.WrapAsset b)
  curved <- render (defaultView (5.8,-6.8,2.5) (0,0,0)) cylinderMesh mist [wrap]
  pure (C.hcat [flat,C.strutX 10,curved],"2 holes, 0.26 extrusion, 1.30 rad front arc")

figure :: Figure
figure = fst <$> study
