module Main (main) where

import Data.Maybe (fromMaybe)
import MathDraw.Plain
import System.Directory (createDirectoryIfMissing)
import System.Environment (lookupEnv)
import System.Exit (exitFailure)

-- ---------------------------------------------------------------------------
-- Palettes (discrete contour bands)
-- ---------------------------------------------------------------------------

-- Left panel: soft pastel-scientific ramp (ice cyan -> sky -> lavender -> rose -> coral -> gold)
boxPalette :: [Color]
boxPalette =
  [ rgb 0.85 0.94 0.94
  , rgb 0.67 0.86 0.94
  , rgb 0.49 0.75 0.91
  , rgb 0.55 0.63 0.86
  , rgb 0.72 0.62 0.84
  , rgb 0.86 0.57 0.76
  , rgb 0.91 0.50 0.54
  , rgb 0.93 0.57 0.42
  , rgb 0.95 0.72 0.42
  , rgb 0.93 0.88 0.52
  ]

-- Right panel: slate-teal -> seafoam -> warm ivory -> honey -> terracotta
-- Chosen so crimson/emerald/cobalt 3D axes stand out cleanly against every band.
axesPalette :: [Color]
axesPalette =
  [ rgb 0.28 0.52 0.64
  , rgb 0.34 0.64 0.72
  , rgb 0.48 0.77 0.77
  , rgb 0.71 0.87 0.81
  , rgb 0.92 0.93 0.82
  , rgb 0.96 0.85 0.58
  , rgb 0.95 0.71 0.41
  , rgb 0.90 0.53 0.36
  , rgb 0.82 0.38 0.34
  ]

-- ---------------------------------------------------------------------------
-- Analytical surfaces (Dual for exact analytical normals)
-- ---------------------------------------------------------------------------

-- Left panel: classic MATLAB peaks surface on [-3, 3]^2, mapped to world Z in [-3, 3]
-- Mathematical range: z in [-6.55, +8.11], box z in [-7, +9], Z_world = (z - 1) * 0.375
peaksScaleZ :: Double
peaksScaleZ = 0.375

peaksOffsetZ :: Double
peaksOffsetZ = 1.0

toPeaksWorldZ :: Double -> Double
toPeaksWorldZ z = (z - peaksOffsetZ) * peaksScaleZ

peaksSurf :: Dual -> Dual -> (Dual, Dual, Dual)
peaksSurf x y =
  let one = constD 1.0
      t1  = constD 3.0 * (one - x) * (one - x) * exp (-(x * x) - (y + one) * (y + one))
      t2  = constD 10.0 * (x / constD 5.0 - x * x * x - y * y * y * y * y) * exp (-(x * x) - (y * y))
      t3  = (one / constD 3.0) * exp (-((x + one) * (x + one)) - y * y)
      z   = t1 - t2 - t3
      zw  = (z - constD peaksOffsetZ) * constD peaksScaleZ
  in (x, y, zw)

-- Right panel: damped radial cosine wave on [-3.2, 3.2]^2
-- z = 2.6 * cos(1.65 * r) * exp(-0.11 * r^2), z in [-1.75, +2.60]
rippleSurf :: Dual -> Dual -> (Dual, Dual, Dual)
rippleSurf x y =
  let r2 = x * x + y * y
      r  = sqrt (r2 + constD 1.0e-12)
      z  = constD 2.6 * cos (constD 1.65 * r) * exp (constD (-0.11) * r2)
  in (x, y, z)

-- ---------------------------------------------------------------------------
-- Surface sampling + exact horizontal plane slicing for contour bands
-- ---------------------------------------------------------------------------

buildParamMesh
  :: (Dual -> Dual -> (Dual, Dual, Dual))
  -> (Double, Double)
  -> (Double, Double)
  -> (Int, Int)
  -> Draw Mesh3D
