-- Parametric surfaces with exact Dual normals, tangent planes, implicit cutters, and camera framing.
module MathDraw.Lab.Surfaces
  ( paramSurfaceDual
  , surfacePointNormal
  , tangentPlanePatch
  , implicitCutter
  , fitOrthoCamera
  , sampleField3D
  , blendField3D
  , smin
  ) where

import Data.Bits (shiftL, (.|.))
import qualified Data.ByteString as BS
import qualified Data.ByteString.Builder as BSB
import qualified Data.ByteString.Lazy as BL
import Data.List (foldl')
import Data.Word (Word64)
import GHC.Float (castWord64ToDouble)
import GHC.Stack (HasCallStack)
import qualified MathDraw.Core as C
import MathDraw.Core.Dual (Dual, evalSurfaceWithNormal)
import MathDraw.Lab.Geometry (Shape3D, shapeFromDraw)
import MathDraw.Lab.Internal.Diagnostic
import MathDraw.Lab.Internal.Mat4

isFinite3 :: C.Pt3 -> Bool
isFinite3 (x, y, z) = not (isNaN x || isInfinite x || isNaN y || isInfinite y || isNaN z || isInfinite z)

-- Evaluate exact surface point and unit normal via first-order Dual automatic differentiation.
surfacePointNormal
  :: (Dual -> Dual -> (Dual, Dual, Dual))
  -> Double
  -> Double
  -> (C.Pt3, C.Vec3)
surfacePointNormal f u v =
  let (p, n) = evalSurfaceWithNormal f u v
  in (p, normalize3 n)

-- Build a parametric surface mesh with exact Dual normals.
paramSurfaceDual
  :: HasCallStack
  => (Dual -> Dual -> (Dual, Dual, Dual))
  -> (Double, Double)
  -> (Double, Double)
  -> (Int, Int)
  -> (Bool, Bool)
  -> Shape3D
paramSurfaceDual f (u0, u1) (v0, v1) (uSegs, vSegs) (uPer, vPer) = shapeFromDraw $ do
  if uSegs < 2 || vSegs < 2 || u0 >= u1 || v0 >= v1
    then failDiag (LabDiagnostic "LAB_INVALID_SURFACE" "paramSurfaceDual"
           "Surface requires uSegs >= 2, vSegs >= 2, u0 < u1, and v0 < v1"
           "provide valid domain bounds and grid counts"
           (captureOrigin "paramSurfaceDual"))
    else do
      let us = [u0 + (u1 - u0) * fromIntegral i / fromIntegral uSegs | i <- [0 .. uSegs]]
          vs = [v0 + (v1 - v0) * fromIntegral j / fromIntegral vSegs | j <- [0 .. vSegs]]
          samples = [evalSurfaceWithNormal f u v | v <- vs, u <- us]
          pts = map fst samples
          nrms = map snd samples
      if not (all isFinite3 pts && all isFinite3 nrms)
        then failDiag (LabDiagnostic "LAB_NONFINITE_SURFACE" "paramSurfaceDual"
               "Parametric surface produced non-finite points or normals"
               "check surface domain for singularities or division by zero"
               (captureOrigin "paramSurfaceDual"))
        else C.meshParamSurface C.ParamGridSpec
               { C.paramUCount    = uSegs + 1
               , C.paramVCount    = vSegs + 1
               , C.paramURange    = (u0, u1)
               , C.paramVRange    = (v0, v1)
               , C.paramPoints    = pts
               , C.paramNormals   = nrms
               , C.paramUPeriodic = uPer
               , C.paramVPeriodic = vPer
               }

-- Build a square planar patch centered at p0 with normal nVec and half-width halfSize.
tangentPlanePatch :: HasCallStack => C.Pt3 -> C.Vec3 -> Double -> Shape3D
tangentPlanePatch p0 nVec halfSize = shapeFromDraw $ do
  if not (isFinite3 p0 && isFinite3 nVec) || norm3 nVec < 1.0e-12 || halfSize <= 0.0
    then failDiag (LabDiagnostic "LAB_INVALID_TANGENT_PLANE" "tangentPlanePatch"
           "Tangent plane requires finite point, non-zero normal, and positive halfSize"
           "supply a valid surface point and normal vector"
           (captureOrigin "tangentPlanePatch"))
    else do
      let n = normalize3 nVec
          ref = if abs (dot3 n (0.0, 0.0, 1.0)) < 0.9 then (0.0, 0.0, 1.0) else (0.0, 1.0, 0.0)
          e1 = normalize3 (cross3 ref n)
          e2 = cross3 n e1
          mk s1 s2 = add3 p0 (add3 (scaleVec3 (s1 * halfSize) e1) (scaleVec3 (s2 * halfSize) e2))
          verts = [mk (-1) (-1), mk 1 (-1), mk 1 1, mk (-1) 1]
      C.meshPolyhedron verts [[0, 1, 2, 3]]

-- Half-space implicit cutter: negative = { f(x,y,z) <= level }, positive = { f(x,y,z) >= level }.
-- Strictly for splitting existing solids via Core.ImplicitCutter (not a standalone isosurface mesher).
implicitCutter :: String -> Double -> Maybe Double -> C.Cutter
implicitCutter eqExpr level mCellSize =
  C.ImplicitCutter (C.ImplicitEq eqExpr) (C.ImplicitCutSpec mCellSize level (Just 1.0e-4))

-- Frame an orthographic camera to fit one or more scenes using Core.measureScene.
-- Capped at 4 iterations; returns the last valid camera on fallback.
fitOrthoCamera
  :: Double
  -> C.Viewport
  -> C.CameraSpec
  -> [C.Scene3D]
  -> C.Draw C.CameraSpec
fitOrthoCamera marginPt vp@(C.Viewport vw vh) cam0 scenes = go (0 :: Int) cam0
  where
    availW = max 1.0 (vw - 2.0 * marginPt)
    availH = max 1.0 (vh - 2.0 * marginPt)
    mergeM a b = C.SceneMeasure
      { C.smInkMin = (min (fst (C.smInkMin a)) (fst (C.smInkMin b)), min (snd (C.smInkMin a)) (snd (C.smInkMin b)))
      , C.smInkMax = (max (fst (C.smInkMax a)) (fst (C.smInkMax b)), max (snd (C.smInkMax a)) (snd (C.smInkMax b)))
      , C.smDepthRange = (min (fst (C.smDepthRange a)) (fst (C.smDepthRange b)), max (snd (C.smDepthRange a)) (snd (C.smDepthRange b)))
      , C.smBehindCamera = C.smBehindCamera a || C.smBehindCamera b
      }
    go iter cam
      | iter >= 4 = pure cam
      | otherwise = do
          ms <- mapM (C.measureScene cam vp) scenes
          let valid = [m | Just m <- ms]
          case valid of
            [] -> pure cam
            (m0 : rest) -> do
              let m = foldl' mergeM m0 rest
                  (minX, minY) = C.smInkMin m
                  (maxX, maxY) = C.smInkMax m
                  inkW = max 1.0 (maxX - minX)
                  inkH = max 1.0 (maxY - minY)
                  scale = max (inkW / availW) (inkH / availH)
                  curH = maybe 4.0 id (C.camOrthoHalfHeight cam)
                  nextCam = cam { C.camOrthoHalfHeight = Just (curH * scale) }
              if abs (scale - 1.0) < 0.02
                then pure nextCam
                else go (iter + 1) nextCam

-- Polynomial smooth minimum (Inigo Quilez) for C1-smooth CSG blending of signed distance fields.
smin :: Double -> Double -> Double -> Double
smin k a b
  | k <= 0.0  = min a b
  | otherwise =
      let h = max 0.0 (k - abs (a - b)) / k
      in min a b - h * h * k * 0.25

-- Sample a pure 3D scalar field onto a little-endian f64 buffer matching Field3Spec layout.
sampleField3D :: C.Field3Spec -> (C.Pt3 -> Double) -> BS.ByteString
sampleField3D (C.Field3Spec nx ny nz (x0, y0, z0) (x1, y1, z1)) f =
  BL.toStrict . BSB.toLazyByteString $ mconcat
    [ BSB.doubleLE (f (x0 + (x1 - x0) * fromIntegral ix / fromIntegral (nx - 1)
                      , y0 + (y1 - y0) * fromIntegral iy / fromIntegral (ny - 1)
                      , z0 + (z1 - z0) * fromIntegral iz / fromIntegral (nz - 1)))
    | iz <- [0 .. nz - 1]
    , iy <- [0 .. ny - 1]
    , ix <- [0 .. nx - 1]
    ]

readDoubleLEAt :: BS.ByteString -> Int -> Double
readDoubleLEAt bs i =
  let b k = fromIntegral (BS.index bs (i + k)) :: Word64
      w = b 0
        .|. (b 1 `shiftL` 8)
        .|. (b 2 `shiftL` 16)
        .|. (b 3 `shiftL` 24)
        .|. (b 4 `shiftL` 32)
        .|. (b 5 `shiftL` 40)
        .|. (b 6 `shiftL` 48)
        .|. (b 7 `shiftL` 56)
  in castWord64ToDouble w

-- Elementwise blend of two little-endian f64 3D scalar field buffers.
blendField3D :: (Double -> Double -> Double) -> BS.ByteString -> BS.ByteString -> BS.ByteString
blendField3D combine a b =
  let n = min (BS.length a) (BS.length b) `div` 8
  in BL.toStrict . BSB.toLazyByteString $ mconcat
       [ BSB.doubleLE (combine (readDoubleLEAt a (i * 8)) (readDoubleLEAt b (i * 8)))
       | i <- [0 .. n - 1]
       ]
