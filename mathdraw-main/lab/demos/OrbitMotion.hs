-- Work 16: Independent Orbital Assembly, Camera Trajectory, and PreparedScene Reuse
-- Demonstrates prepareRig (TransferToParent preparedResource), Motion Semigroup,
-- renderRigFrame, measureRigFrame, and first/mid/last triptych + 6-frame storyboard.
module OrbitMotion
  ( figure
  , storyboard
  , orbitTimeline
  , orbitRig
  , orbitViewAt
  , orbitCamAt
  , orbitUpdatesAt
  , orbitViewport
  ) where

import qualified MathDraw.Core as C
import MathDraw.Lab

orbitTimeline :: Int -> Timeline
orbitTimeline n = (defaultTimeline n (2.0 * pi)) { tlIncludeEnd = True, tlEasing = EaseLinear }

orbitViewport :: C.Viewport
orbitViewport = C.Viewport 220.0 190.0

planetPos :: Double -> C.Vec3
planetPos t = (2.15 * cos t, 2.15 * sin t, 0.35 * sin t)

moonPos :: Double -> C.Vec3
moonPos t =
  let (px, py, pz) = planetPos t
      mAng = 3.0 * t
  in (px + 0.62 * cos mAng, py + 0.62 * sin mAng, pz + 0.22 * cos mAng)

sunMotion :: Motion
sunMotion = spinMotion AxisZ (\t -> 0.5 * t)

planetMotion :: Motion
planetMotion = spinMotion AxisZ (\t -> 2.0 * t) <> translateMotion planetPos

moonMotion :: Motion
moonMotion = spinMotion AxisY (\t -> 4.0 * t) <> translateMotion moonPos

orbitCamAt :: Double -> C.CameraSpec
orbitCamAt t =
  let az = -0.85 + 0.42 * t
      r = 7.4
      eye = (r * cos az, r * sin az, 3.3 + 0.55 * sin t)
  in cameraFrom eye (0.0, 0.0, 0.05) 34.0

orbitViewAt :: Double -> C.ViewSpec
orbitViewAt t =
  let cam = orbitCamAt t
      (ex, ey, ez) = C.camEye cam
      light = C.LightingSpec (ex + 2.0, ey - 1.5, ez + 3.5) 0.36 0.68
  in C.ViewSpec cam light defaultRender Nothing

orbitUpdatesAt :: Double -> [FrameUpdate]
orbitUpdatesAt t =
  let pulse = 0.5 + 0.5 * cos t
      planetMat = glossyMaterial (rgb (0.14 + 0.14 * pulse) 0.44 (0.72 - 0.12 * pulse))
  in [ FrameUpdate "sun"    (Just (runMotion sunMotion t))    Nothing
     , FrameUpdate "planet" (Just (runMotion planetMotion t)) (Just planetMat)
     , FrameUpdate "moon"   (Just (runMotion moonMotion t))   Nothing
     ]

orbitRig :: C.Draw PreparedRig
orbitRig = do
  let solids =
        [ NamedSolid "sun"    (sphere 0.62) (glossyMaterial (rgb 0.92 0.64 0.18)) (silhouetteOutline 0.50)
        , NamedSolid "planet" (sphere 0.28) (glossyMaterial steelBlue)            (silhouetteOutline 0.45)
        , NamedSolid "moon"   (sphere 0.13) (glossyMaterial crimsonRed)           (silhouetteOutline 0.40)
        ]
      orbitTrack = C.Curve3D
        [planetPos (2.0 * pi * fromIntegral i / 96.0) | i <- [0 .. 96 :: Int]]
        []
      staticItems =
        [ line3d (dashedStroke (rgb 0.48 0.54 0.62) 0.65 [3.0, 2.2]) orbitTrack
        ]
  prepareRig solids staticItems

-- Default target: first / middle / last triptych from one PreparedRig.
figure :: Figure
figure = panelScope $ do
  rig <- orbitRig
  renderTriptych rig (orbitTimeline 300) orbitViewAt orbitViewport orbitUpdatesAt

-- 2x3 storyboard showing 6 evenly spaced frames across the full orbital cycle.
storyboard :: Figure
storyboard = panelScope $ do
  rig <- orbitRig
  let tl = orbitTimeline 300
      renderIdx k =
        let t = frameTime tl k
        in renderRigFrame rig (orbitViewAt t) orbitViewport (orbitUpdatesAt t)
  row1 <- mapM renderIdx [0, 60, 120]
  row2 <- mapM renderIdx [180, 240, 299]
  pure (vstack [hstack row1, hstack row2])