buildParamMesh surf (u0, u1) (v0, v1) (nu, nv) = do
  let uCount = nu + 1
      vCount = nv + 1
      samples =
        [ evalSurfaceWithNormal surf u v
        | iv <- [0 .. vCount - 1]
        , let v = v0 + (v1 - v0) * fromIntegral iv / fromIntegral nv
        , iu <- [0 .. uCount - 1]
        , let u = u0 + (u1 - u0) * fromIntegral iu / fromIntegral nu
        ]
  meshParamSurface ParamGridSpec
    { paramUCount    = uCount
    , paramVCount    = vCount
    , paramURange    = (u0, u1)
    , paramVRange    = (v0, v1)
    , paramPoints    = map fst samples
    , paramNormals   = map snd samples
    , paramUPeriodic = False
    , paramVPeriodic = False
    }

-- Slice a mesh sequentially along ascending horizontal z = z_k planes.
sliceBands :: [Double] -> Mesh3D -> Draw [Mesh3D]
sliceBands [] m = pure [m]
sliceBands (zCut : rest) m = do
  let spec   = defaultSplit { splitSolver = SolverLightCut, splitCreaseAngleDeg = 180.0 }
      cutter = PlaneCutter (0.0, 0.0, 1.0, -zCut) (defaultPlaneCut { planeCutCap = False })
  sr <- meshSplit spec cutter m
  aboveBands <- sliceBands rest (splitPositive sr)
  pure (splitNegative sr : aboveBands)

bandMaterial :: Color -> MaterialSpec
bandMaterial col =
  defaultMaterial
    |> withBaseColor col
    |> withBackColor (Just col)
    |> withShading Gouraud
    |> withSpecular 0.16
    |> (\m -> m
         { matShininess      = 24.0
         , matCreaseAngleDeg = 180.0
         , matMeshEdge       = Just (ParameterGrid (strokeSolid (withAlpha 0.32 (rgb 0.10 0.12 0.16)) 0.24))
         })

bandSilhouette :: SilhouetteSpec
bandSilhouette = silSolid (strokeSolid (withAlpha 0.78 (rgb 0.12 0.14 0.18)) 0.46)

-- ---------------------------------------------------------------------------
-- Helper: planar wall quad, assets, labels, and captions
-- ---------------------------------------------------------------------------

wallQuad :: Pt3 -> Pt3 -> Pt3 -> Pt3 -> Draw Mesh3D
wallQuad p0 p1 p2 p3 = meshPolyhedron [p0, p1, p2, p3] [[0, 1, 2, 3]]

scaledW :: Double -> Asset2D -> Double
scaledW targetH a =
  let (aw, ah) = assetSizePt a
  in targetH * aw / max 1.0e-3 ah

mathAsset :: String -> Draw Asset2D
mathAsset tex = assetFormula FormulaLaTeX ("$" ++ tex ++ "$")

tickLabel3D :: Pt3 -> Pt2 -> Double -> Color -> String -> Draw Scene3D
tickLabel3D anchor off h col txt = do
  a <- mathAsset txt
  pure $ labelNode (Label3D anchor off a (scaledW h a) h (Just col))

axisMathLabel3D :: Pt3 -> Pt2 -> Double -> Color -> String -> Draw Scene3D
axisMathLabel3D anchor off h col sym = do
  a <- mathAsset sym
  pure $ labelNode (Label3D anchor off a (scaledW h a) h (Just col))

-- ---------------------------------------------------------------------------
-- Left Panel: Scientific Plot Box + Contour-Banded Peaks Surface
-- ---------------------------------------------------------------------------

