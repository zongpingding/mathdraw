module ObservatoryBuildDemo (runVideo, frameCount, framesPerSecond) where

import Control.Monad (forM_)
import GHC.Clock (getMonotonicTimeNSec)
import MathDraw.Plain
import System.Directory (createDirectory)
import System.Exit (die)
import System.FilePath ((</>))
import System.IO (hPutStrLn, stderr)
import System.Process (callProcess)
import Text.Printf (printf)

frameCount, framesPerSecond :: Int
frameCount = 2400
framesPerSecond = 120

viewport :: Viewport
viewport = Viewport 720 405

data Part = Part Mesh3D MaterialSpec Pt3 Pt3 Vec3 Double Double

paint :: Color -> ShadingMode -> MaterialSpec
paint color shading = defaultMaterial
  { matBaseColor = color, matShading = shading, matSpecular = 0.16 }

midnight, titanium, amber, turquoise, porcelain :: Color
midnight  = Color 0.12 0.23 0.32 1
titanium  = Color 0.42 0.66 0.73 1
amber     = Color 0.94 0.52 0.23 1
turquoise = Color 0.12 0.66 0.63 1
porcelain = Color 0.84 0.94 0.90 1

box :: Vec3 -> Draw Mesh3D
box (x, y, z) = meshPolyhedron defaultPolyhedron
  [(-x,-y,-z), (x,-y,-z), (x,y,-z), (-x,y,-z), (-x,-y,z), (x,-y,z), (x,y,z), (-x,y,z)]
  [[3,2,1,0], [4,5,6,7], [0,1,5,4], [1,2,6,5], [2,3,7,6], [3,0,4,7]]

disk :: Double -> Double -> Int -> Draw Mesh3D
disk r thickness steps = meshCylinder (CylinderSpec (0,0,0) r (-thickness / 2) (thickness / 2) steps 1 True)

ring :: Double -> Double -> Draw Mesh3D
ring r tube =
  let sample u v =
        let q = r + tube * cos v
        in ((q * cos u, q * sin u, tube * sin v), (cos v * cos u, cos v * sin u, sin v))
      grid = [sample (2*pi * fromIntegral i / 40) (2*pi * fromIntegral j / 8)
             | j <- [0..8 :: Int], i <- [0..40 :: Int]]
  in meshParamSurface (ParamGridSpec 41 9 (0, 2*pi) (0, 2*pi) (map fst grid) (map snd grid) True True)

stageDeck :: Draw [Part]
stageDeck = do
  foot <- disk 3.56 0.20 12
  deck <- disk 3.38 0.16 12
  inlay <- box (0.17, 0.48, 0.055)
  let tile (i,a) = Part inlay (paint (if even i then turquoise else titanium) Faceted)
        (3.08*cos a, 3.08*sin a, 0.31) (1.05*cos a, 1.05*sin a, 0.65)
        (0, 0, a) (0.10 + 0.008 * fromIntegral i) 0
  pure
    (Part foot (paint midnight Faceted) (0,0,0.02) (0,0,1.6) (0,0,0) 0.01 0
    : Part deck (paint titanium Faceted) (0,0,0.20) (0,0,1.3) (0,0,0) 0.075 0
    : map tile (zip [0..11 :: Int] [pi * fromIntegral i / 6 | i <- [0..11 :: Int]]))

stageTowers :: Draw [Part]
stageTowers = do
  beam <- box (0.15, 0.15, 1.12)
  socket <- box (0.31, 0.31, 0.13)
  lantern <- disk 0.18 0.14 8
  let tower (i,(x,y)) =
        let start = 0.23 + 0.047 * fromIntegral i
            radial = (0.8*x, 0.8*y, 1.05)
        in [ Part socket (paint midnight Faceted) (x,y,0.40) radial (0,0,pi/4) start 0
           , Part beam (paint titanium Faceted) (x,y,1.57) radial (0,0,pi/4) (start+0.035) 0
           , Part lantern (paint amber Faceted) (x,y,2.75) (0,0,1.65) (0,0,0) (start+0.085) 0
           ]
  pure (concatMap tower (zip [0..3 :: Int] [(x,y) | x <- [-1.80,1.80], y <- [-1.80,1.80]]))

