module Main (main) where

import MathDraw.Plain
import MathDraw.Lab.Runner
import System.Environment (getArgs)

frame :: Int -> Int -> Int -> Draw Box2D
frame n gridEnabled i = do
  let t = 2*pi*fromIntegral i/600
      surface u v = let r = 0.36 + 0.065*cos (3*u+t)
                        q = 1 + r*cos v
                    in (q*cos u,q*sin u,r*sin v + 0.15*sin (2*u-t))
      eye = (4*cos t,4*sin t,2.6+0.6*cos t)
      view = defaultView { viewCamera = defaultCamera {camTarget=(0,0,0),camEye=eye,camOrthoHalfHeight=Just 1.54}
                         , viewTuning = Just defaultTuning {tunPanelBorderWidthPt=0} }
      grid = if gridEnabled == 0 then Nothing else Just (ParameterGrid (strokeSolid (rgb 0.1 0.22 0.36) 0.6))
      material = defaultMaterial {matShading=Gouraud, matMeshEdge=grid, matBaseColor=rgb 0.45 0.72 0.9}
  mesh <- sampleSurfaceNum surface (0,2*pi) (0,2*pi) (n,n `div` 2) (True,True)
  renderScene view (Viewport 960 720) (meshNode mesh material noSilhouette)

main :: IO ()
main = do
  args <- getArgs
  mapM_ run args
  where
    run arg = do
      let (n,grid,scale) = read arg :: (Int,Int,Double)
          spec = (defaultMdvaSpec 60) {mdvaCoordScale=scale}
      report <- runAnimHtml ("surface" ++ arg ++ ".html") (Just "Deformation") spec 600 (frame n grid)
      print report