buildLeftPanel :: Viewport -> Draw Box2D
buildLeftPanel vp = do
  -- 1. Build & slice peaks surface into 10 exact contour bands
  surfMesh <- buildParamMesh peaksSurf (-3.0, 3.0) (-3.0, 3.0) (48, 48)
  let zLevelsData = [-5.5, -4.0, -2.5, -1.0, 0.5, 2.0, 3.5, 5.0, 6.5]
      zLevelsW    = map toPeaksWorldZ zLevelsData
  bands <- sliceBands zLevelsW surfMesh
  let surfScene = mconcat
        [ meshNode m (bandMaterial c) bandSilhouette
        | (m, c) <- zip bands boxPalette
        ]

  -- 2. Three matte light-grey interior walls of the plot box [-3,3]^3
  let bMin = -3.0
      bMax =  3.0
      zBot = -3.0
      zTop =  3.0
  floorWall <- wallQuad (bMin, bMin, zBot) (bMax, bMin, zBot) (bMax, bMax, zBot) (bMin, bMax, zBot)
  leftWall  <- wallQuad (bMin, bMax, zBot) (bMin, bMin, zBot) (bMin, bMin, zTop) (bMin, bMax, zTop)
  backWall  <- wallQuad (bMin, bMax, zBot) (bMax, bMax, zBot) (bMax, bMax, zTop) (bMin, bMax, zTop)
  let wallMat c = defaultMaterial
        |> withBaseColor c
        |> withShading Faceted
        |> withSpecular 0.0
        |> (\m -> m { matCreaseAngleDeg = 85.0 })
      wallsScene = mconcat
        [ meshNode floorWall (wallMat (rgb 0.87 0.88 0.89)) noSilhouette
        , meshNode leftWall  (wallMat (rgb 0.83 0.84 0.86)) noSilhouette
        , meshNode backWall  (wallMat (rgb 0.80 0.81 0.83)) noSilhouette
        ]

  -- 3. Subtle grid lines on all 3 walls + crisp outer box edges
  let gridStroke = strokeSolid (withAlpha 0.85 (rgb 0.56 0.58 0.62)) 0.42
      edgeStroke = strokeSolid (rgb 0.22 0.24 0.28) 0.72
      tickStroke = strokeSolid (rgb 0.20 0.22 0.26) 0.62
      xyTicks    = [-3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0] :: [Double]
      zTicksData = [-6.0, -4.0, -2.0, 0.0, 2.0, 4.0, 6.0, 8.0] :: [Double]
      zTicksW    = map toPeaksWorldZ zTicksData

      gridSeg = seg3d gridStroke Nothing
      edgeSeg = seg3d edgeStroke Nothing
      tickSeg = seg3d tickStroke Nothing

      gridScene = mconcat $
        let eps = 0.005 in
        [ gridSeg (x, bMin, zBot + eps) (x, bMax, zBot + eps) | x <- xyTicks ] ++
        [ gridSeg (bMin, y, zBot + eps) (bMax, y, zBot + eps) | y <- xyTicks ] ++
        [ gridSeg (bMin + eps, y, zBot) (bMin + eps, y, zTop) | y <- xyTicks ] ++
        [ gridSeg (bMin + eps, bMin, zw) (bMin + eps, bMax, zw) | zw <- zTicksW ] ++
        [ gridSeg (x, bMax - eps, zBot) (x, bMax - eps, zTop) | x <- init xyTicks ] ++
        [ gridSeg (bMin, bMax - eps, zw) (bMax, bMax - eps, zw) | zw <- zTicksW ]

      sphereR     = 0.145
      bandCenters = [-6.25, -4.75, -3.25, -1.75, -0.25, 1.25, 2.75, 4.25, 5.75, 7.25]
      bandCentersW = map toPeaksWorldZ bandCenters
      -- Perspective-aware bottom clearance: camera looks downward (elevation theta > 0),
      -- so the vertical box edge emerges from behind each sphere's lower silhouette at
      -- z_c - sphereR * sec(theta) rather than z_c - sphereR.
      eyeDistXY   = sqrt ((12.2 - bMax) * (12.2 - bMax) + (-13.2 - bMax) * (-13.2 - bMax))
      bottomCut zc =
        let dz       = 8.4 - zc
            secTheta = sqrt (1.0 + (dz / eyeDistXY) * (dz / eyeDistXY))
        in zc - sphereR * secTheta - 0.008
      rightEdgeIntervals =
        let starts = zBot : map (+ sphereR) bandCentersW
            ends   = map bottomCut bandCentersW ++ [zTop]
        in [ (a, b) | (a, b) <- zip starts ends, b > a + 1.0e-3 ]
      boxFrameScene = mconcat $
        [ edgeSeg (bMin, bMin, zBot) (bMax, bMin, zBot)
        , edgeSeg (bMax, bMin, zBot) (bMax, bMax, zBot)
        , edgeSeg (bMin, bMin, zBot) (bMin, bMin, zTop)
        , edgeSeg (bMin, bMax, zTop) (bMin, bMin, zTop)
        , edgeSeg (bMin, bMax, zTop) (bMax, bMax, zTop)
        ] ++
        [ edgeSeg (bMax, bMax, za) (bMax, bMax, zb) | (za, zb) <- rightEdgeIntervals ]

      tickLen = 0.22
      ticksScene = mconcat $
        [ tickSeg (x, bMin, zBot) (x, bMin - tickLen, zBot) | x <- xyTicks ] ++
        [ tickSeg (bMax, y, zBot) (bMax + tickLen, y, zBot) | y <- xyTicks ] ++
        [ tickSeg (bMin, bMin, zw) (bMin - tickLen, bMin, zw) | zw <- zTicksW ]

  -- 4. Glossy color-band legend spheres along the right-front edge (x = bMax, y = bMax)
  legendSpheres <- mapM (\(zcW, col) -> do
    sp <- meshSphere (SphereSpec (bMax, bMax, zcW) sphereR 24 16)
    let mat = defaultMaterial
          |> withBaseColor col
          |> withShading Gouraud
          |> withSpecular 0.45
          |> (\m -> m { matShininess = 42.0 })
    pure $ meshNode sp mat noSilhouette
    ) (zip bandCentersW boxPalette)

  -- 5. Tick & axis labels
  let lblCol = rgb 0.12 0.14 0.18
      fmtInt v = show (round v :: Int)
  xLbls <- mapM (\x -> tickLabel3D (x, bMin - 0.35, zBot - 0.08) (-3.0, -5.0) 7.2 lblCol (fmtInt x)) xyTicks
  yLbls <- mapM (\y -> tickLabel3D (bMax + 0.38, y, zBot - 0.08) (5.0, -3.5) 7.2 lblCol (fmtInt y)) xyTicks
  zLbls <- mapM (\z -> tickLabel3D (bMin - 0.32, bMin - 0.08, toPeaksWorldZ z) (-10.5, 0.0) 7.2 lblCol (fmtInt z)) zTicksData
  xName <- axisMathLabel3D (0.0, bMin - 1.18, zBot - 0.22) (-3.0, -7.0) 10.0 lblCol "x"
  yName <- axisMathLabel3D (bMax + 1.28, 0.0, zBot - 0.18) (8.0, -4.0) 10.0 lblCol "y"
  zName <- axisMathLabel3D (bMin - 1.22, bMin - 0.18, 0.15) (-10.0, 0.0) 10.0 lblCol "z"

  -- 6. Title & LaTeX formula caption overlay
  titleA <- assetText (defaultTextSpec { textSizePt = 9.5 }) (rgb 0.12 0.16 0.22) "Boxed Contour-Band Plot"
  eqA    <- mathAsset
              "z = 3(1-x)^2 e^{-x^2-(y+1)^2} - 10\\left(\\tfrac{x}{5}-x^3-y^5\\right)e^{-x^2-y^2} - \\tfrac{1}{3}e^{-(x+1)^2-y^2}"
  let Viewport w h = vp
      titleH = 9.5
      titleW = min (w - 24.0) (scaledW titleH titleA)
      eqH    = 14.5
      eqW0   = scaledW eqH eqA
      (eqW, eqHf) = if eqW0 > w - 18.0
                    then (w - 18.0, eqH * (w - 18.0) / eqW0)
                    else (eqW0, eqH)
      overlay = Overlay2DLayer Nothing FillNonZero 1.0
        [ OverlayStamp (StampedAsset2D ((w - titleW) * 0.5) (h - 16.0) titleW titleH titleA (Just (rgb 0.12 0.16 0.22)))
        , OverlayStamp (StampedAsset2D ((w - eqW) * 0.5) 8.0 eqW eqHf eqA (Just lblCol))
        ]

  let cam = CameraSpec
        { camEye             = (12.2, -13.2, 8.4)
        , camTarget          = (-0.15, 0.05, -0.55)
        , camFovDeg          = 34.0
        , camOrthoHalfHeight = Nothing
        , camNear            = Nothing
        , camFar             = Nothing
        }
      view = defaultView
        |> withCamera cam
        |> withLighting (LightingSpec (0.45, -0.55, 0.72) 0.48 0.56)
        |> withRender (defaultRender |> withBgColor (Just white))
        |> withTuning (Just (defaultTuning { tunSilSmoothNormBias = 0.012, tunSilSmoothViewBias = 0.004 }))
      fullScene = mconcat
        ( [wallsScene, gridScene, boxFrameScene, ticksScene, surfScene, xName, yName, zName]
          ++ legendSpheres ++ xLbls ++ yLbls ++ zLbls
          ++ [overlayNode overlay]
        )
  renderScene view vp fullScene

