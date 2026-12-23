-- Work 15: Regular Dodecahedron Unfolding Net Study (Folded -> Half-Open -> Flat Net)
-- Demonstrates arbitrary-axis hinge rotations, BFS unfolding tree, and measureScene framing.
import qualified MathDraw.Core as C
import MathDraw.Lab

netPanel :: Double -> String -> Figure
netPanel unfoldT caption = panelScope $ do
  let net = dodecahedronNet
      rootXf = transformMatrix (rotate3d AxisZ (0.35 * (1.0 - unfoldT)))
      mat = (matteMaterial (rgb 0.74 0.24 0.28))
              { C.matBackColor = Just (rgb 0.94 0.89 0.78)
              , C.matShading   = C.Faceted
              , C.matCreaseAngleDeg = 20.0
              }
      sil = C.SilhouetteSpec (Just (strokeOf (rgb 0.86 0.66 0.16) 0.75)) Nothing
      vp = C.Viewport 210.0 210.0
      cam0 = C.CameraSpec (0.0, -7.5 * (1.0 - 0.75 * unfoldT), 7.5 + 3.0 * unfoldT)
                          (0.0, 0.0, 0.0) 35.0 Nothing (Just 2.8) Nothing
  items <- polyNetItems net unfoldT rootXf mat sil
  sc <- scene3d (items ++ [titleOverlay2d 210.0 caption])
  cam <- fitOrthoCamera 26.0 vp cam0 [sc]
  render3d (C.ViewSpec cam (C.LightingSpec (0.25, -0.35, 0.90) 0.46 0.60) defaultRender Nothing) vp (pure sc)

figure :: Figure
figure = hstackM
  [ netPanel 0.0 "Folded (t = 0.0)"
  , netPanel 0.5 "Unfolding (t = 0.5)"
  , netPanel 1.0 "Planar Net (t = 1.0)"
  ]