stageInstrument :: Draw [Part]
stageInstrument = do
  bearing <- disk 0.81 0.27 12
  stem <- disk 0.36 1.12 16
  outer <- ring 1.56 0.065
  inner <- ring 1.16 0.047
  core <- meshSphere (SphereSpec (0,0,0) 0.62 24 12)
  pure
    [ Part bearing (paint amber Faceted) (0,0,0.46) (0,0,1.5) (0,0,0) 0.36 0
    , Part stem (paint midnight Gouraud) (0,0,1.11) (0,0,1.7) (0,0,0) 0.43 0
    , Part outer (paint amber Gouraud) (0,0,2.48) (0,0,1.1) (1.02,0.16,0.12) 0.57 1.8
    , Part inner (paint turquoise Gouraud) (0,0,2.48) (0,0,1.5) (0.22,0.94,0.36) 0.64 (-2.6)
    , Part core (paint porcelain Gouraud) (0,0,2.48) (0,0,1.2) (0,0,0) 0.71 0
    ]

smoothStep :: Double -> Double
smoothStep value = let t = min 1 (max 0 value) in t*t*(3-2*t)

partState :: Double -> Part -> (Mat4, MaterialSpec)
partState time (Part _ mat (x,y,z) (dx,dy,dz) (rx,ry,rz) start spin) =
  let p = smoothStep ((time-start) / 0.145)
      remain = 1-p
      turn = spin * max 0 (time-start-0.145)
      location = if time < start then (0, 0, 100) else (x+dx*remain, y+dy*remain, z+dz*remain)
      pose = matTranslate location
        `matMul` matRotateZ (rz + turn + 0.50*remain)
        `matMul` matRotateY (ry + 0.27*remain)
        `matMul` matRotateX rx
      Color r g b _ = matBaseColor mat
      powered = smoothStep ((time-0.84)/0.13)
      lit c = c * (0.87 + 0.13*powered)
      alpha = if time < start then 0 else 1
  in (pose, mat { matBaseColor = Color (lit r) (lit g) (lit b) alpha })

baseNode :: Part -> MeshNode
baseNode part@(Part mesh _ _ _ _ _ _) =
  let (pose, mat) = partState 0 part
  in MeshNode mesh pose mat (SilhouetteSpec (Just (StrokeStyle (Color 0.04 0.11 0.17 1) 0.40 [] JoinRound CapRound 4)) Nothing)

frameView :: Double -> ViewSpec
frameView t =
  let a = -0.92 + 1.38*t
      cam = CameraSpec (10.5*cos a, 10.5*sin a, 6.4 + 0.55*cos (pi*t)) (0,0,1.52) 35 (Just 3.95) (Just 0.2) (Just 40)
      tuning = defaultTuning { tunPanelBorderWidthPt = 0 }
  in ViewSpec cam (LightingSpec (-0.8,-0.4,1.6) 0.39 0.61)
       (RenderSpec HiddenLine OpaqueOnly (Just (Color 0.045 0.084 0.135 1)) Nothing) (Just tuning)

renderFrames :: FilePath -> Draw ()
renderFrames folder = withScope ReleaseAll $ do
  parts <- concat <$> sequence [stageDeck, stageTowers, stageInstrument]
  prepared <- prepareScene (mempty { sceneMeshes = map baseNode parts })
  let paired = zip (preparedMeshNodes prepared) parts
  forM_ [0 .. frameCount-1] $ \i -> withScope ReleaseAll $ do
    let time = fromIntegral i / fromIntegral (frameCount-1)
        update (ident, part) = let (pose, mat) = partState time part
                              in NodeUpdate ident (Just pose) (Just mat)
    panel <- renderPreparedFrame prepared (frameView time) viewport (map update paired)
    shipoutSvg (folder </> printf "frame-%04d.svg" i) panel

runVideo :: (Draw () -> IO (Either DrawError ())) -> FilePath -> FilePath -> IO ()
runVideo run output directory = do
  let folder = directory </> "frames"
  createDirectory folder
  start <- getMonotonicTimeNSec
  result <- run (renderFrames folder)
  either (die . show) pure result
  middle <- getMonotonicTimeNSec
  callProcess "ffmpeg"
    [ "-hide_banner", "-loglevel", "error", "-nostdin"
    , "-framerate", show framesPerSecond, "-start_number", "0", "-c:v", "librsvg"
    , "-i", folder </> "frame-%04d.svg", "-frames:v", show frameCount
    , "-vf", "crop=iw*720/748:ih*405/433,scale=1280:720:flags=lanczos,setsar=1,format=yuv420p", "-filter_threads", "2"
    , "-an", "-threads", "2", "-c:v", "libx264", "-preset", "fast", "-crf", "17"
    , "-movflags", "+faststart", output
    ]
  end <- getMonotonicTimeNSec
  hPutStrLn stderr ("profile frame_export_wall_us=" ++ show ((middle-start) `div` 1000)
    ++ " video_frames=" ++ show frameCount ++ " video_fps=" ++ show framesPerSecond
    ++ " video_encode_wall_us=" ++ show ((end-middle) `div` 1000))