-- ---------------------------------------------------------------------------
-- Right Panel: Three-Color 3D Coordinate Axes + Contour-Banded Ripple Surface
-- ---------------------------------------------------------------------------

buildRightPanel :: Viewport -> Draw Box2D
buildRightPanel vp = do
  -- 1. Build & slice damped radial wave into 9 exact contour bands
  surfMesh <- buildParamMesh rippleSurf (-3.2, 3.2) (-3.2, 3.2) (48, 48)
  let zLevels = [-1.30, -0.80, -0.30, 0.20, 0.70, 1.20, 1.70, 2.15]
  bands <- sliceBands zLevels surfMesh
  let surfScene = mconcat
        [ meshNode m (bandMaterial c) bandSilhouette
        | (m, c) <- zip bands axesPalette
        ]

  -- 2. Three distinctly colored 3D coordinate axes with true 3D ConeMarker3D arrowheads
  let colX = rgb 0.80 0.16 0.18   -- Crimson X-axis
      colY = rgb 0.12 0.56 0.28   -- Emerald Y-axis
      colZ = rgb 0.16 0.36 0.80   -- Cobalt  Z-axis

      mkAxis p0 p1 col =
        let vis = strokeSolid col 1.25
            hid = Just (strokeDashed (withAlpha 0.32 col) 0.75 2.4 2.0)
            tip = CurveMarker 1.0 (ConeMarker3D 0.11 0.36 col ConeAlignChord)
        in mempty { sceneCurves = [CurveNode (Curve3D [p0, p1] []) vis hid False Nothing [tip]] }

      mkTick p0 p1 col =
        seg3d (strokeSolid col 0.85) (Just (strokeDashed (withAlpha 0.25 col) 0.50 1.8 1.6)) p0 p1

      xAxis = mkAxis (-3.75, 0.0, 0.0) (4.35, 0.0, 0.0) colX
      yAxis = mkAxis (0.0, -3.75, 0.0) (0.0, 5.35, 0.0) colY
      zAxis = mkAxis (0.0, 0.0, -2.25) (0.0, 0.0, 3.45) colZ

      xyTickVals = [-3.0, -2.0, -1.0, 1.0, 2.0, 3.0] :: [Double]
      zTickVals  = [-2.0, -1.0, 1.0, 2.0, 3.0] :: [Double]
      tHalf      = 0.12
      axisTicks  = mconcat $
        [ mkTick (x, -tHalf, 0.0) (x, tHalf, 0.0) colX | x <- xyTickVals ] ++
        [ mkTick (-tHalf, y, 0.0) (tHalf, y, 0.0) colY | y <- xyTickVals ] ++
        [ mkTick (-tHalf, 0.0, z) (tHalf, 0.0, z) colZ | z <- zTickVals ]

  -- 3. Colored axis labels placed cleanly beyond each 3D cone tip
  xName <- axisMathLabel3D (4.68, 0.0, 0.0) (4.0, -2.0) 11.0 colX "x"
  yName <- axisMathLabel3D (0.0, 5.65, 0.0) (4.0,  2.0) 11.0 colY "y"
  zName <- axisMathLabel3D (0.0, 0.0, 3.65) (0.0,  3.0) 11.0 colZ "z"

  -- 4. Title & LaTeX formula caption overlay
  let lblCol = rgb 0.12 0.14 0.18
  titleA <- assetText (defaultTextSpec { textSizePt = 9.5 }) (rgb 0.12 0.16 0.22) "3D Colored Axes & Contour Bands"
  eqA    <- mathAsset "z = 2.6 \\cos\\!\\left(1.65\\sqrt{x^2+y^2}\\right) e^{-0.11(x^2+y^2)}"
  let Viewport w h = vp
      titleH = 9.5
      titleW = min (w - 24.0) (scaledW titleH titleA)
      eqH    = 15.5
      eqW0   = scaledW eqH eqA
      (eqW, eqHf) = if eqW0 > w - 18.0
                    then (w - 18.0, eqH * (w - 18.0) / eqW0)
                    else (eqW0, eqH)
      overlay = Overlay2DLayer Nothing FillNonZero 1.0
        [ OverlayStamp (StampedAsset2D ((w - titleW) * 0.5) (h - 16.0) titleW titleH titleA (Just (rgb 0.12 0.16 0.22)))
        , OverlayStamp (StampedAsset2D ((w - eqW) * 0.5) 8.0 eqW eqHf eqA (Just lblCol))
        ]

  let cam = CameraSpec
        { camEye             = (10.6, -11.4, 6.8)
        , camTarget          = (0.10, 0.10, 0.15)
        , camFovDeg          = 34.0
        , camOrthoHalfHeight = Nothing
        , camNear            = Nothing
        , camFar             = Nothing
        }
      view = defaultView
        |> withCamera cam
        |> withLighting (LightingSpec (0.42, -0.52, 0.74) 0.58 0.48)
        |> withRender (defaultRender |> withBgColor (Just white))
        |> withTuning (Just (defaultTuning { tunSilSmoothNormBias = 0.012, tunSilSmoothViewBias = 0.004 }))
      fullScene = mconcat
        [ surfScene, xAxis, yAxis, zAxis, axisTicks, xName, yName, zName
        , overlayNode overlay
        ]
  renderScene view vp fullScene

-- ---------------------------------------------------------------------------
-- Entrypoint
-- ---------------------------------------------------------------------------

buildDemo :: Draw ()
buildDemo = do
  let vp = Viewport 310.0 340.0
  leftBox  <- buildLeftPanel vp
  rightBox <- buildRightPanel vp
  let page = hcat [leftBox, strutX 12.0, rightBox]
  _ <- shipoutPdf "review/surface_plot_3d_demo.pdf" defaultPdfSpec page
  pure ()

main :: IO ()
main = do
  createDirectoryIfMissing True "review"
  sock <- fmap (fromMaybe "/tmp/mathdraw.sock") (lookupEnv "MATHDRAW_SOCKET")
  res <- runMathDraw sock buildDemo
  case res of
    Left err -> putStrLn ("SurfacePlot3DDemo failed: " ++ show err) >> exitFailure
    Right () -> putStrLn "Wrote review/surface_plot_3d_demo.pdf"
