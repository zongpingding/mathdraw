module Main (main) where

import MathDraw.Plain
import MathDraw.Lab.Runner
import MugSurface (geometry)
import System.Directory (createDirectoryIfMissing)
import System.Environment (getArgs)
import System.Exit (die)

ease :: Double -> Double -> Double -> Double
ease lo hi x = t*t*(3-2*t)
  where t = max 0 (min 1 ((x-lo)/(hi-lo)))

frame :: Double -> Draw Box2D
frame t = do
  mesh <- meshPolyhedron (PolyhedronSpec (Just 100)) vertices faces
  let body = meshNode mesh material (SilhouetteSpec (Just outline) Nothing)
      grid = mconcat [poly3d (if dir then penU else penV) Nothing pts | (dir,pts) <- curves]
  renderScene view (Viewport 960 720) (body <> grid)
  where
    m = ease 0.09 0.435 t - ease 0.55 0.895 t
    b = ease 0.30 1 m
    (vertices,faces,curves) = geometry (ease 0 0.48 m) b
    az = (-73+19*sin (2*pi*t))*pi/180
    el = (29+10*sin (2*pi*t)-14*b)*pi/180
    eye = (6*cos az*cos el,6*sin az*cos el,6*sin el)
    camera = defaultCamera { camEye = eye, camTarget = (0,0,0), camOrthoHalfHeight = Just (360/(219-18*b)) }
    view = defaultView { viewCamera = camera, viewTuning = Just defaultTuning {tunPanelBorderWidthPt=0}
                       , viewLighting = LightingSpec (-0.4,-0.7,1) 0.52 0.48 }
    material = defaultMaterial { matBaseColor = rgb 0.59 0.87 0.92, matCreaseAngleDeg = 100
                               , matSpecular = 0.16, matShading = Gouraud }
    outline = strokeSolid (rgb 0.035 0.14 0.22) 2.1
    penU = strokeSolid (rgb 0.10 0.41 0.46) 1.2
    penV = strokeSolid (rgb 0.055 0.26 0.36) 1.25

main :: IO ()
main = do
  args <- getArgs
  (fps,count,dir,name) <- case args of
    []          -> pure (60,600,"review/mdva-mug-60fps","mug")
    ["full"]    -> pure (60,1200,"review/mug-haskell","full")
    ["sample"]  -> pure (1,20,"review/mug-haskell","sample")
    ["compact"] -> pure (30,300,"review/mug-haskell","compact")
    _ -> die "usage: mug [full|sample|compact]"
  createDirectoryIfMissing True dir
  let spec = (defaultMdvaSpec fps) {mdvaCoordScale=64, mdvaBackground=rgb 0.975 0.966 0.935}
  -- The 600-frame loop samples the even frames of the 1200-frame loop.
  report <- runAnimHtml (dir ++ "/" ++ name ++ ".html") (Just "Mug ↔ Torus") spec count
              (\k -> frame (fromIntegral k / fromIntegral count))
  print report
