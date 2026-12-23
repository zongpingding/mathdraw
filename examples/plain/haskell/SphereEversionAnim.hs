-- Analytic Sphere Eversion (Bednorz & Bednorz, 2019, arXiv:1711.10466):
-- Regular homotopy of immersions turning S^2 inside out without creases or tears.
-- Uses per-frame adaptive arc-length equidistribution in both theta and phi,
-- watertight analytic-limit polar caps (zero polar holes), native conformal
-- meshParamSurface for animation and contour-refined OBJ for print,
-- with dual-sided cerulean/coral PerFacet transparency
-- (engine-side unified front/back depth ordering & 3D self-intersection splitting),
-- and surface-locked 3D HLR UV latitude/longitude curves.
module Main (main) where

import MathDraw.Plain
import MathDraw.Lab.Runner
import Data.Array (Array, listArray, (!))
import qualified Data.Map.Strict as Map
import qualified Data.Set as Set
import Control.Exception (bracket, finally)
import System.Directory (createDirectoryIfMissing, getTemporaryDirectory, removeFile)
import System.IO (openTempFile, hPutStr, hClose)
import System.Environment (getArgs)
import System.Exit (die)
import Text.Printf (printf)
import Text.Read (readMaybe)

-- Bednorz & Bednorz (2019) n = 2 (2-fold / 4-lobe Morin-type halfway) constants.
evQ, evW, evBeta, evAlphaFinal, evEtaFinal, evKappa :: Double
evQ          = 2.0 / 3.0
evW          = 2.0
evBeta       = 1.0
evAlphaFinal = 1.0
evEtaFinal   = 2.0
evKappa      = 0.25

evNd :: Double
evNd = 2.0

sphereToCylinder :: Double -> Double -> (Double, Double)
sphereToCylinder theta phi =
  let ct = cos theta
      h  = evW * sin theta / (ct * ct)
  in (h, phi)

cylinderToWormhole :: Double -> Double -> Double -> Double -> Double -> Pt3
cylinderToWormhole h phi t p q =
  let x = t * cos phi + p * sin phi - h * sin phi
      y = t * sin phi + p * cos phi + h * cos phi
      z = h * sin (evNd * phi) - (t / evNd) * cos (evNd * phi) - q * t * h
  in (x, y, z)

closeWormhole :: Pt3 -> Double -> Double -> Double -> Pt3
closeWormhole (x0, y0, z0) eta xi alpha =
  let d0    = xi + eta * (x0 * x0 + y0 * y0)
      d0k   = d0 ** evKappa
      x1    = x0 / d0k
      y1    = y0 / d0k
      z1    = z0 / d0
      gamma = 2.0 * sqrt (alpha * evBeta)
  in if gamma < 1.0e-12
       then let d1 = x1 * x1 + y1 * y1
            in (x1 / d1, y1 / d1, -z1)
       else let e   = exp (gamma * z1)
                r2  = x1 * x1 + y1 * y1
                num = alpha - evBeta * r2
                den = alpha + evBeta * r2
                x2  = x1 * e / den
                y2  = y1 * e / den
                z2  = (num / den) * e / gamma - (alpha - evBeta) / ((alpha + evBeta) * gamma)
            in (x2, y2, z2)

unfoldSphere :: Double -> Double -> Double -> Double -> Double -> Double -> Pt3
unfoldSphere theta phi t q eta lam =
  let ct  = cos theta
      st  = sin theta
      ctn = ct * ct
      x   = (t * (1.0 - lam + lam * ctn) * cos phi - lam * evW * st * sin phi) / ctn
      y   = (t * (1.0 - lam + lam * ctn) * sin phi + lam * evW * st * cos phi) / ctn
      z   = lam * ((evW * st * (sin (evNd * phi) - q * t)) / ctn - (t / evNd) * cos (evNd * phi))
          - (1.0 - lam) * (eta ** (1.0 + evKappa)) * t * (abs t ** (2.0 * evKappa)) * st / (ctn * ctn)
      den = x * x + y * y
      ek  = eta ** evKappa
      dk  = den ** (1.0 - evKappa)
  in (x * ek / dk, y * ek / dk, -z / eta / den)

