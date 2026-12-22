module Main (main) where

import Control.Monad (void)
import TextSpec (testText, testTextSocket)
import qualified Data.ByteString as BS
import MathDraw.Core
import MathDraw.Core.Types (Mesh3D (..), unDraw)
import MathDraw.Core.Encode (encStroke)
import MathDraw.Core.Session (rpcDraw)
import MathDraw.Core.Wire (decodeSsiBackend, decodeSsiCompleteness)
import MathDraw.Core.Dual
  ( Dual (..)
  , constD
  , dualDeriv
  , evalSurfaceWithNormal
  , evalWithDeriv
  )
import qualified MathDraw.Core.Tolerance as Tol
import qualified MathDraw.Plain as P
import MathDraw.Plain ((|>))
import MathDraw.Wire.MsgPack (MpVal (..), decodeMp, encodeMp)
import System.Directory (doesFileExist, getFileSize)
import System.Environment (lookupEnv)
import System.Exit (exitFailure)

assertNear :: String -> Double -> Double -> Double -> IO ()
assertNear label actual expected tol =
  if abs (actual - expected) <= tol
    then pure ()
    else do
      putStrLn ("FAIL [" ++ label ++ "]: got " ++ show actual ++ ", expected " ++ show expected)
      exitFailure

assertTrue :: String -> Bool -> IO ()
assertTrue label cond =
  if cond
    then pure ()
    else do
      putStrLn ("FAIL [" ++ label ++ "]")
      exitFailure

identityMat4 :: Mat4
identityMat4 =
  [ 1, 0, 0, 0
  , 0, 1, 0, 0
  , 0, 0, 1, 0
  , 0, 0, 0, 1
  ]

translateMat4 :: Vec3 -> Mat4
translateMat4 (tx, ty, tz) =
  [ 1, 0, 0, 0
  , 0, 1, 0, 0
  , 0, 0, 1, 0
  , tx, ty, tz, 1
  ]

testPolyhedronSocket :: FilePath -> FilePath -> IO ()
testPolyhedronSocket sock out = do
  let points = [(0,0,0), (1,0,0), (0,1,0), (0,0,1)]
      faces = [[0,1,2], [1,0,3]]
      camera = P.defaultCamera { camTarget = (0,0,0), camOrthoHalfHeight = Just 1.5 }
      view = P.defaultView { viewCamera = camera, viewLighting = LightingSpec (0,0,1) 0.2 0.8 }
      material = P.defaultMaterial { matShading = Gouraud, matSpecular = 0 }
      spec = MdvaSpec 1 1 CoordI32PlanarDelta 64 PlaybackLoop PolicyVectorOnly P.white
      path name = out ++ "/polyhedron-" ++ name ++ ".mdva"
      sample (name, opts) = shipoutMdva (path name) spec 1 $ \_ -> do
        mesh <- meshPolyhedron opts points faces
        renderScene view (Viewport 120 120) (P.meshNode mesh material P.noSilhouette)
      cases = [("flat", P.defaultPolyhedron), ("sharp", PolyhedronSpec (Just 45)),
               ("smooth", PolyhedronSpec (Just 100)), ("again", P.defaultPolyhedron)]
  result <- runMathDraw sock (mapM_ sample cases)
  assertTrue ("polyhedron RPC " ++ show result) (result == Right ())
  files <- mapM (BS.readFile . path . fst) cases
  case files of
    [flat, sharp, smooth, again] -> do
      assertTrue "crease limit preserves hard faces" (flat == sharp && flat == again)
      assertTrue "smooth corners change the Gouraud payload" (smooth /= flat)
    _ -> exitFailure

