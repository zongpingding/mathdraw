module Main (main) where

import MathDraw.Plain
import MathDraw.Lab.Runner
import Data.Array (listArray, (!))
import qualified Data.IntSet as IntSet
import MugSurface (geometry)
import System.Directory (createDirectoryIfMissing)
import System.Environment (getArgs)
import System.Exit (die)

ease :: Double -> Double -> Double -> Double
ease lo hi x = t*t*(3-2*t)
  where t = max 0 (min 1 ((x-lo)/(hi-lo)))

dot3 :: Pt3 -> Pt3 -> Double
dot3 (a,b,c) (x,y,z) = a*x + b*y + c*z

cross3 :: Pt3 -> Pt3 -> Pt3
cross3 (a,b,c) (x,y,z) = (b*z - c*y, c*x - a*z, a*y - b*x)

washVertexColor :: Double -> Pt3 -> Pt3 -> Pt3 -> Pt3 -> (Double, Double, Double)
washVertexColor sc rightV upV eyeV p =
  let px = 480 + sc * dot3 rightV p
      py = 370 + sc * dot3 upV p
      pz = sc * dot3 eyeV p
      d  = pz + 0.45 * (py - 360) - 0.40 * (px - 480)
      u  = max 0 (min 1 ((d + 150) / 410))
      -- High-contrast cool glass ramp: deep cobalt -> vivid glacial cyan -> crisp ice white
      (r, g, b)
        | u < 0.55 =
            let k = u / 0.55
            in (0.02 + 0.14 * k, 0.18 + 0.48 * k, 0.46 + 0.42 * k)
        | otherwise =
            let k = (u - 0.55) / 0.45
            in (0.16 + 0.78 * k, 0.66 + 0.32 * k, 0.88 + 0.12 * k)
  in (r, g, b)

ellipseCmds :: Double -> Double -> Double -> Double -> [PathCmd]
ellipseCmds cx cy rx ry =
  case pts of
    []     -> []
    (p:ps) -> MoveTo p : map LineTo ps ++ [ClosePath]
  where
    n = 36 :: Int
    pts =
      [ let a = 2 * pi * fromIntegral i / fromIntegral n
        in (cx + rx * cos a, cy + ry * sin a)
      | i <- [0 .. n - 1]
      ]

shadowLayer :: Double -> Overlay2DLayer
shadowLayer b = overlayFromPaths
  [ pathItem (ellipseCmds 480 (158 + 18 * b) (198 - 22 * b) (40 - 4 * b)) (Just (rgba 0.08 0.25 0.31 0.055)) Nothing
  , pathItem (ellipseCmds 480 (160 + 18 * b) (152 - 16 * b) (29 - 3 * b)) (Just (rgba 0.08 0.25 0.31 0.085)) Nothing
  ]

usedVertexIndices :: [Int]
usedVertexIndices =
  let (_, faces0, _) = geometry 0 0
  in IntSet.toAscList (IntSet.fromList (concat faces0))

initBaseMesh :: Draw Mesh3D
initBaseMesh =
  let (verts0, faces0, _) = geometry 0 0
  in meshPolyhedron verts0 faces0

frame :: Bool -> Mesh3D -> Double -> Draw Box2D
frame useRdo baseMesh t = do
  mesh <- meshUpdateVertices usedVerts (Just topoColors) baseMesh
  let body = meshNode mesh material (SilhouetteSpec (Just outline) Nothing)
      grid = mconcat [poly3d (if dir then penU else penV) Nothing pts | (dir,pts) <- curves]
      vp   = Viewport 960 720
  rawMain <- renderScene view vp (body <> grid)
  if useRdo
    then do
      shadowBox <- renderOverlay vp (shadowLayer b)
      mugBox    <- transformBox (transformCompact { btTriMode = TriIsoBands (IsoBandSpec 16 0.88 ChannelLuminance 1.5 rdoWash) }) rawMain
      stackBoxes [shadowBox, mugBox]
    else pure rawMain
  where
    m = ease 0.09 0.435 t - ease 0.55 0.895 t
    b = ease 0.30 1 m
    (vertices, _, curves) = geometry (ease 0 0.48 m) b
    az = (-73+19*sin (2*pi*t))*pi/180
    el = (29+10*sin (2*pi*t)-14*b)*pi/180
    eyeDir = (cos az*cos el, sin az*cos el, sin el)
    rightV = (-sin az, cos az, 0)
    upV    = cross3 eyeDir rightV
    eye = (6*cos az*cos el,6*sin az*cos el,6*sin el)
    sc = 219 - 18*b
    vArr = listArray (0, length vertices - 1) vertices
    usedVerts = [vArr ! i | i <- usedVertexIndices]
    topoColors = map (washVertexColor sc rightV upV eyeDir) usedVerts
    camera = defaultCamera { camEye = eye, camTarget = (0,0,0), camOrthoHalfHeight = Just (360/sc) }
    view = defaultView { viewCamera = camera, viewTuning = Just defaultTuning {tunPanelBorderWidthPt=0}
                       , viewLighting = LightingSpec (-0.3,-0.5,1) 0.62 0.38 }
    material = defaultMaterial { matBaseColor = withAlpha 0.52 white, matTransparency = PerSheetGroup
                               , matCreaseAngleDeg = 100, matSpecular = 0.48, matShininess = 16, matShading = Gouraud }
    outline = strokeSolid (rgb 0.035 0.14 0.22) 2.1
    penU = strokeSolid (rgb 0.10 0.41 0.46) 1.2
    penV = strokeSolid (rgb 0.055 0.26 0.36) 1.25

main :: IO ()
main = do
  args <- getArgs
  (fps,count,dir,name,useRdo,alsoStatic) <- case args of
    []          -> pure (60,600,"review/mdva-mug-60fps","mug",True,False)
    ["full"]    -> pure (60,1200,"review/mug-haskell","full",True,False)
    ["raw"]     -> pure (60,1200,"review/mug-haskell","raw",False,False)
    ["sample"]  -> pure (1,20,"review/mug-haskell","sample",True,True)
    ["compact"] -> pure (30,300,"review/mug-haskell","compact",True,False)
    _ -> die "usage: mug [full|raw|sample|compact]"
  createDirectoryIfMissing True dir
  let spec = (animSpecCompact fps) { mdvaCoordScale = 8, mdvaBackground = rgb 0.975 0.966 0.935 }
  if alsoStatic
    then do
      sock <- daemonSocketFromEnv
      res <- runMathDraw sock $ withScope ReleaseAll $ do
        base0 <- initBaseMesh
        box0  <- frame useRdo base0 0.0
        _ <- shipoutPdf (dir ++ "/" ++ name ++ "_frame0.pdf") defaultPdfSpec box0
        shipoutSvg (dir ++ "/" ++ name ++ "_frame0.svg") box0
      case res of
        Left err -> die ("static export failed: " ++ show err)
        Right () -> pure ()
    else pure ()
  report <- runAnimHtmlParWith (dir ++ "/" ++ name ++ ".html") (Just "Mug ↔ Torus") spec count
              initBaseMesh
              (\baseMesh k -> frame useRdo baseMesh (fromIntegral k / fromIntegral count))
  print report