-- Evaluate the 7-stage Bednorz & Bednorz regular homotopy for s in [0, 7].
evalEversion :: Double -> Double -> Double -> Pt3
evalEversion s theta phi
  | s <= 1.0 =
      unfoldSphere theta phi (-1.0 / evQ) evQ 1.0 s
  | s <= 2.0 =
      let u = s - 1.0
          (h, ph) = sphereToCylinder theta phi
          p0 = cylinderToWormhole h ph (-1.0 / evQ) 0.0 evQ
      in closeWormhole p0 (1.0 + u * (evEtaFinal - 1.0)) u (u * evAlphaFinal)
  | s <= 3.0 =
      let u = s - 2.0
          q = evQ * (1.0 - u)
          t = -1.0 / evQ
          p = 1.0 - abs (q * t)
          (h, ph) = sphereToCylinder theta phi
      in closeWormhole (cylinderToWormhole h ph t p q) evEtaFinal 1.0 evAlphaFinal
  | s <= 4.0 =
      let u = s - 3.0
          t = (-1.0 / evQ) + u * (2.0 / evQ)
          (h, ph) = sphereToCylinder theta phi
      in closeWormhole (cylinderToWormhole h ph t 1.0 0.0) evEtaFinal 1.0 evAlphaFinal
  | s <= 5.0 =
      let u = s - 4.0
          q = evQ * u
          t = 1.0 / evQ
          p = 1.0 - abs (q * t)
          (h, ph) = sphereToCylinder theta phi
      in closeWormhole (cylinderToWormhole h ph t p q) evEtaFinal 1.0 evAlphaFinal
  | s <= 6.0 =
      let u = s - 5.0
          (h, ph) = sphereToCylinder theta phi
          p0 = cylinderToWormhole h ph (1.0 / evQ) 0.0 evQ
      in closeWormhole p0 (evEtaFinal + u * (1.0 - evEtaFinal)) (1.0 - u) ((1.0 - u) * evAlphaFinal)
  | otherwise =
      let u = max 0.0 (min 1.0 (s - 6.0))
      in unfoldSphere theta phi (1.0 / evQ) evQ 1.0 (1.0 - u)

sub3 :: Pt3 -> Pt3 -> Vec3
sub3 (ax, ay, az) (bx, by, bz) = (ax - bx, ay - by, az - bz)

add3 :: Vec3 -> Vec3 -> Vec3
add3 (ax, ay, az) (bx, by, bz) = (ax + bx, ay + by, az + bz)

scale3 :: Double -> Vec3 -> Vec3
scale3 c (x, y, z) = (c * x, c * y, c * z)

dist3 :: Pt3 -> Pt3 -> Double
dist3 a b =
  let (dx, dy, dz) = sub3 a b
  in sqrt (dx * dx + dy * dy + dz * dz)

cross3 :: Vec3 -> Vec3 -> Vec3
cross3 (ax, ay, az) (bx, by, bz) =
  (ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx)

norm3 :: Vec3 -> Vec3
norm3 (x, y, z) =
  let l = sqrt (x * x + y * y + z * z)
  in if l > 1.0e-12 then (x / l, y / l, z / l) else (0.0, 0.0, 1.0)

-- Map normalized animation time tau in [0, 1] to stage parameter s in [0, 7]:
-- Hold briefly at s=0 and s=7, and linger slightly around the halfway state s=3.5.
stageAt :: Double -> Double
stageAt tau
  | tau <= 0.05 = 0.0
  | tau >= 0.95 = 7.0
  | otherwise =
      let u = (tau - 0.05) / 0.90
          w = u - 0.045 * sin (2.0 * pi * u)
      in 7.0 * max 0.0 (min 1.0 w)

