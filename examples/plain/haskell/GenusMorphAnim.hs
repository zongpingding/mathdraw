-- Cross-genus continuous topological morphing animation:
-- Genus 0 (Sphere) -> Genus 1 (Torus) -> Genus 2 (Double Torus) -> Genus 0
-- Exercises: meshSignedField3D (SdfWindingNumber), sampleField3D, smin, blendField3D,
--            meshFromField3D (FieldOpen), transformBox (TriIsoBands RDO), stackBoxes,
--            and runAnimHtmlParWith multicore parallel MDVA/HTML export.
module Main (main) where

import qualified Data.ByteString as BS
import MathDraw.Plain
import MathDraw.Lab.Runner
import MathDraw.Lab.Surfaces (blendField3D, sampleField3D, smin)
import System.Directory (createDirectoryIfMissing)
import System.Environment (getArgs)
import System.Exit (die)
import Text.Printf (printf)
import Text.Read (readMaybe)

smoothstep :: Double -> Double -> Double -> Double
smoothstep lo hi x = t * t * (3.0 - 2.0 * t)
  where
    t = max 0.0 (min 1.0 ((x - lo) / (hi - lo)))

fieldSpec :: Field3Spec
fieldSpec = Field3Spec 40 32 24 (-1.65, -1.25, -0.95) (1.65, 1.25, 0.95)

-- Analytical SDF for a torus lying in the XY plane centered at (cx, 0, 0).
sdTorusX :: Double -> Double -> Double -> Pt3 -> Double
sdTorusX cx majorR minorR (x, y, z) =
  let dx = x - cx
      q = sqrt (dx * dx + y * y) - majorR
  in sqrt (q * q + z * z) - minorR

-- Genus 1: single torus centered at origin.
sdGenus1 :: Pt3 -> Double
sdGenus1 = sdTorusX 0.0 0.78 0.34

-- Genus 2: two linked tori smoothly joined via polynomial smin.
sdGenus2 :: Pt3 -> Double
sdGenus2 p = smin 0.20 (sdTorusX (-0.60) 0.56 0.25 p) (sdTorusX 0.60 0.56 0.25 p)

-- Precompute the 3 genus SDF grids once per worker:
-- * Genus 0 from an actual Mesh3D via meshSignedField3D (exercises BVH dipole winding SDF)
-- * Genus 1 and Genus 2 via analytical sampleField3D + smin
initFields :: Draw (BS.ByteString, BS.ByteString, BS.ByteString)
initFields = do
  sphMesh <- meshSphere (SphereSpec (0.0, 0.0, 0.0) 0.84 36 22)
  sdf0    <- meshSignedField3D SdfWindingNumber sphMesh fieldSpec
  let sdf1 = sampleField3D fieldSpec sdGenus1
      sdf2 = sampleField3D fieldSpec sdGenus2
  pure (sdf0, sdf1, sdf2)

-- Smooth cyclic blend across t in [0, 1):
--   [0.00, 0.08] hold g=0
--   [0.08, 0.33] morph g=0 -> g=1
--   [0.33, 0.41] hold g=1
--   [0.41, 0.66] morph g=1 -> g=2
--   [0.66, 0.74] hold g=2
--   [0.74, 1.00] morph g=2 -> g=0
blendedFieldAt :: (BS.ByteString, BS.ByteString, BS.ByteString) -> Double -> BS.ByteString
blendedFieldAt (s0, s1, s2) t
  | t < 0.08  = s0
  | t < 0.33  = let u = smoothstep 0.08 0.33 t in blendField3D (\a b -> (1.0 - u) * a + u * b) s0 s1
  | t < 0.41  = s1
  | t < 0.66  = let u = smoothstep 0.41 0.66 t in blendField3D (\a b -> (1.0 - u) * a + u * b) s1 s2
  | t < 0.74  = s2
  | otherwise = let u = smoothstep 0.74 1.00 t in blendField3D (\a b -> (1.0 - u) * a + u * b) s2 s0

