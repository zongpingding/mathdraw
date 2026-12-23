module Main (main) where
import MathDraw.Plain
import MathDraw.Lab.Runner

frame :: Int -> Draw Box2D
frame i = do
  mesh <- meshSphere (SphereSpec (0,0,0) 1 40 24)
  let a = 2*pi*fromIntegral i/600
      view = defaultView { viewCamera = defaultCamera { camTarget = (0,0,0), camOrthoHalfHeight = Just 1.12 }
                         , viewLighting = LightingSpec (1, sin a, 0.8*cos a+0.3) 0.25 0.75
                         , viewTuning = Just defaultTuning {tunPanelBorderWidthPt=0} }
      panel mode = renderScene view (Viewport 360 360)
                    (meshNode mesh (defaultMaterial { matBaseColor = rgb 0.25 0.73 0.85, matShading = mode }) noSilhouette)
  hcatSep 10 <$> mapM panel [Faceted,Gouraud]

main :: IO ()
main = runAnimHtml "review/mdva-shading/comparison.html" (Just "Faceted | Gouraud") (defaultMdvaSpec 60) 600 frame >>= print
