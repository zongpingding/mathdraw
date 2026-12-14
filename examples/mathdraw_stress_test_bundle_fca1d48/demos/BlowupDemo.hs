module Main where

import Data.List (foldl')
import MathDraw.Core

-- =========================================================================
-- Blow-up of P^2 at a point (reproducing Charles Staats's Asymptote figure)
-- Pure MathDraw.Core API: single unified paramSurfaceNum (no manual sBack/
-- sFront split), orthoCamera, automatic HLR on UV isolines & exceptional
-- divisor, texLabel3d for \pi_1, and planar wrapWith + texAsset for \mathbb{P}^2.
-- =========================================================================

rMax :: Double
rMax = 8.0

scaleFactor :: Double
scaleFactor = 6.0

resN :: Int
resN = 10

vMin, vMax :: Double
vMin = -pi / 2.0
vMax =  pi / 2.0

-- Exact singularity-free equivalent of factor * atan(tan(theta) / factor) on [-pi/2, pi/2]
scaleTheta :: Double -> Double
scaleTheta th = scaleFactor * atan2 (sin th) (scaleFactor * cos th)

blowupPt :: Double -> Double -> Pt3
blowupPt r v =
  let th = 2.0 * atan (v * 2.0 / pi)
  in (r * cos th, r * sin th, scaleTheta th)

baseZ :: Double
baseZ = 2.0 * scaleTheta vMin  -- = -6 * pi

planeRadius :: Double
planeRadius = rMax + 1.0

projPt :: Double -> Double -> Pt3
projPt r v =
  let (x, y, _) = blowupPt r v
  in (x, y, baseZ)

poly3d :: StrokeStyle -> Maybe StrokeStyle -> [Pt3] -> Scene3D
poly3d vis hid pts = stroke3d vis hid (Curve3DData pts [])

-- Tiny 1e-3 lift in Z for straight rulings so they don't trigger hlr.rs:201
-- coplanar ray-marching spin (T_SEG_MIN = 1e-10) on ruled surface triangles.
liftZ :: Double -> Pt3 -> Pt3
liftZ dz (x, y, z) = (x, y, z + dz)

buildScene :: Draw ()
buildScene = do
  -- 1. Single unified semi-transparent blow-up surface (NO manual sBack/sFront split!)
  surfMesh <- paramSurfaceNum
    blowupPt
    (-rMax, rMax)
    (vMin, vMax)
    (32, 48)
    (False, False)

  let surfMat = defaultMat
        { matBaseColor      = Color 0.91 0.91 0.93 0.48
        , matSpecular       = 0.14
        , matShininess      = 18.0
        , matShading        = Gouraud
        , matTransparency   = PerFacet
        , matCreaseAngleDeg = 60.0
        }

      surfNode = meshNode surfMesh |> material surfMat

  -- 2. Surface UV mesh isolines (exact Asymptote nu=10 per half => 20 u-intervals, 20 v-intervals)
  let meshVis = strokeSolid (rgb 0.24 0.24 0.26) 0.34
      meshHid = strokeSolid (Color 0.24 0.24 0.26 0.42) 0.28

      uVals = [-rMax + 2.0 * rMax * fromIntegral i / fromIntegral (2 * resN) | i <- [0 .. 2 * resN]]
      vVals = [vMin + (vMax - vMin) * fromIntegral j / fromIntegral (2 * resN) | j <- [0 .. 2 * resN]]

      -- Constant-u curves (skip u = 0 which is drawn separately as the thick exceptional divisor)
      uCurves =
        [ let pts = [blowupPt u (vMin + (vMax - vMin) * fromIntegral k / 64.0) | k <- [0 .. 64 :: Int]]
          in poly3d meshVis (Just meshHid) pts
        | u <- uVals, abs u > 1.0e-6
        ]
      -- Constant-v rulings (straight lines in 3D, tiny 1e-3 Z-lift to avoid coplanar HLR spin)
      vCurves =
        [ let pts = [liftZ 1.0e-3 (blowupPt (-rMax + 2.0 * rMax * fromIntegral k / 32.0) v) | k <- [0 .. 32 :: Int]]
          in poly3d meshVis (Just meshHid) pts
        | v <- vVals
        ]

  -- 3. Exceptional divisor along u = 0 (single unified segment, no manual split)
  let excPts = [blowupPt 0.0 (vMin + (vMax - vMin) * fromIntegral k / 48.0) | k <- [0 .. 48 :: Int]]
      excNode = poly3d (strokeSolid (rgb 0.16 0.16 0.18) 1.05)
                       (Just (strokeSolid (Color 0.16 0.16 0.18 0.55) 1.05))
                       excPts

  -- 4. Projection arrow \pi_1 from bottomPoint - 0.6*Z down to planeCenter + 0.6*Z
  let zTop = scaleTheta vMin - 0.6
      zBot = baseZ + 0.6
      arrowPen = strokeSolid (rgb 0.04 0.04 0.05) 1.05
      arrowShaft = poly3d arrowPen Nothing [(0.0, 0.0, zTop), (0.0, 0.0, zBot)]
      -- Open TeX-style V-barb arrowhead oriented perpendicular to camera view direction (5, -10, 4)
      (rx, ry) = (0.894427, 0.447214)
      headLen = 0.72
      headW   = 0.34
      barbL = poly3d arrowPen Nothing
        [ (-headW * rx, -headW * ry, zBot + headLen)
        , (-0.35 * headW * rx, -0.35 * headW * ry, zBot + 0.32 * headLen)
        , (0.0, 0.0, zBot)
        ]
      barbR = poly3d arrowPen Nothing
        [ (headW * rx, headW * ry, zBot + headLen)
        , (0.35 * headW * rx, 0.35 * headW * ry, zBot + 0.32 * headLen)
        , (0.0, 0.0, zBot)
        ]

  -- 5. Bottom plane P^2: square outline, 10 concentric circles, 20 radial lines
  let planePen = strokeSolid (rgb 0.08 0.08 0.10) 0.36
      pr = planeRadius
      planeOutline = poly3d planePen Nothing
        [ (-pr, -pr, baseZ), (-pr, pr, baseZ), (pr, pr, baseZ), (pr, -pr, baseZ), (-pr, -pr, baseZ) ]

      circleNodes =
        [ let rad = rMax * fromIntegral i / fromIntegral resN
              pts = [ (rad * cos a, rad * sin a, baseZ)
                    | k <- [0 .. 96 :: Int]
                    , let a = 2.0 * pi * fromIntegral k / 96.0
                    ]
          in poly3d planePen Nothing pts
        | i <- [1 .. resN]
        ]

      radialNodes =
        [ let v = vMin + (vMax - vMin) * fromIntegral j / fromIntegral (2 * resN)
          in poly3d planePen Nothing [projPt (-rMax) v, projPt rMax v]
        | j <- [0 .. 2 * resN - 1]
        ]

  -- 6. Labels: \pi_1 beside arrow (screen-facing texLabel3d) and \mathbb{P}^2 embedded flat on the plane
  piAsset <- texAsset "\\pi_1"
  let piLabel = label3dAt (0.0, 0.0, 0.5 * (zTop + zBot)) (-19.0, -3.0) 10.5 (Just (rgb 0.04 0.04 0.05)) piAsset

  p2Asset <- texAsset "\\mathbb{P}^2"
  planePatch <- paramSurfaceNum
    (\x y -> (x, y, baseZ))
    (-pr, pr)
    (-pr, pr)
    (2, 2)
    (False, False)
  let p2Aspect = assetWidthPt p2Asset / max 1.0 (assetHeightPt p2Asset)
      p2H = 1.45
      p2W = p2H * p2Aspect
      cx = pr - 1.65
      cy = pr - 1.55
      p2Rect = uvRect (cx - 0.5 * p2W, cx + 0.5 * p2W) (cy - 0.5 * p2H, cy + 0.5 * p2H)
  p2Wrapped <- wrapWith planePatch p2Rect (WrapOptions 0.02 0.25) (WrapStyle 1.0 (Just (rgb 0.06 0.06 0.08)) HideBack) (WrapAsset p2Asset)
  let p2Node = wrappedNode p2Wrapped

  -- 7. Orthographic camera matching Asymptote's orthographic(5, -10, 4)
  let targetZ = -5.45
      cam = orthoCamera (25.0, -50.0, targetZ + 20.0) (0.0, 0.0, targetZ) 17.8

      scene =
        ( surfNode
        <> foldl' (<>) mempty uCurves
        <> foldl' (<>) mempty vCurves
        <> excNode
        <> arrowShaft <> barbL <> barbR
        <> planeOutline
        <> foldl' (<>) mempty circleNodes
        <> foldl' (<>) mempty radialNodes
        <> piLabel
        <> p2Node
        )
        |> camera cam
        |> lighting (LightingSpec (0.45, -0.85, 0.55) 0.62 0.38)

  diag <- renderWith defaultRenderOptions (viewport (mm 135) (mm 188)) scene
  outputPdf "/tmp/blowup_repro.pdf" diag

main :: IO ()
main = do
  res <- runMathDrawDefault buildScene
  case res of
    Left err -> putStrLn ("ERROR: " ++ show err)
    Right () -> putStrLn "Rendered /tmp/blowup_repro.pdf"