ellipseCmds :: Double -> Double -> Double -> Double -> [PathCmd]
ellipseCmds cx cy rx ry =
  case pts of
    []     -> []
    (p:ps) -> MoveTo p : map LineTo ps ++ [ClosePath]
  where
    n = 36 :: Int
    pts =
      [ let a = 2.0 * pi * fromIntegral i / fromIntegral n
        in (cx + rx * cos a, cy + ry * sin a)
      | i <- [0 .. n - 1]
      ]

shadowLayer :: Double -> Overlay2DLayer
shadowLayer widen = overlayFromPaths
  [ pathItem (ellipseCmds 480 142 (210 + 45 * widen) 36) (Just (rgba 0.08 0.22 0.30 0.06)) Nothing
  , pathItem (ellipseCmds 480 144 (155 + 35 * widen) 24) (Just (rgba 0.08 0.22 0.30 0.09)) Nothing
  ]

frameAt :: (BS.ByteString, BS.ByteString, BS.ByteString) -> Double -> Draw Box2D
frameAt fields t = do
  mesh <- meshFromField3D fieldSpec 0.0 FieldOpen (blendedFieldAt fields t)
  let vp = Viewport 960 720
      az = (-52.0 + 360.0 * t) * pi / 180.0
      el = (28.0 + 10.0 * sin (4.0 * pi * t)) * pi / 180.0
      rCam = 6.5
      eye = (rCam * cos az * cos el, rCam * sin az * cos el, rCam * sin el)
      cam = defaultCamera { camEye = eye, camTarget = (0.0, 0.0, 0.0), camOrthoHalfHeight = Just 1.55 }
      view = defaultView
        { viewCamera = cam
        , viewTuning = Just defaultTuning { tunPanelBorderWidthPt = 0.0 }
        , viewLighting = LightingSpec (-0.35, -0.45, 0.95) 0.58 0.42
        }
      mat = defaultMaterial
        { matBaseColor      = rgba 0.16 0.56 0.78 0.68
        , matBackColor      = Just (rgba 0.86 0.52 0.22 0.68)
        , matTransparency   = PerSheetGroup
        , matCreaseAngleDeg = 90.0
        , matSpecular       = 0.52
        , matShininess      = 18.0
        , matShading        = Gouraud
        }
      outline = strokeSolid (rgb 0.04 0.14 0.22) 1.8
      body = meshNode mesh mat (SilhouetteSpec (Just outline) Nothing)
      widen = smoothstep 0.41 0.66 t - smoothstep 0.74 1.00 t
  rawBox    <- renderScene view vp body
  shadowBox <- renderOverlay vp (shadowLayer widen)
  isoBox    <- transformBox (transformCompact { btTriMode = TriIsoBands (IsoBandSpec 16 0.88 ChannelLuminance 1.5 rdoWash) }) rawBox
  stackBoxes [shadowBox, isoBox]

shadowLayerShowcase :: Double -> Overlay2DLayer
shadowLayerShowcase widen = overlayFromPaths
  [ pathItem (ellipseCmds 120 44 (56 + 12 * widen) 10.0) (Just (rgba 0.08 0.22 0.30 0.06)) Nothing
  , pathItem (ellipseCmds 120 44.5 (42 + 9 * widen) 6.5) (Just (rgba 0.08 0.22 0.30 0.09)) Nothing
  ]

