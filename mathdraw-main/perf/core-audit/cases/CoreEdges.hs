-- Out-of-tree MathDraw RPC v10 boundary probes.
module Main (main) where

import Control.Monad (forM_, when)
import MathDraw.Plain
import System.Directory (createDirectoryIfMissing)
import System.Environment (getEnv)
import System.Exit (die)

uGrid, vGrid :: [Double]
uGrid = [fromIntegral i / 16 | i <- [-16..16 :: Int]]
vGrid = [fromIntegral i / 8 | i <- [-8..8 :: Int]]

patch :: (Double -> Double -> Pt3) -> Draw Mesh3D
patch f = meshParamSurface (ParamGridSpec (length uGrid) (length vGrid) (-1,1) (-1,1)
                            [f u v | v <- vGrid, u <- uGrid] [] False False)

unwrapCurve :: Mesh3D -> [Pt3] -> Draw ()
unwrapCurve host pts = do
  let line = CurveNode (Curve3D pts []) (strokeSolid (rgb 0.92 0.10 0.18) 1.35)
             Nothing False Nothing []
  page <- unwrapUV host (Viewport 240 180) Nothing [UVCurve line]
  pdf "uv.pdf" page
  shipoutSvg "uv.svg" page

uvCase :: String -> Draw ()
uvCase tag = case tag of
  "flat-control" -> do
    host <- patch (\u v -> (u,v,0))
    unwrapCurve host [(0.5,v,0) | v <- [-0.75,-0.5 .. 0.75]]
  "fold-overlap" -> folded 0
  "fold-gap-1e-3" -> folded 1e-3
  "fold-gap-1e-8" -> folded 1e-8
  "fold-gap-1e-11" -> folded 1e-11
  "sphere-pole" -> do
    host <- meshSphere (defaultSphere { sphRadius = 1, sphUSegs = 64, sphVSegs = 32 })
    unwrapCurve host [(0,0,1),(sin 0.2,0,cos 0.2)]
  "sphere-zero-control" -> equator 0
  "sphere-seam" -> equator pi
  _ -> drawError (DrawError "BAD_PROBE" tag)
  where
    equator center = do
      host <- meshSphere (defaultSphere { sphRadius = 1, sphUSegs = 64, sphVSegs = 32 })
      unwrapCurve host [(cos t,sin t,0) | t <- [center-0.22,center-0.18 .. center+0.221]]
    folded gap = do
      host <- patch (\u v -> (u*u,v,gap*u))
      unwrapCurve host [(0.25,v,gap*0.5) | v <- [-0.75,-0.5 .. 0.75]]

paintedSheet :: Mesh3D -> TransparencyMode -> Color -> Scene3D
paintedSheet mesh mode col =
  meshNode mesh (defaultMaterial |> withBaseColor col |> withTransparency mode |> withSpecular 0)
           noSilhouette

camera :: CameraSpec
camera = (defaultCamera { camEye = (0,0,8), camTarget = (0,0,0) }) |> withOrtho 1.28

glass :: Draw ()
glass = forM_ slopes $ \(tag,s) -> do
  let plate k = meshPolyhedron [(-1,-1,-k),(1,-1,k),(1,1,k),(-1,1,-k)] [[0,1,2,3]]
  red <- plate s
  blue <- plate (negate s)
  let view = defaultView |> withCamera camera |> withLighting (LightingSpec (0,0,1) 1 0)
      vp = Viewport 220 220
      modes = [("facet",PerFacet),("sheet",PerSheetGroup),("object",WholeObjectGroup)]
  forM_ modes $ \(modeName,mode) -> do
    let r = paintedSheet red mode (rgba 1 0 0 0.48)
        b = paintedSheet blue mode (rgba 0 0 1 0.48)
    forM_ [("rb",r<>b),("br",b<>r)] $ \(order,scene) -> do
      panel <- renderScene view vp scene
      let name = tag ++ "-" ++ modeName ++ "-" ++ order
      pdf (name++".pdf") panel
      when (modeName == "facet") $ do
        raw <- transformBox (transformCompact { btTriMode = TriKeepRaw }) panel
        pdf ("raw/"++name++".pdf") raw
      shipoutSvg (name++".svg") panel
  where
    slopes = [("cross",0.45),("shallow",1e-5),("almost",1e-8),("coplanar",0)]

main :: IO ()
main = do
  tag <- getEnv "MATHDRAW_PROBE"
  when (tag == "glass") (createDirectoryIfMissing True "raw")
  result <- runMathDrawDefault (if tag == "glass" then glass else uvCase tag)
  case result of
    Right () -> putStrLn "OK"
    Left (DrawError code details) ->
      if tag == "glass" then die (code ++ ": " ++ details)
      else putStrLn ("ERROR " ++ code ++ " " ++ details)