-- Compute smooth intrinsic surface normal (outward at s=0) via central finite differences.
evalNormal :: Double -> Double -> Double -> Vec3
evalNormal s th ph =
  let eps = 1.0e-4
      -- v traverses theta downward (+thMax -> -thMax), u traverses phi upward (-pi -> +pi).
      dU = sub3 (evalEversion s th (ph + eps)) (evalEversion s th (ph - eps))
      dV = sub3 (evalEversion s (th - eps) ph) (evalEversion s (th + eps) ph)
  in norm3 (cross3 dU dV)

-- Evaluate the exact finite limit point and smooth unit normal at the North or South pole
-- by averaging a tiny symmetric ring (radius ~ 5e-4 rad) around the removable singularity.
evalPole :: Double -> Bool -> (Pt3, Vec3)
evalPole s isNorth =
  let thRing = if isNorth then pi * 0.5 - 5.0e-4 else -(pi * 0.5 - 5.0e-4)
      nRing = 8 :: Int
      phis = [-pi + 2.0 * pi * fromIntegral k / fromIntegral nRing | k <- [0 .. nRing - 1]]
      invN = 1.0 / fromIntegral nRing
      pSum = foldl add3 (0.0, 0.0, 0.0) [evalEversion s thRing ph | ph <- phis]
      nSum = foldl add3 (0.0, 0.0, 0.0) [evalNormal s thRing ph | ph <- phis]
  in (scale3 invN pSum, norm3 nSum)