runLiveIntegration :: FilePath -> FilePath -> IO ()
runLiveIntegration sockPath outDir = do
  testPolyhedronSocket sockPath outDir
  testTextSocket sockPath outDir
  let pdfPath = outDir ++ "/core_v3_test.pdf"
      svgPath = outDir ++ "/core_v3_test.svg"
      glbPath = outDir ++ "/core_v3_test.glb"
      mat = MaterialSpec
        { matBaseColor      = Color 0.25 0.55 0.85 1.0
        , matBackColor      = Nothing
        , matSpecular       = 0.2
        , matShininess      = 24.0
        , matCreaseAngleDeg = 32.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      sil = SilhouetteSpec (Just (StrokeStyle (Color 0.1 0.1 0.1 1.0) 0.6 [] JoinRound CapRound 4)) Nothing
      view = ViewSpec
        { viewCamera   = CameraSpec (4.0, 3.0, 2.5) (0.0, 0.0, 0.0) 35.0 Nothing (Just 0.05) (Just 500.0)
        , viewLighting = LightingSpec (1.0, 1.0, 2.0) 0.35 0.65
        , viewRender   = RenderSpec HiddenLine OpaqueOnly Nothing Nothing
        , viewTuning   = Nothing
        }
      vp = Viewport 180.0 120.0
  let closeEarly = rpcDraw (MpMap [("op", MpStr "EndScope"), ("transfer", MpArr [])]) (const (Right ()))
      primary = DrawError "PRIMARY" "intentional action failure"
  cleanup <- runMathDraw sockPath (withScope ReleaseAll closeEarly)
  assertTrue "report cleanup underflow after success" (case cleanup of
    Left (DrawError "INVALID_SCOPE" _) -> True
    _ -> False)
  both <- runMathDraw sockPath (withScope ReleaseAll (closeEarly >> drawError primary :: Draw ()))
  assertTrue "preserve primary error on cleanup underflow" (both == Left primary)
  res <- runMathDraw sockPath $ do
    cyl <- meshCylinder (CylinderSpec (0, 0, 0) 0.7 (-0.8) 0.8 24 4 True)
    cn  <- meshCone (ConeSpec (0, 0, -0.5) 0.6 0.0 1.2 24 6 True 0.0)
    cut <- meshBool (BoolSpec SolverManifold 32.0) BoolDifference cyl cn
    (bmin, bmax) <- meshBounds cut
    let scene = mempty
          { sceneMeshes =
              [ MeshNode cut identityMat4 mat sil
              , MeshNode cn (translateMat4 (1.5, 0.0, 0.0)) mat sil
              ]
          }
    panel3d <- renderScene view vp scene
    pix <- assetPixels (PixelSpec 2 1 RGBA8 False) (BS.pack [255, 0, 0, 255, 0, 128, 255, 200])
    let stamp = StampedAsset2D 4.0 4.0 40.0 20.0 pix Nothing
        ovLayer = Overlay2DLayer Nothing [] [stamp]
    panel2d <- renderOverlay (Viewport 48.0 28.0) ovLayer
    let composed = hcat [panel3d, strutX 8.0, vcat [panel2d, strutY 4.0]]
    void (shipoutPdf pdfPath (PdfSpec PdfOutlines Nothing) composed)
    shipoutSvg svgPath composed
    shipoutGlb glbPath scene
    ssiStrict <- intersectSurfaces
      (P.defaultSsi { ssiGridRes = 16, ssiRequireSymbolic = True })
      (ImplicitEq "x^2 + y^2 + z^2 == 4")
      (ImplicitEq "(x - 1)^2 + y^2 == 1")
    splitMeshRes <- meshSplit (SplitSpec SolverManifold 32.0) (MeshCutter cn) cyl
    splitImpRes <- meshSplit
      (SplitSpec SolverManifold 32.0)
      (ImplicitCutter (ImplicitEq "z - 0.15*sin(2*x)") (ImplicitCutSpec (Just 0.18) 0.0 (Just 1.0e-4)))
      cyl
    splitMeshBounds <- meshBounds (splitPositive splitMeshRes)
    splitImpBounds <- meshBounds (splitNegative splitImpRes)
    scopedBounds <- withScope ReleaseAll $ withScope ReleaseAll $ do
      tmp <- meshSphere (SphereSpec (0, 0, 0) 0.5 12 6)
      meshBounds tmp
    hpClasses <- mapM
      (\p -> P.regionHalfPlane p (1.0, 0.0) ((-1.0, -1.0), (1.0, 1.0)) >>= \r -> regionSign r [(-0.5, 0.0), (0.5, 0.0)])
      [(0.0, 0.0), (0.0, 100.0), (-100.0, 0.0)]
    fitSphere <- meshSphere (SphereSpec (1.0, 0.0, 0.0) 0.5 24 12)
    let fitSc = P.meshNode fitSphere P.defaultMaterial P.defaultSilhouette
        fitVp = Viewport 100.0 100.0
        runFit cx = do
          let cam = CameraSpec (cx, 0.0, 10.0) (0.0, 0.0, 0.0) 35.0 (Just 2.0) Nothing Nothing
          v <- P.fitView 10.0 fitVp (P.defaultView { viewCamera = cam }) fitSc
          measureScene (viewCamera v) fitVp fitSc
    fitMeasures <- mapM runFit [0.0, 0.7, 1.2]
    pure (bmin, bmax, assetSizePt pix, scopedBounds, ssiStrict, splitMeshBounds, splitImpBounds, hpClasses, fitMeasures)
  case res of
    Left err -> do
      putStrLn ("FAIL [live daemon]: " ++ show err)
      exitFailure
    Right ((cx0, cy0, cz0), (cx1, cy1, cz1), (pw, ph), ((sx0, sy0, sz0), (sx1, sy1, sz1)), ssiStrict, ((_, _, um0), (_, _, um1)), ((_, _, li0), (_, _, li1)), hpClasses, fitMeasures) -> do
      assertTrue "bool diff x bounds" (cx0 < -0.6 && cx1 > 0.6)
      assertTrue "bool diff y bounds" (cy0 < -0.6 && cy1 > 0.6)
      assertTrue "bool diff z bounds" (cz0 < -0.75 && cz1 > 0.75)
      assertNear "scoped sphere x min" sx0 (-0.5) 0.05
      assertNear "scoped sphere x max" sx1 0.5 0.05
      assertNear "scoped sphere y min" sy0 (-0.5) 0.05
      assertNear "scoped sphere y max" sy1 0.5 0.05
      assertNear "scoped sphere z min" sz0 (-0.5) 0.05
      assertNear "scoped sphere z max" sz1 0.5 0.05
      assertTrue "splitMesh upper z span" (um1 > um0 && um0 >= -0.85 && um1 <= 0.85)
      assertTrue "splitImplicit lower z span" (li1 > li0 && li0 < -0.7 && li1 < 0.3)
      assertTrue "regionHalfPlane reference invariance"
        (hpClasses == [[PtOutside, PtInside], [PtOutside, PtInside], [PtInside, PtInside]])
      mapM_ (\m -> case m of
        Just sm -> do
          let (ix0, iy0) = smInkMin sm
              (ix1, iy1) = smInkMax sm
          assertTrue ("fitView ink x in [9,91]: " ++ show (ix0, ix1)) (ix0 >= 9.0 && ix1 <= 91.0)
          assertTrue ("fitView ink y in [9,91]: " ++ show (iy0, iy1)) (iy0 >= 9.0 && iy1 <= 91.0)
        Nothing -> do
          putStrLn "FAIL [fitView]: expected SceneMeasure"
          exitFailure) fitMeasures
      assertNear "pixel asset width" pw 2.0 Tol.arcLengthMin
      assertTrue "live SSI returned branches" (not (null (ssiBranches ssiStrict)))
      assertTrue "live SSI returned symbolic singularity" (not (null (ssiSingularities ssiStrict)))
      case ssiBackend ssiStrict of
        SsiSymbolic bk -> assertTrue "live SSI symbolic backend non-empty" (not (null bk))
        SsiNumericalFallback reason -> do
          putStrLn ("FAIL [live SSI]: unexpected fallback: " ++ reason)
          exitFailure
      assertNear "pixel asset height" ph 1.0 Tol.arcLengthMin
      mapM_ (\p -> do
        ex <- doesFileExist p
        assertTrue ("output exists: " ++ p) ex
        sz <- getFileSize p
        assertTrue ("output non-empty: " ++ p) (sz > 0)) [pdfPath, svgPath, glbPath]
      putStrLn "Live Core daemon integration test passed."

testPlainLayer :: Double -> IO ()
testPlainLayer eps = do
  -- Units & colors
  assertNear "mm conversion" (P.mm 25.4) 72.0 eps
  assertNear "cm conversion" (P.cm 2.54) 72.0 eps
  assertNear "inch conversion" (P.inch 1.0) 72.0 eps
  assertTrue "withAlpha" (P.withAlpha 0.4 P.black == Color 0.0 0.0 0.0 0.4)
  assertTrue "mixColor midpoint" (P.mixColor 0.5 P.black P.white == Color 0.5 0.5 0.5 1.0)

  -- Vector, plane, and matrix algebra
  let (ux, uy, uz) = P.vUnit (3.0, 4.0, 0.0)
  assertNear "vUnit x" ux 0.6 eps
  assertNear "vUnit y" uy 0.8 eps
  assertNear "vUnit z" uz 0.0 eps
  assertTrue "vUnit zero safe" (P.vUnit (0.0, 0.0, 0.0) == (0.0, 0.0, 0.0))
  let (pa, pb, pc, pd) = P.planeFromPointNormal (0.0, 0.0, 3.0) (0.0, 0.0, 5.0)
  assertNear "plane a" pa 0.0 eps
  assertNear "plane b" pb 0.0 eps
  assertNear "plane c" pc 1.0 eps
  assertNear "plane d" pd (-3.0) eps
  let xf = P.matMul (P.matTranslate (1.0, 2.0, 3.0)) (P.matRotateZ (pi / 2.0))
      (px, py, pz) = P.matApplyPt xf (1.0, 0.0, 0.0)
      (vx, vy, vz) = P.matApplyVec xf (1.0, 0.0, 0.0)
  assertNear "matApplyPt x" px 1.0 eps
  assertNear "matApplyPt y" py 3.0 eps
  assertNear "matApplyPt z" pz 3.0 eps
  assertNear "matApplyVec x" vx 0.0 eps
  assertNear "matApplyVec y" vy 1.0 eps
  assertNear "matApplyVec z" vz 0.0 eps
  let (rx, ry, rz) = P.matApplyPt (P.matRotateAxis (0.0, 0.0, 2.0) (pi / 2.0)) (1.0, 0.0, 0.0)
  assertNear "matRotateAxis x" rx 0.0 eps
  assertNear "matRotateAxis y" ry 1.0 eps
  assertNear "matRotateAxis z" rz 0.0 eps

  -- Canonical defaults and (|>) + with* modifiers
  assertTrue "defaultCylinder centered at origin" (cylCenter P.defaultCylinder == (0.0, 0.0, 0.0))
  assertTrue "defaultRender uses OpaqueOnly" (outlineVisibility P.defaultRender == OpaqueOnly)
  assertTrue "defaultSplit uses SolverAuto" (splitSolver P.defaultSplit == SolverAuto)
  assertTrue "defaultMeshImport normalizes unit" (importNormalizeUnit P.defaultMeshImport)
  assertTrue "polyhedron defaults to face normals" (P.defaultPolyhedron == PolyhedronSpec Nothing)
  let checkAngle angle = do
        result <- unDraw (meshPolyhedron (PolyhedronSpec (Just angle)) [] []) (error "unexpected RPC")
        assertTrue "invalid polyhedron crease angle" (case result of
          Left (DrawError "INVALID_SPEC" _) -> True
          _ -> False)
  mapM_ checkAngle [-1,181,0/0,1/0]
  let mat = P.defaultMaterial
        |> P.withBaseColor (P.rgb 0.2 0.3 0.4)
        |> P.withShading Gouraud
        |> P.withSpecular 0.5
      cam = P.defaultCamera
        |> P.withOrtho 2.5
        |> P.withClip 0.1 100.0
      vw  = P.defaultView
        |> P.withCamera cam
        |> P.withRender (P.defaultRender |> P.withBgColor (Just P.white))
  assertTrue "withBaseColor" (matBaseColor mat == Color 0.2 0.3 0.4 1.0)
  assertTrue "withShading" (matShading mat == Gouraud)
  assertNear "withSpecular" (matSpecular mat) 0.5 eps
  assertTrue "withOrtho" (camOrthoHalfHeight (viewCamera vw) == Just 2.5)
  assertTrue "withClip" (camNear (viewCamera vw) == Just 0.1 && camFar (viewCamera vw) == Just 100.0)
  assertTrue "withBgColor" (bgColor (viewRender vw) == Just P.white)

  -- Sampling and 2D layout combinators
  let c = P.sampleCurve (\t -> (cos t, sin t, 0)) (0.0, pi) 4
  assertTrue "sampleCurve point count" (length (curvePoints c) == 5 && length (curveTangents c) == 5)
  assertTrue "hcatSep" (P.hcatSep 4.0 [strutX 1.0, strutX 2.0] == hcat [strutX 1.0, strutX 4.0, strutX 2.0])
  assertTrue "vcatSep" (P.vcatSep 3.0 [strutY 1.0, strutY 2.0] == vcat [strutY 1.0, strutY 3.0, strutY 2.0])

main :: IO ()
main = do
  let pen = (P.strokeSolid P.black 1.35) { strokeLineJoin = JoinBevel, strokeLineCap = CapSquare, strokeMiterLimit = 20 }
  assertTrue "default stroke" (P.strokeSolid P.black 1 == StrokeStyle P.black 1 [] JoinRound CapRound 4)
  case encStroke pen of
    MpMap fields -> assertTrue "stroke wire values"
      (lookup "line_join" fields == Just (MpStr "Bevel") && lookup "line_cap" fields == Just (MpStr "Square")
        && lookup "miter_limit" fields == Just (MpFloat 20))
    _ -> assertTrue "stroke wire map" False
  testText
  let eps = Tol.arcLengthMin
  -- 1. Dual Eq/Ord and pole protection.
  assertTrue "Dual Eq ignores derivative" (Dual pi 1.0 == Dual pi 0.0)
  assertTrue "Dual Ord compares real part" (compare (Dual 2.0 9.0) (Dual 2.0 (-3.0)) == EQ)
  assertTrue "Dual Ord ordering" (Dual 1.0 10.0 < Dual 2.0 0.0)

  let dSqrt = dualDeriv (sqrt (Dual 0.0 1.0))
      dAsin = dualDeriv (asin (Dual 1.0 1.0))
      dAcos = dualDeriv (acos (Dual (-1.0) 1.0))
  assertTrue "sqrt(0) finite" (not (isNaN dSqrt) && not (isInfinite dSqrt) && dSqrt == 0.0)
  assertTrue "asin(1) finite" (not (isNaN dAsin) && not (isInfinite dAsin) && dAsin == 0.0)
  assertTrue "acos(-1) finite" (not (isNaN dAcos) && not (isInfinite dAcos) && dAcos == 0.0)
  let ((pv1, _, _), (pd1, _, _)) = evalWithDeriv (\x -> (x ** 2, x ^ (2 :: Int), x * x)) (-2.0)
      ((pv0, _, _), (pd0, _, _)) = evalWithDeriv (\x -> (x ** 2, x ^ (2 :: Int), x * x)) 0.0
      ((ev3, _, _), (ed3, _, _)) = evalWithDeriv (\x -> (2 ** x, 0, 0)) 3.0
  assertNear "Dual (-2)**2 val" pv1 4.0 eps
  assertNear "Dual (-2)**2 deriv" pd1 (-4.0) eps
  assertNear "Dual 0**2 val" pv0 0.0 eps
  assertNear "Dual 0**2 deriv" pd0 0.0 eps
  assertNear "Dual 2**3 val" ev3 8.0 eps
  assertNear "Dual 2**3 deriv" ed3 (8.0 * log 2.0) eps

  -- 2. Analytic curve derivative and surface normal.
  let pitch = 0.35 :: Double
      ((_, _, _), (dx, dy, dz)) =
        evalWithDeriv (\t -> (cos t, sin t, constD pitch * t)) (pi / 4.0)
  assertNear "helix dx" dx (-sin (pi / 4.0)) eps
  assertNear "helix dy" dy (cos (pi / 4.0)) eps
  assertNear "helix dz" dz pitch eps

  let ((px, py, pz), (nx, ny, nz)) =
        evalSurfaceWithNormal
          (\u v -> (sin v * cos u, sin v * sin u, cos v))
          0.0
          (pi / 2.0)
  assertNear "sphere x" px 1.0 eps
  assertNear "sphere y" py 0.0 eps
  assertNear "sphere z" pz 0.0 eps
  assertNear "sphere nx (r_u x r_v)" nx (-1.0) eps
  assertNear "sphere ny" ny 0.0 eps
  assertNear "sphere nz" nz 0.0 eps

  let (_, tangent) = evalWithDeriv (\t -> (t * t, t * t * t, 0)) 0
      (_, pole) = evalSurfaceWithNormal (\u v -> (sin v * cos u, sin v * sin u, cos v)) 0 0
  assertTrue "stationary tangent" (tangent == (0, 0, 0))
  assertTrue "degenerate polar cross product" (pole == (0, 0, 0))

  -- 3. Pure Scene3D Monoid, CurveNode accessor, Box2D layout, and local Mat4 validation.
  let cNode = CurveNode (Curve3D [(0, 0, 0), (1, 0, 0)] []) (StrokeStyle (Color 0 0 0 1) 0.5 [] JoinRound CapRound 4) Nothing False Nothing []
      s1 = mempty { sceneCurves = [cNode] }
      box = hcat [strutX 10.0, vcat [strutY 5.0]]
      dummyMat = MaterialSpec (Color 1 0 0 1) Nothing 0.2 24.0 32.0 Nothing Nothing PerSheetGroup Gouraud
      dummySil = SilhouetteSpec Nothing Nothing
      dummyView = ViewSpec (CameraSpec (3, 3, 2) (0, 0, 0) 35 Nothing Nothing Nothing) (LightingSpec (1, 1, 2) 0.3 0.7) (RenderSpec HiddenLine HiddenLine Nothing Nothing) Nothing
      badScene = mempty { sceneMeshes = [MeshNode (Mesh3D 1) [1, 2, 3] dummyMat dummySil] }
      isInvalidTransform (Left (DrawError "INVALID_TRANSFORM" _)) = True
      isInvalidTransform _                                        = False
  assertTrue "CurveNode curveGeometry" (curvePoints (curveGeometry cNode) == [(0, 0, 0), (1, 0, 0)])
  assertTrue "Scene3D Monoid identity" (s1 <> mempty == s1 && mempty <> s1 == s1)
  assertTrue "Box2D equality" (box == hcat [strutX 10.0, vcat [strutY 5.0]])
  assertTrue "Box2D distinguishes dropped child" (box /= hcat [strutX 10.0])
  assertTrue "Box2D distinguishes empty vcat" (box /= hcat [strutX 10.0, vcat []])
  e1 <- unDraw (meshTransform [1, 2, 3] (Mesh3D 1)) (error "should not touch conn")
  e2 <- unDraw (meshInstanced (Mesh3D 1) [([1, 2, 3], Nothing)]) (error "should not touch conn")
  e3 <- unDraw (renderScene dummyView (Viewport 100 100) badScene) (error "should not touch conn")
  e4 <- unDraw (shipoutGlb "unused.glb" badScene) (error "should not touch conn")
  assertTrue "meshTransform rejects bad Mat4" (isInvalidTransform e1)
  assertTrue "meshInstanced rejects bad Mat4" (isInvalidTransform e2)
  assertTrue "renderScene rejects bad nodeTransform" (isInvalidTransform e3)
  assertTrue "shipoutGlb rejects bad nodeTransform" (isInvalidTransform e4)

  -- 4. MathDraw.Plain format helpers.
  testPlainLayer eps

  -- 5. MessagePack UTF-8, binary round trips, and SSI backend wire decoding.
  let label = MpStr "\20013\25991\945\128512.pdf"
      binary = MpBin (BS.pack [0 .. 255])
  assertTrue "UTF-8 round trip" (decodeMp (encodeMp label) == Right label)
  assertTrue "binary round trip" (decodeMp (encodeMp binary) == Right binary)
  assertTrue "defaultSsi allows fallback by default" (not (ssiRequireSymbolic P.defaultSsi))
  assertTrue "decodeSsiBackend symbolic"
    (decodeSsiBackend [("backend", MpStr "giac 1.9.0"), ("fallback_reason", MpNil)]
      == Right (Right "giac 1.9.0"))
  assertTrue "decodeSsiBackend fallback"
    (decodeSsiBackend [("backend", MpNil), ("fallback_reason", MpStr "timed out")]
      == Right (Left "timed out"))
  assertTrue "decodeSsiCompleteness parses exact"
    (decodeSsiCompleteness [("completeness", MpStr "exact")] == Right (Just "exact"))
  assertTrue "decodeSsiCompleteness rejects missing field"
    (case decodeSsiCompleteness [] of
       Left _ -> True
       Right _ -> False)
  assertTrue "decodeSsiCompleteness rejects non-string"
    (case decodeSsiCompleteness [("completeness", MpInt 1)] of
       Left _  -> True
       Right _ -> False)
  assertTrue "decodeSsiBackend rejects missing fields"
    (case decodeSsiBackend [("backend", MpNil), ("fallback_reason", MpNil)] of
      Left _ -> True
      Right _ -> False)

  -- 6. Optional live daemon end-to-end test.
  mSock <- lookupEnv "MATHDRAW_TEST_SOCKET"
  mOut  <- lookupEnv "MATHDRAW_TEST_OUTDIR"
  case (mSock, mOut) of
    (Just sock, Just outDir) -> runLiveIntegration sock outDir
    _                        -> pure ()

  putStrLn "All MathDraw Haskell2010 Core + Plain tests passed."
