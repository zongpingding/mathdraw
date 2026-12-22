-- Topological constructions: torus knots, closed tubular sweeps, and polyhedral net unfolding.
module MathDraw.Lab.Topology
  ( torusSurface
  , torusKnotPoint
  , torusKnotCurve
  , closedSweep
  , Hinge (..)
  , PolyNet (..)
  , dodecahedronNet
  , unfoldTransforms
  , verifyNetEdges
  , polyNetItems
  ) where

import Data.List (foldl', sortBy)
import Data.Ord (comparing)
import GHC.Stack (HasCallStack)
import qualified MathDraw.Core as C
import MathDraw.Lab.Geometry (Item3D, Shape3D, shapeFromDraw, solidAt, transformFromMat4)
import MathDraw.Lab.Internal.Diagnostic
import MathDraw.Lab.Internal.Eval3D (evalSweep)
import MathDraw.Lab.Internal.Mat4
import MathDraw.Lab.Surfaces (paramSurfaceDual)

-- Standard torus surface of major radius majorR and minor radius minorR.
torusSurface :: HasCallStack => Double -> Double -> (Int, Int) -> Shape3D
torusSurface majorR minorR segs =
  let f u v =
        let r = fromRational (toRational majorR) + fromRational (toRational minorR) * cos v
        in (r * cos u, r * sin u, fromRational (toRational minorR) * sin v)
  in paramSurfaceDual f (0.0, 2.0 * pi) (0.0, 2.0 * pi) segs (True, True)

-- Exact point and unit tangent on a (p, q) torus knot at parameter t in [0, 2*pi].
torusKnotPoint :: Int -> Int -> Double -> Double -> Double -> (C.Pt3, C.Vec3)
torusKnotPoint p q majorR minorR t =
  let pf = fromIntegral p
      qf = fromIntegral q
      cq = cos (qf * t)
      sq = sin (qf * t)
      cp = cos (pf * t)
      sp = sin (pf * t)
      r = majorR + minorR * cq
      dr = -minorR * qf * sq
      pt = (r * cp, r * sp, minorR * sq)
      vel = (dr * cp - r * pf * sp, dr * sp + r * pf * cp, minorR * qf * cq)
  in (pt, normalize3 vel)

-- Strictly closed (p, q) torus knot curve with matching seam point and tangent.
torusKnotCurve
  :: HasCallStack
  => Int
  -> Int
  -> Double
  -> Double
  -> Int
  -> C.Draw C.Curve3D
torusKnotCurve p q majorR minorR nSegs
  | p == 0 || q == 0 || majorR <= 0.0 || minorR <= 0.0 || nSegs < 16 =
      failDiag (LabDiagnostic "LAB_INVALID_KNOT" "torusKnotCurve"
        "Torus knot requires non-zero (p, q), positive radii, and nSegs >= 16"
        "pass e.g. torusKnotCurve 2 3 1.4 0.55 180"
        (captureOrigin "torusKnotCurve"))
  | otherwise =
      let ts = [2.0 * pi * fromIntegral i / fromIntegral nSegs | i <- [0 .. nSegs - 1]]
          samples = map (torusKnotPoint p q majorR minorR) ts
          p0 = fst (head samples)
          t0 = snd (head samples)
          pts = map fst samples ++ [p0]
          tans = map snd samples ++ [t0]
      in pure (C.Curve3D pts tans)

-- Closed tubular sweep validating a non-degenerate 2D profile before calling Core.meshSweep.
closedSweep :: HasCallStack => C.Profile2D -> C.Curve3D -> Shape3D
closedSweep prof crv = shapeFromDraw $ do
  let profPts = case prof of
        C.ClosedProfile ps -> ps
        C.OpenProfile ps   -> ps
      degenerate = length profPts < 3 || profileSpan profPts < 1.0e-6
  if degenerate
    then failDiag (LabDiagnostic "LAB_DEGENERATE_PROFILE" "closedSweep"
           "Closed sweep profile is degenerate (fewer than 3 points or near-zero radius)"
           "use circleProfile r n with r > 0 and n >= 6"
           (captureOrigin "closedSweep"))
    else evalSweep (C.SweepSpec False (Just True) 1.0e-5) prof crv

profileSpan :: [C.Pt2] -> Double
profileSpan [] = 0.0
profileSpan (p0 : ps) =
  maximum (0.0 : [sqrt ((x - fst p0) ^ (2 :: Int) + (y - snd p0) ^ (2 :: Int)) | (x, y) <- ps])

data Hinge = Hinge
  { hingeParent :: Int
  , hingeChild  :: Int
  , hingePivot  :: C.Pt3
  , hingeAxis   :: C.Vec3
  , hingeAngle  :: Double
  } deriving (Show, Eq)

data PolyNet = PolyNet
  { netVertices :: [C.Pt3]
  , netFaces    :: [[Int]]
  , netHinges   :: [Hinge]
  } deriving (Show, Eq)

dodecaVerts :: [C.Pt3]
dodecaVerts =
  let phi = (1.0 + sqrt 5.0) * 0.5
      psi = 1.0 / phi
      invR = 1.0 / sqrt 3.0
      sc (x, y, z) = (x * invR, y * invR, z * invR)
      cube = [(sx, sy, sz) | sx <- [-1.0, 1.0], sy <- [-1.0, 1.0], sz <- [-1.0, 1.0]]
      yz = [(0.0, sy * psi, sz * phi) | sy <- [-1.0, 1.0], sz <- [-1.0, 1.0]]
      xz = [(sx * phi, 0.0, sz * psi) | sx <- [-1.0, 1.0], sz <- [-1.0, 1.0]]
      xy = [(sx * psi, sy * phi, 0.0) | sx <- [-1.0, 1.0], sy <- [-1.0, 1.0]]
  in map sc (cube ++ yz ++ xz ++ xy)

faceBasis :: C.Vec3 -> (C.Vec3, C.Vec3)
faceBasis n =
  let ref = if abs (dot3 n (0.0, 0.0, 1.0)) < 0.9 then (0.0, 0.0, 1.0) else (0.0, 1.0, 0.0)
      u = normalize3 (cross3 ref n)
      v = cross3 n u
  in (u, v)

dodecaFaces :: [[Int]]
dodecaFaces =
  let phi = (1.0 + sqrt 5.0) * 0.5
      centers =
        [(0.0, sy * phi, sz) | sy <- [1.0, -1.0], sz <- [1.0, -1.0]]
        ++ [(sx, 0.0, sz * phi) | sx <- [1.0, -1.0], sz <- [1.0, -1.0]]
        ++ [(sx * phi, sy, 0.0) | sx <- [1.0, -1.0], sy <- [1.0, -1.0]]
      indexed = zip [0 :: Int ..] dodecaVerts
      mkFace c =
        let n = normalize3 c
            (u, v) = faceBasis n
            top5 = take 5 (sortBy (comparing (\(_, p) -> negate (dot3 p n))) indexed)
            cen = scaleVec3 0.2 (foldl' add3 (0.0, 0.0, 0.0) (map snd top5))
            ang (_, p) =
              let d = sub3 p cen
              in atan2 (dot3 d v) (dot3 d u)
        in map fst (sortBy (comparing ang) top5)
  in map mkFace centers

faceNormalAt :: [C.Pt3] -> [Int] -> C.Vec3
faceNormalAt verts idxs =
  let pts = map (verts !!) idxs
      cen = scaleVec3 (1.0 / fromIntegral (length pts)) (foldl' add3 (0.0, 0.0, 0.0) pts)
  in normalize3 cen

faceEdges :: [Int] -> [(Int, Int)]
faceEdges [] = []
faceEdges xs = zip xs (tail xs ++ [head xs])

canonEdge :: (Int, Int) -> (Int, Int)
canonEdge (a, b) = if a < b then (a, b) else (b, a)

buildHinges :: [C.Pt3] -> [[Int]] -> [Hinge]
buildHinges verts faces = go [0] [0] []
  where
    nFaces = length faces
    normals = map (faceNormalAt verts) faces
    edgeSets = map (map canonEdge . faceEdges) faces
    shared fi fj = [e | e <- edgeSets !! fi, e `elem` (edgeSets !! fj)]
    go [] _ acc = reverse acc
    go (p : q) visited acc =
      let nbrs =
            [ (c, head es)
            | c <- [0 .. nFaces - 1]
            , not (c `elem` visited)
            , let es = shared p c
            , not (null es)
            ]
          mkHinge (c, (u, v)) =
            let pu = verts !! u
                pv = verts !! v
                axis = normalize3 (sub3 pv pu)
                np = normals !! p
                nc = normals !! c
                ang = atan2 (dot3 axis (cross3 nc np)) (dot3 nc np)
            in Hinge p c pu axis ang
      in go (q ++ map fst nbrs) (visited ++ map fst nbrs) (reverse (map mkHinge nbrs) ++ acc)

-- Regular dodecahedron with BFS spanning-tree unfolding hinges.
dodecahedronNet :: PolyNet
dodecahedronNet = PolyNet dodecaVerts dodecaFaces (buildHinges dodecaVerts dodecaFaces)

-- World transforms for each face at unfold fraction t in [0, 1].
unfoldTransforms :: PolyNet -> Double -> C.Mat4 -> [C.Mat4]
unfoldTransforms net t rootXf =
  let step acc h =
        let mPar = maybe rootXf id (lookup (hingeParent h) acc)
            a = hingePivot h
            rot = matTranslate a
                  `matMul` matRotateAxis (hingeAxis h) (t * hingeAngle h)
                  `matMul` matTranslate (scaleVec3 (-1.0) a)
        in acc ++ [(hingeChild h, mPar `matMul` rot)]
      pairs = foldl' step [(0, rootXf)] (netHinges net)
  in [maybe rootXf id (lookup i pairs) | i <- [0 .. length (netFaces net) - 1]]

-- Pure geometric invariant check: returns (maxEdgeLengthError, maxHingePivotSeamError) at t.
verifyNetEdges :: PolyNet -> Double -> (Double, Double)
verifyNetEdges net t =
  let verts = netVertices net
      faces = netFaces net
      xfs = unfoldTransforms net t matIdentity
      edgeErrs =
        [ abs (norm3 (sub3 (applyMat4Point xf (verts !! u)) (applyMat4Point xf (verts !! v)))
               - norm3 (sub3 (verts !! u) (verts !! v)))
        | (f, xf) <- zip faces xfs
        , (u, v) <- faceEdges f
        ]
      hingeErrs =
        [ let mP = xfs !! hingeParent h
              mC = xfs !! hingeChild h
              p1 = hingePivot h
              p2 = add3 p1 (hingeAxis h)
              e1 = norm3 (sub3 (applyMat4Point mP p1) (applyMat4Point mC p1))
              e2 = norm3 (sub3 (applyMat4Point mP p2) (applyMat4Point mC p2))
          in max e1 e2
        | h <- netHinges net
        ]
  in (maximum (0.0 : edgeErrs), maximum (0.0 : hingeErrs))

-- Build posed Item3D list for all faces of a PolyNet at unfold parameter t.
polyNetItems
  :: PolyNet
  -> Double
  -> C.Mat4
  -> C.MaterialSpec
  -> C.SilhouetteSpec
  -> C.Draw [Item3D]
polyNetItems net t rootXf mat sil = do
  let verts = netVertices net
      faces = netFaces net
      xfs = unfoldTransforms net t rootXf
  meshes <- mapM (\idxs -> C.meshPolyhedron (C.PolyhedronSpec Nothing) (map (verts !!) idxs) [[0 .. length idxs - 1]]) faces
  pure [solidAt (transformFromMat4 xf) mat sil (shapeFromDraw (pure m)) | (xf, m) <- zip xfs meshes]