frameAtShowcase :: (BS.ByteString, BS.ByteString, BS.ByteString) -> Double -> Draw Box2D
frameAtShowcase fields t = do
  mesh <- meshFromField3D fieldSpec 0.0 FieldOpen (blendedFieldAt fields t)
  let vp = Viewport 240 240
      az = (-52.0 + 360.0 * t) * pi / 180.0
      el = (28.0 + 10.0 * sin (4.0 * pi * t)) * pi / 180.0
      rCam = 6.5
      eye = (rCam * cos az * cos el, rCam * sin az * cos el, rCam * sin el)
      cam = defaultCamera { camEye = eye, camTarget = (0.0, 0.0, 0.0), camOrthoHalfHeight = Just 1.48 }
      view = defaultView
        { viewCamera = cam
        , viewTuning = Just defaultTuning { tunPanelBorderWidthPt = 0.0 }
        , viewLighting = LightingSpec (-0.35, -0.45, 0.95) 0.58 0.42
        }
      mat = defaultMaterial
        { matBaseColor      = rgba 0.16 0.56 0.78 0.68
        , matBackColor      = Just (rgba 0.86 0.52 0.22 0.68)
        , matTransparency   = PerSheetGroup
        , matCreaseAngleDeg = 90.0
        , matSpecular       = 0.52
        , matShininess      = 18.0
        , matShading        = Gouraud
        }
      outline = strokeSolid (rgb 0.04 0.14 0.22) 1.15
      body = meshNode mesh mat (SilhouetteSpec (Just outline) Nothing)
      widen = smoothstep 0.41 0.66 t - smoothstep 0.74 1.00 t
  rawBox    <- renderScene view vp body
  shadowBox <- renderOverlay vp (shadowLayerShowcase widen)
  isoBox    <- transformBox (transformCompact { btTriMode = TriIsoBands (IsoBandSpec 8 0.88 ChannelLuminance 1.6 rdoWash) }) rawBox
  stackBoxes [shadowBox, isoBox]

runShowcase :: FilePath -> Int -> IO ()
runShowcase dir count = do
  createDirectoryIfMissing True dir
  sock <- daemonSocketFromEnv
  res <- runMathDraw sock $ withScope ReleaseAll $ do
    flds <- initFields
    mapM_ (\k -> withScope ReleaseAll $ do
      let tVal = fromIntegral k / fromIntegral count
      box <- frameAtShowcase flds tVal
      shipoutSvg (dir ++ "/" ++ printf "frame-%03d.svg" k) box)
      [0 .. count - 1]
  case res of
    Left err -> die ("showcase export failed: " ++ show err)
    Right () -> pure ()

main :: IO ()
main = do
  args <- getArgs
  case args of
    ["showcase", dir] -> runShowcase dir 36
    ["showcase", dir, nStr] -> case readMaybe nStr of
      Just n | n >= 2 -> runShowcase dir n
      _               -> die "usage: genus_morph showcase <out-dir> [frame-count>=2]"
    _ -> mainMdva args

mainMdva :: [String] -> IO ()
mainMdva args = do
  (fps, count, dir, name) <- case args of
    []         -> pure (30, 600, "review/genus-morph", "genus_morph")
    ["sample"] -> pure (2, 12, "review/genus-morph", "genus_morph_sample")
    _          -> die "usage: genus_morph [sample | showcase <out-dir> [count]]"
  createDirectoryIfMissing True dir
  let spec = (animSpecCompact fps)
        { mdvaCoordScale = 8.0
        , mdvaBackground = rgb 0.975 0.966 0.935
        , mdvaGopSize = 30
        }
  -- Export 3 static keyframe PDF/SVGs (g=0, g=1, g=2) for vector precision verification.
  sock <- daemonSocketFromEnv
  resStatic <- runMathDraw sock $ withScope ReleaseAll $ do
    flds <- initFields
    mapM_ (\(tag, tVal) -> do
      box <- frameAt flds tVal
      _ <- shipoutPdf (dir ++ "/" ++ name ++ "_" ++ tag ++ ".pdf") defaultPdfSpec box
      shipoutSvg (dir ++ "/" ++ name ++ "_" ++ tag ++ ".svg") box)
      [("g0", 0.0), ("g1", 0.37), ("g2", 0.70)]
  case resStatic of
    Left err -> die ("static keyframe export failed: " ++ show err)
    Right () -> pure ()
  report <- runAnimHtmlParWith
    (dir ++ "/" ++ name ++ ".html")
    (Just "Cross-Genus Morph (g=0 <-> g=1 <-> g=2)")
    spec
    count
    initFields
    (\flds k -> frameAt flds (fromIntegral k / fromIntegral count))
  print report