-- Invert a piecewise-linear cumulative weight distribution to place nSegs+1 knots
-- with equalized arc-length weight per interval.
equidistribute :: [Double] -> [Double] -> Int -> [Double]
equidistribute xs weights nSegs =
  let cdfList = scanl (+) 0.0 weights
      m = length weights
      xsArr  = listArray (0, m) xs :: Array Int Double
      cdfArr = listArray (0, m) cdfList :: Array Int Double
      total  = cdfArr ! m
      go k idx
        | k >= nSegs = [xsArr ! m]
        | otherwise =
            let target = total * fromIntegral k / fromIntegral nSegs
                idx' = advance idx target
                c0 = cdfArr ! idx'
                c1 = cdfArr ! (idx' + 1)
                spanW = c1 - c0
                t = if spanW > 1.0e-12 then (target - c0) / spanW else 0.0
                xVal = (xsArr ! idx') + t * ((xsArr ! (idx' + 1)) - (xsArr ! idx'))
            in xVal : go (k + 1) idx'
      advance i target
        | i + 1 < m && (cdfArr ! (i + 1)) < target = advance (i + 1) target
        | otherwise = i
  in (xsArr ! 0) : go 1 0

-- Compute per-frame adaptive arc-length-equidistributed (us, vsInterior) knots so that
-- high-stretch Morin lobes receive uniform 3D edge lengths at every stage s.
adaptiveParams :: Double -> Int -> Int -> ([Double], [Double])
adaptiveParams s uSegs vSegsInterior =
  let nu = 128 :: Int
      nv = 72 :: Int
      poleRingEps = 0.004 :: Double
      thMax = pi * 0.5 - poleRingEps
      pu = [-pi + 2.0 * pi * fromIntegral i / fromIntegral nu | i <- [0 .. nu]]
      pv = [thMax - 2.0 * thMax * fromIntegral j / fromIntegral nv | j <- [0 .. nv]]
      probeArr :: Array (Int, Int) Pt3
      probeArr = listArray ((0, 0), (nv, nu))
        [evalEversion s th ph | th <- pv, ph <- pu]
      wu = [ let dMax = maximum [dist3 (probeArr ! (j, i)) (probeArr ! (j, i + 1)) | j <- [0 .. nv]]
             in (dMax ** 1.15) + 0.006
           | i <- [0 .. nu - 1]
           ]
      wv = [ let dMax = maximum [dist3 (probeArr ! (j, i)) (probeArr ! (j + 1, i)) | i <- [0 .. nu]]
             in (dMax ** 1.15) + 0.006
           | j <- [0 .. nv - 1]
           ]
      us = equidistribute pu wu uSegs
      vs = equidistribute pv wv vSegsInterior
  in (us, vs)

-- Print keyframes need shorter chords near apparent contours than the animation.
-- Split in parameter space, evaluating new points and normals on the analytic
-- surface. Both triangles sharing an edge must use the same subdivision.
type Param = (Double, Double)
type Face = (Param, Param, Param)

canonical :: Param -> Param
canonical (th, ph)
  | abs th == pi / 2 = (th, 0)
  | ph == pi = (th, -pi)
  | otherwise = (th, ph)

edgeKey :: Param -> Param -> (Param, Param)
edgeKey p q = (min a b, max a b)
  where (a, b) = (canonical p, canonical q)

midParam :: Param -> Param -> Param
midParam (t, p) (s, q) = ((t + s) / 2, (p + q) / 2)

splitFace :: Set.Set (Param, Param) -> Face -> [Face]
splitFace edges (a, b, c) =
  case (cut a b, cut b c, cut c a) of
    (False, False, False) -> [(a, b, c)]
    (True, False, False) -> one a b c
    (False, True, False) -> one b c a
    (False, False, True) -> one c a b
    (True, True, False) -> two a b c
    (False, True, True) -> two b c a
    (True, False, True) -> two c a b
    (True, True, True) ->
      let (d, e, f) = (midParam a b, midParam b c, midParam c a)
      in [(a,d,f), (d,b,e), (f,e,c), (d,e,f)]
  where
    cut x y = Set.member (edgeKey x y) edges
    one x y z = let d = midParam x y in [(x,d,z), (d,y,z)]
    two x y z = let d = midParam x y
                    e = midParam y z
                in [(x,d,z), (d,e,z), (d,y,e)]

contourMesh :: Double -> Vec3 -> [Double] -> [Double] -> [Face]
contourMesh s eye us vs = iterate refine initial !! 2
  where
    initial = concat
      [ [(a,b,d),(a,d,c)]
      | (t,r) <- zip vs (tail vs), (p,q) <- zip us (tail us)
      , let (a,b,c,d) = ((t,p),(t,q),(r,p),(r,q)) ]
    direction = norm3 eye
    facing (th, ph) = let (x,y,z) = evalNormal s th ph
                          (i,j,k) = direction
                      in x*i + y*j + z*k
    refine faces =
      let signs = Map.fromSet facing (Set.fromList [p | (a,b,c) <- faces, p <- [a,b,c]])
          crosses (a,b,c) = let values = map (signs Map.!) [a,b,c]
                            in minimum values <= 0 && maximum values >= 0
          cuts = Set.fromList [edgeKey x y | f@(a,b,c) <- faces, crosses f,
                               (x,y) <- [(a,b),(b,c),(c,a)]]
      in concatMap (splitFace cuts) faces

-- OBJ carries the indexed, irregular triangulation and exact sample normals.
-- Only the static export needs this intermediate mesh.
printMesh :: Double -> Vec3 -> Double -> String
printMesh s eye zc = unlines (concatMap vertex params ++ map face faces)
  where
    (us, vs) = adaptiveParams s 96 52
    interior = contourMesh s eye us vs
    cap t th = let ring = Set.toAscList (Set.fromList
                     [ph | (a,b,c) <- interior, (v,ph) <- [a,b,c], v == t])
               in [if th > 0 then ((th,0),(t,q),(t,p)) else ((th,0),(t,p),(t,q))
                  | (p,q) <- zip ring (tail ring)]
    faces = interior ++ cap (head vs) (pi/2) ++ cap (last vs) (-pi/2)
    params = Set.toAscList (Set.fromList [canonical v | (a,b,c) <- faces, v <- [a,b,c]])
    ids = Map.fromAscList (zip params [1 :: Int ..])
    coords (x,y,z) = unwords (map show [x,y,z])
    vertex (t,p) =
      let (pt,n) = if abs t == pi/2 then evalPole s (t > 0)
                   else (evalEversion s t p, evalNormal s t p)
      in ["v " ++ coords (sub3 pt (0,0,zc)), "vn " ++ coords n]
    ref v = let i = show (ids Map.! canonical v) in i ++ "//" ++ i
    face (a,b,c) = unwords ["f", ref a, ref b, ref c]

withPrintMesh :: Double -> Double -> (FilePath -> IO a) -> IO a
withPrintMesh s phase action = do
  tmp <- getTemporaryDirectory
  let (zc, _, _, _, _, _) = surfaceGrid s
  bracket (openTempFile tmp "mathdraw-eversion.obj")
          (\(path,h) -> hClose h `finally` removeFile path) $ \(path,h) -> do
    let src = printMesh s (cameraEye phase) zc
    hPutStr h src
    hClose h
    action path

-- Share the same vertical origin, pole positions and UV samples between
-- the interactive frames and the independently tessellated print surface.
surfaceGrid :: Double -> (Double, [Double], [Double], Pt3, Pt3, ParamGridSpec)
surfaceGrid = surfaceGridRes 104 58

surfaceGridRes :: Int -> Int -> Double -> (Double, [Double], [Double], Pt3, Pt3, ParamGridSpec)
surfaceGridRes uSegs vSegsInterior s =
  let
      (us, vsInterior) = adaptiveParams s uSegs vSegsInterior
      (pNorthRaw, nNorth) = evalPole s True
      (pSouthRaw, nSouth) = evalPole s False
      interiorPts  = [evalEversion s th ph | th <- vsInterior, ph <- us]
      interiorNrms = [evalNormal s th ph | th <- vsInterior, ph <- us]
      uCount = uSegs + 1
      vCount = length vsInterior + 2
      rawPts = replicate uCount pNorthRaw ++ interiorPts ++ replicate uCount pSouthRaw
      nrms   = replicate uCount nNorth    ++ interiorNrms ++ replicate uCount nSouth
      zs = [z | (_, _, z) <- rawPts]
      zc = 0.5 * (minimum zs + maximum zs)
      shiftZ (x, y, z) = (x, y, z - zc)
      pts = map shiftZ rawPts
      spec = ParamGridSpec
        { paramUCount    = uCount
        , paramVCount    = vCount
        , paramURange    = (-pi, pi)
        , paramVRange    = (pi * 0.5, -pi * 0.5)
        , paramPoints    = pts
        , paramNormals   = nrms
        , paramUPeriodic = True
        , paramVPeriodic = False
        }
  in (zc, us, vsInterior, shiftZ pNorthRaw, shiftZ pSouthRaw, spec)

buildEversionSurface :: Maybe FilePath -> Double -> Draw (Double, [Double], [Double], Pt3, Pt3, Scene3D)
buildEversionSurface = buildEversionSurfaceRes 104 58

buildEversionSurfaceRes :: Int -> Int -> Maybe FilePath -> Double -> Draw (Double, [Double], [Double], Pt3, Pt3, Scene3D)
buildEversionSurfaceRes uSegs vSegsInterior path s = do
  let (zc, us, vsInterior, north, south, spec) = surfaceGridRes uSegs vSegsInterior s
      mat = defaultMaterial
        { matBaseColor      = rgba 0.10 0.55 0.86 0.56
        , matBackColor      = Just (rgba 0.94 0.40 0.14 0.56)
        , matTransparency   = PerFacet
        , matCreaseAngleDeg = 180.0
        , matSpecular       = 0.42
        , matShininess      = 24.0
        , matShading        = Gouraud
        }
  m <- case path of
    Nothing -> meshParamSurface spec
    Just obj -> meshImport (defaultMeshImport { importNormalizeUnit = False }) obj
  pure (zc, us, vsInterior, north, south, meshNode m mat (SilhouetteSpec Nothing Nothing))

-- Build clean, legible 3D UV latitude & longitude curves (plus highlighted equator)
-- sampled on the analytic surface using its adaptive knots and pole positions.
buildUvCurves :: Double -> Double -> [Double] -> [Double] -> Pt3 -> Pt3 -> Scene3D
buildUvCurves = buildUvCurvesScaled 12 7 1.0

buildUvCurvesScaled :: Int -> Int -> Double -> Double -> Double -> [Double] -> [Double] -> Pt3 -> Pt3 -> Scene3D
buildUvCurvesScaled nLon nLat lwScale s zc us vsInterior pNorth pSouth =
  let visLine = strokeSolid (rgba 0.05 0.10 0.18 0.62) (0.72 * lwScale)
      hidLine = Just (strokeSolid (rgba 0.05 0.10 0.18 0.24) (0.45 * lwScale))
      eqVis   = strokeSolid (rgba 0.04 0.08 0.14 0.92) (1.35 * lwScale)
      eqHid   = Just (strokeSolid (rgba 0.04 0.08 0.14 0.36) (0.80 * lwScale))
      shiftZ (x, y, z) = (x, y, z - zc)
      meridians =
        [ let ph = -pi + 2.0 * pi * fromIntegral k / fromIntegral nLon
              pts = pNorth : [shiftZ (evalEversion s th ph) | th <- vsInterior] ++ [pSouth]
          in poly3d visLine hidLine pts
        | k <- [0 .. nLon - 1]
        ]
      parallels =
        [ let sv = -0.78 + 1.56 * fromIntegral k / fromIntegral (nLat - 1)
              th = (pi * 0.5 - 0.004) * (0.55 * sv + 0.45 * sv * sv * sv)
              isEq = abs sv < 1.0e-6
              pts = [shiftZ (evalEversion s th ph) | ph <- us]
          in if isEq then poly3d eqVis eqHid pts else poly3d visLine hidLine pts
        | k <- [0 .. nLat - 1]
        ]
  in mconcat (meridians ++ parallels)

cameraEye :: Double -> Pt3
cameraEye orbitPhase =
  let az = (-42.0 + 160.0 * orbitPhase) * pi / 180.0
      el = (28.0 + 10.0 * sin (2.0 * pi * orbitPhase)) * pi / 180.0
      rCam = 6.2
  in (rCam * cos az * cos el, rCam * sin az * cos el, rCam * sin el)

frameAtStage :: Maybe FilePath -> Double -> Double -> Draw Box2D
frameAtStage path s orbitPhase = do
  let vp = Viewport 960 720
      eye = cameraEye orbitPhase
      cam = defaultCamera
        { camEye = eye
        , camTarget = (0.0, 0.0, 0.0)
        , camOrthoHalfHeight = Just 1.22
        }
      view = defaultView
        { viewCamera = cam
        , viewTuning = Just defaultTuning { tunPanelBorderWidthPt = 0.0 }
        , viewLighting = LightingSpec (-0.35, -0.45, 0.95) 0.56 0.44
        }
  (zc, us, vsInterior, pNorth, pSouth, surf) <- buildEversionSurface path s
  let (curveU, curveV) = case path of
        Nothing -> (us, vsInterior)
        Just _  -> adaptiveParams s 416 232
      uvCurves = buildUvCurves s zc curveU curveV pNorth pSouth
  rawBox <- renderScene view vp (surf <> uvCurves)
  let raw = transformCompact { btTriMode = TriKeepRaw }
  transformBox (case path of
    Nothing -> raw
    Just _  -> raw { btStrokeRdo = Nothing }) rawBox

frameAt :: Double -> Draw Box2D
frameAt tau = frameAtStage Nothing (stageAt tau) tau

frameAtShowcase :: Double -> Draw Box2D
frameAtShowcase tau = do
  let s = stageAt tau
      vp = Viewport 240 240
      eye = cameraEye tau
      cam = defaultCamera
        { camEye = eye
        , camTarget = (0.0, 0.0, 0.0)
        , camOrthoHalfHeight = Just 1.20
        }
      view = defaultView
        { viewCamera = cam
        , viewTuning = Just defaultTuning { tunPanelBorderWidthPt = 0.0 }
        , viewLighting = LightingSpec (-0.35, -0.45, 0.95) 0.56 0.44
        }
  (zc, us, vsInterior, pNorth, pSouth, surf) <- buildEversionSurfaceRes 32 18 Nothing s
  let uvCurves = buildUvCurvesScaled 8 5 0.72 s zc us vsInterior pNorth pSouth
  rawBox <- renderScene view vp (surf <> uvCurves)
  transformBox (transformCompact { btTriMode = TriKeepRaw }) rawBox

runShowcase :: FilePath -> Int -> IO ()
runShowcase dir count = do
  createDirectoryIfMissing True dir
  sock <- daemonSocketFromEnv
  res <- runMathDraw sock $ withScope ReleaseAll $
    mapM_ (\k -> withScope ReleaseAll $ do
      let tau = fromIntegral k / fromIntegral (count - 1)
      box <- frameAtShowcase tau
      shipoutSvg (dir ++ "/" ++ printf "frame-%03d.svg" k) box)
      [0 .. count - 1]
  case res of
    Left err -> die ("showcase export failed: " ++ show err)
    Right () -> pure ()

main :: IO ()
main = do
  args <- getArgs
  case args of
    ["showcase", dir] -> runShowcase dir 21
    ["showcase", dir, nStr] -> case readMaybe nStr of
      Just n | n >= 2 -> runShowcase dir n
      _               -> die "usage: sphere_eversion showcase <out-dir> [frame-count>=2]"
    _ -> mainMdva args

mainMdva :: [String] -> IO ()
mainMdva args = do
  (fps, count, dir, name) <- case args of
    []         -> pure (24, 288, "review/sphere-eversion", "sphere_eversion")
    ["sample"] -> pure (2, 12, "review/sphere-eversion", "sphere_eversion_sample")
    _          -> die "usage: sphere_eversion [sample | showcase <out-dir> [count]]"
  createDirectoryIfMissing True dir
  let spec = (animSpecCompact fps)
        { mdvaCoordScale = 8.0
        , mdvaBackground = rgb 0.975 0.968 0.945
        , mdvaGopSize = fps
        }
  -- Export 6 static keyframe PDF/SVGs (including s=3.75 peak-stretch lobe frame).
  sock <- daemonSocketFromEnv
  let render (tag, sVal, ph) = withPrintMesh sVal ph $ \path -> do
        res <- runMathDraw sock $ withScope ReleaseAll $ do
          box <- frameAtStage (Just path) sVal ph
          _ <- shipoutPdf (dir ++ "/" ++ name ++ "_" ++ tag ++ ".pdf") defaultPdfSpec box
          shipoutSvg (dir ++ "/" ++ name ++ "_" ++ tag ++ ".svg") box
        case res of
          Left err -> die ("static keyframe export failed: " ++ show err)
          Right () -> pure ()
  mapM_ render
      [ ("s0",   0.0,  0.00)
      , ("s2",   2.0,  0.28)
      , ("s35",  3.5,  0.50)
      , ("s375", 3.75, 0.524)
      , ("s5",   5.0,  0.72)
      , ("s7",   7.0,  1.00)
      ]
  report <- runAnimHtmlParWith
    (dir ++ "/" ++ name ++ ".html")
    (Just "Analytic Sphere Eversion (Bednorz & Bednorz, 2019)")
    spec
    count
    (pure ())
    (\() k -> frameAt (fromIntegral k / fromIntegral (count - 1)))
  print report
