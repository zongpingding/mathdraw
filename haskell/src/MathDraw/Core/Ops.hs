module MathDraw.Core.Ops where

import System.Directory (makeAbsolute)
import MathDraw.Core.Dual (Dual, evalSurfaceWithNormal)
import MathDraw.Core.Encode
import MathDraw.Core.Geometry
import MathDraw.Core.Session (rpcDraw)
import qualified MathDraw.Core.Tolerance as Tol
import MathDraw.Core.Types
import MathDraw.Core.Wire (decodeBranches, decodePaths2D, decodePointList)
import MathDraw.Std.Layout (Viewport (..))
import MathDraw.Wire.MsgPack (MpVal (..), expectDouble, expectUInt, lookupKey)

cutByPlane :: (Double, Double, Double, Double) -> CutSpec -> Geometry3D -> Draw CutResult
cutByPlane (a, b, c, d) opts targetRaw = do
  target <- bakeTranslate targetRaw
  let req = MpMap
        [ ("op", MpStr "CutByPlane")
        , ("target", encGeomInput target)
        , ("plane", MpArr [MpFloat a, MpFloat b, MpFloat c, MpFloat d])
        , ("solver", encSolver (cutSolver opts))
        , ("opts", MpMap
            [ ("cut_cap", MpBool (cutCap opts))
            , ("plane_eps", MpFloat (cutPlaneEps opts))
            , ("cap_weld_eps", MpFloat (cutCapWeldEps opts))
            ])
        ]
      parse kvs = do
        lo <- lookupKey "lower" kvs >>= expectUInt
        hi <- lookupKey "upper" kvs >>= expectUInt
        Right (CutResult (Geometry3D (GeomHandleRef lo) (0, 0, 0))
                         (Geometry3D (GeomHandleRef hi) (0, 0, 0)))
  rpcDraw req parse


wrapWith :: Geometry3D -> UVRect -> WrapSpec -> WrapStyle -> WrapSource -> Draw Wrapped3D
wrapWith raw (UVRect u0 u1 v0 v1) opts style source = do
  host <- bakeTranslate raw
  let req = MpMap
        [ ("op", MpStr "WrapWith")
        , ("host", encGeomInput host)
        , ("rect", MpMap [("u_min", MpFloat u0), ("u_max", MpFloat u1), ("v_min", MpFloat v0), ("v_max", MpFloat v1)])
        , ("opts", MpMap [("wrap_lift", MpFloat (wrapLift opts)), ("max_subdiv_step", MpFloat (wrapSubdivMax opts))])
        , ("style", MpMap [("opacity", MpFloat (wrapOpacity style)), ("tint", encMaybe encColor (wrapTint style))
                          , ("back", encBack (wrapBack style))])
        , ("source", encSource source)
        ]
  rpcDraw req (\kvs -> fmap Wrapped3D (lookupKey "handle" kvs >>= expectUInt))

sweep :: Profile2D -> SweepSpec -> Curve3DData -> Draw Geometry3D
sweep prof opts spine =
  let req = MpMap
        [ ("op", MpStr "Sweep")
        , ("spine", MpArr (map encVec3 (curveDataPts spine)))
        , ("tangents", MpArr (map encVec3 (curveDataTangents spine)))
        , ("profile", encProfile prof)
        , ("opts", MpMap
            [ ("sweep_cap", MpBool (sweepCap opts))
            , ("closed_spine", encMaybe MpBool (sweepClosed opts))
            , ("closure_eps", MpFloat (sweepClosureEps opts))
            ])
        ]
      parse kvs = do
        h <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef h) (0.0, 0.0, 0.0))
  in rpcDraw req parse

intersectSurfacesWith :: SsiSpec -> ImplicitEq -> ImplicitEq -> Draw [Curve3DData]
intersectSurfacesWith opts (ImplicitEq eq1) (ImplicitEq eq2) =
  let (bmin, bmax) = ssiBbox opts
      req = MpMap
        [ ("op", MpStr "IntersectSurfaces")
        , ("eq1", MpStr eq1)
        , ("eq2", MpStr eq2)
        , ("bbox_min", encVec3 bmin)
        , ("bbox_max", encVec3 bmax)
        , ("grid_res", MpInt (ssiGridRes opts))
        , ("timeout_ms", encMaybe (MpUInt . fromIntegral . max 100) (ssiTimeoutMs opts))
        , ("max_newton_iters", MpUInt (fromIntegral (max 1 (ssiMaxNewtonIters opts))))
        , ("tol", MpFloat (ssiTol opts))
        , ("max_trace_steps", MpUInt (fromIntegral (max 16 (ssiMaxTraceSteps opts))))
        ]
      parse kvs = fmap (map curve3dFromPts) (decodeBranches kvs)
  in rpcDraw req parse

boolOp :: BoolOp -> Geometry3D -> Geometry3D -> Draw Geometry3D
boolOp = boolOpWith defaultBool

boolOpWith :: BoolSpec -> BoolOp -> Geometry3D -> Geometry3D -> Draw Geometry3D
boolOpWith spec op aRaw bRaw = do
  a <- bakeTranslate aRaw
  b <- bakeTranslate bRaw
  let req = MpMap
        [ ("op", MpStr "BoolOp")
        , ("bool_op", encBoolOp op)
        , ("a", encGeomInput a)
        , ("b", encGeomInput b)
        , ("solver", encSolver (boolSolver spec))
        , ("crease_angle_deg", MpFloat (boolCreaseAngleDeg spec))
        ]
      parse kvs = do
        h <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef h) (0.0, 0.0, 0.0))
  rpcDraw req parse

boolUnion, boolIntersect, boolDiff :: Geometry3D -> Geometry3D -> Draw Geometry3D
boolUnion     = boolOp BoolUnion
boolIntersect = boolOp BoolIntersect
boolDiff      = boolOp BoolDifference

projectMeshOntoPlane :: Plane3D -> Geometry3D -> Draw Geometry3D
projectMeshOntoPlane (a, b, c, d) targetRaw = do
  target <- bakeTranslate targetRaw
  let req = MpMap
        [ ("op", MpStr "ProjectMesh")
        , ("target", encGeomInput target)
        , ("plane", MpArr [MpFloat a, MpFloat b, MpFloat c, MpFloat d])
        , ("dir", MpNil)
        ]
      parse kvs = do
        h <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef h) (0.0, 0.0, 0.0))
  rpcDraw req parse

projectMeshAlong :: Plane3D -> Vec3 -> Geometry3D -> Draw Geometry3D
projectMeshAlong (a, b, c, d) dir targetRaw = do
  target <- bakeTranslate targetRaw
  let req = MpMap
        [ ("op", MpStr "ProjectMesh")
        , ("target", encGeomInput target)
        , ("plane", MpArr [MpFloat a, MpFloat b, MpFloat c, MpFloat d])
        , ("dir", encVec3 dir)
        ]
      parse kvs = do
        h <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef h) (0.0, 0.0, 0.0))
  rpcDraw req parse

texLayout :: String -> Draw FormulaLayout2D
texLayout = formulaLayout "LaTeX"

typstLayout :: String -> Draw FormulaLayout2D
typstLayout = formulaLayout "Typst"

formulaLayout :: String -> String -> Draw FormulaLayout2D
formulaLayout backend src =
  let req = MpMap
        [ ("op", MpStr "FormulaLayout")
        , ("backend", MpStr backend)
        , ("source", MpStr src)
        ]
      parse kvs = do
        w  <- lookupKey "width_pt" kvs >>= expectDouble
        h  <- lookupKey "height_pt" kvs >>= expectDouble
        ps <- decodePaths2D kvs
        Right (FormulaLayout2D w h ps)
  in rpcDraw req parse

intersectSurfaces :: ImplicitEq -> ImplicitEq -> Draw [Curve3DData]
intersectSurfaces = intersectSurfacesWith defaultSsi



bakeTranslate :: Geometry3D -> Draw Geometry3D
bakeTranslate g =
  let (tx, ty, tz) = geomTranslate g
  in if tx == 0.0 && ty == 0.0 && tz == 0.0
     then pure g
     else transformMesh (translateToMat4Cols (tx, ty, tz)) g { geomTranslate = (0.0, 0.0, 0.0) }



registerParamGrid
  :: (Double, Double)
  -> (Double, Double)
  -> (Int, Int)
  -> (Bool, Bool)
  -> [Pt3]
  -> [Vec3]
  -> Draw Geometry3D
registerParamGrid (u0, u1) (v0, v1) (uc, vc) (up, vp) pts nrms =
  let req = MpMap
        [ ("op", MpStr "RegisterParamSurface")
        , ("u_count", MpUInt (fromIntegral uc))
        , ("v_count", MpUInt (fromIntegral vc))
        , ("u_range", MpArr [MpFloat u0, MpFloat u1])
        , ("v_range", MpArr [MpFloat v0, MpFloat v1])
        , ("points", MpArr (map encVec3 pts))
        , ("normals", MpArr (map encVec3 nrms))
        , ("u_periodic", MpBool up)
        , ("v_periodic", MpBool vp)
        ]
      parse kvs = do
        h <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef h) (0.0, 0.0, 0.0))
  in rpcDraw req parse

-- Analytic AD parametric surface S(u, v) -> (x, y, z) with exact normals and ParametricHost.
paramSurface
  :: (Dual -> Dual -> (Dual, Dual, Dual))
  -> (Double, Double)
  -> (Double, Double)
  -> (Int, Int)
  -> (Bool, Bool)
  -> Draw Geometry3D
paramSurface fn (u0, u1) (v0, v1) (uSegs, vSegs) periodic =
  let uc = max 2 (uSegs + 1)
      vc = max 2 (vSegs + 1)
      samples =
        [ let tv = fromIntegral iv / fromIntegral (vc - 1)
              tu = fromIntegral iu / fromIntegral (uc - 1)
              u = u0 + tu * (u1 - u0)
              v = v0 + tv * (v1 - v0)
          in evalSurfaceWithNormal fn u v
        | iv <- [0 .. vc - 1]
        , iu <- [0 .. uc - 1]
        ]
  in registerParamGrid (u0, u1) (v0, v1) (uc, vc) periodic (map fst samples) (map snd samples)

-- Numerical parametric surface S(u, v) -> Pt3 using central differences for normals.
paramSurfaceNum
  :: (Double -> Double -> Pt3)
  -> (Double, Double)
  -> (Double, Double)
  -> (Int, Int)
  -> (Bool, Bool)
  -> Draw Geometry3D
paramSurfaceNum fn (u0, u1) (v0, v1) (uSegs, vSegs) periodic =
  let uc = max 2 (uSegs + 1)
      vc = max 2 (vSegs + 1)
      offset a b wrap t sign =
        let lo = min a b
            hi = max a b
            width = hi - lo
            next = t + sign * min Tol.surfaceStep (width / 4)
        in if wrap && next > hi then lo + (next - hi)
           else if wrap && next < lo then hi - (lo - next)
           else max lo (min hi next)
      du = offset u0 u1 (fst periodic)
      dv = offset v0 v1 (snd periodic)
      evalAt u v =
        let p = fn u v
            (px1, py1, pz1) = fn (du u 1) v
            (px0, py0, pz0) = fn (du u (-1)) v
            (qx1, qy1, qz1) = fn u (dv v 1)
            (qx0, qy0, qz0) = fn u (dv v (-1))
            (ux, uy, uz) = (px1 - px0, py1 - py0, pz1 - pz0)
            (vx, vy, vz) = (qx1 - qx0, qy1 - qy0, qz1 - qz0)
        in (p, (uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx))
      samples =
        [ let tv = fromIntegral iv / fromIntegral (vc - 1)
              tu = fromIntegral iu / fromIntegral (uc - 1)
          in evalAt (u0 + tu * (u1 - u0)) (v0 + tv * (v1 - v0))
        | iv <- [0 .. vc - 1]
        , iu <- [0 .. uc - 1]
        ]
  in registerParamGrid (u0, u1) (v0, v1) (uc, vc) periodic (map fst samples) (map snd samples)

-- Applies a column-major 4x4 affine transform matrix to a Geometry3D in the Rust backend.
transformMesh :: [Double] -> Geometry3D -> Draw Geometry3D
transformMesh mat16 gRaw = do
  g <- bakeTranslate gRaw
  let req = MpMap
        [ ("op", MpStr "TransformMesh")
        , ("target", encGeomInput g)
        , ("matrix", MpArr (map MpFloat mat16))
        ]
      parse kvs = do
        h <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef h) (0.0, 0.0, 0.0))
  rpcDraw req parse

rotateQuat :: Quat -> Geometry3D -> Draw Geometry3D
rotateQuat q = transformMesh (quatToMat4Cols q)

rotateAxis :: Vec3 -> Double -> Geometry3D -> Draw Geometry3D
rotateAxis axis rad = rotateQuat (quatAxisAngle axis rad)

rotateX :: Double -> Geometry3D -> Draw Geometry3D
rotateX = rotateAxis (1.0, 0.0, 0.0)

rotateY :: Double -> Geometry3D -> Draw Geometry3D
rotateY = rotateAxis (0.0, 1.0, 0.0)

rotateZ :: Double -> Geometry3D -> Draw Geometry3D
rotateZ = rotateAxis (0.0, 0.0, 1.0)

rotateFromTo :: Vec3 -> Vec3 -> Geometry3D -> Draw Geometry3D
rotateFromTo a b = rotateQuat (quatFromTo a b)

scale3d :: Vec3 -> Geometry3D -> Draw Geometry3D
scale3d s = transformMesh (scaleToMat4Cols s)


importAssetKind :: FilePath -> MpVal -> Draw Asset2D
importAssetKind path kindVal = Draw $ \conn -> do
  absPath <- makeAbsolute path
  let req = MpMap
        [ ("op", MpStr "ImportAsset")
        , ("path", MpStr absPath)
        , ("kind", kindVal)
        ]
  unDraw (rpcDraw req parseAssetInfo) conn

input :: FilePath -> Draw Asset2D
input path = importAssetKind path (MpMap [("kind", MpStr "Auto")])

inputSvg :: FilePath -> Draw Asset2D
inputSvg path = importAssetKind path (MpMap [("kind", MpStr "Svg")])

inputImage :: FilePath -> Draw Asset2D
inputImage path = importAssetKind path (MpMap [("kind", MpStr "Image")])

inputPdfPage :: FilePath -> Int -> Draw Asset2D
inputPdfPage path pageNum =
  importAssetKind path (MpMap [("kind", MpStr "PdfPage"), ("page", MpUInt (fromIntegral pageNum))])

inputPdfDoc :: FilePath -> Draw PdfDoc
inputPdfDoc path = Draw $ \conn -> do
  absPath <- makeAbsolute path
  let req = MpMap
        [ ("op", MpStr "ImportPdfDoc")
        , ("path", MpStr absPath)
        ]
      parse kvs = do
        h <- lookupKey "handle" kvs >>= expectUInt
        n <- lookupKey "page_count" kvs >>= expectUInt
        Right (PdfDoc h (fromIntegral n))
  unDraw (rpcDraw req parse) conn

pdfPage :: Int -> PdfDoc -> Draw Asset2D
pdfPage pageNum doc =
  let req = MpMap
        [ ("op", MpStr "ExtractPdfPage")
        , ("doc", MpUInt (pdfDocHandle doc))
        , ("page", MpUInt (fromIntegral pageNum))
        ]
  in rpcDraw req parseAssetInfo

textLayout :: String -> Double -> Draw Asset2D
textLayout = textLayoutWith defaultTextLayout

textLayoutWith :: TextLayoutSpec -> String -> Double -> Draw Asset2D
textLayoutWith (TextLayoutSpec opts mFontPath) txt sizePt = Draw $ \conn -> do
  mpFont <- case mFontPath of
    Nothing -> pure MpNil
    Just fp -> fmap MpStr (makeAbsolute fp)
  let req = MpMap
        [ ("op", MpStr "TextLayout")
        , ("text", MpStr txt)
        , ("font_size_pt", MpFloat sizePt)
        , ("font_path", mpFont)
        , ("color", encColor (rgb 0.08 0.10 0.14))
        , ("flatten_opts", encFlattenSpec opts)
        ]
  unDraw (rpcDraw req parseAssetInfo) conn

texAsset :: String -> Draw Asset2D
texAsset = formulaAsset "LaTeX"

typstAsset :: String -> Draw Asset2D
typstAsset = formulaAsset "Typst"

formulaAsset :: String -> String -> Draw Asset2D
formulaAsset backend src =
  let req = MpMap
        [ ("op", MpStr "FormulaAsset")
        , ("backend", MpStr backend)
        , ("source", MpStr src)
        ]
  in rpcDraw req parseAssetInfo


intersectCurveSurface :: Curve3DData -> Geometry3D -> Draw [Pt3]
intersectCurveSurface c gRaw = do
  g <- bakeTranslate gRaw
  let req = MpMap
        [ ("op", MpStr "IntersectCurveSurface")
        , ("curve", MpArr (map encVec3 (curveDataPts c)))
        , ("target", encGeomInput g)
        ]
      parse kvs = lookupKey "points" kvs >>= decodePointList
  rpcDraw req parse


path2d :: [Path2DItem] -> Draw Asset2D
path2d items =
  let req = MpMap
        [ ("op", MpStr "BuildPath2D")
        , ("items", MpArr (map encPath2DItem items))
        ]
  in rpcDraw req parseAssetInfo

svgPath :: String -> Maybe Color -> Maybe StrokeStyle -> Draw Asset2D
svgPath = svgPathWith defaultAssetFlatten

svgPathWith :: AssetFlattenSpec -> String -> Maybe Color -> Maybe StrokeStyle -> Draw Asset2D
svgPathWith opts dStr mFill mStroke =
  let req = MpMap
        [ ("op", MpStr "ParseSvgPath")
        , ("d", MpStr dStr)
        , ("fill", maybe MpNil encColor mFill)
        , ("stroke", maybe MpNil encStroke mStroke)
        , ("flatten_opts", encFlattenSpec opts)
        ]
  in rpcDraw req parseAssetInfo


invalidSegments :: Draw a
invalidSegments = Draw $ \_ -> pure (Left (DrawError "INVALID_SEGMENTS" "Invalid subdivision count"))

cone :: ConeSpec -> Draw Geometry3D
cone (ConeSpec center rb rt h uSegs vSegs capped apexEps)
  | uSegs < 3 || vSegs < 1 = invalidSegments
  | otherwise =
  let req = MpMap
        [ ("op", MpStr "RegisterCone")
        , ("center", encVec3 center)
        , ("r_bottom", MpFloat rb)
        , ("r_top", MpFloat rt)
        , ("height", MpFloat h)
        , ("u_segs", MpUInt (fromIntegral uSegs))
        , ("v_segs", MpUInt (fromIntegral vSegs))
        , ("capped", MpBool capped)
        , ("apex_eps_ratio", MpFloat apexEps)
        ]
      parse kvs = do
        hid <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef hid) (0.0, 0.0, 0.0))
  in rpcDraw req parse

loft :: LoftSpec -> [[Pt3]] -> Draw Geometry3D
loft (LoftSpec uSegs vSubdivs closedU smoothV) sections
  | uSegs < (if closedU then 3 else 1) || vSubdivs < 1 = invalidSegments
  | otherwise =
  let req = MpMap
        [ ("op", MpStr "RegisterLoft")
        , ("sections", MpArr (map (MpArr . map encVec3) sections))
        , ("u_segs", MpUInt (fromIntegral uSegs))
        , ("v_subdivs", MpUInt (fromIntegral vSubdivs))
        , ("closed_u", MpBool closedU)
        , ("smooth_v", MpBool smoothV)
        ]
      parse kvs = do
        hid <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef hid) (0.0, 0.0, 0.0))
  in rpcDraw req parse

polyhedron :: [Pt3] -> [[Int]] -> Draw Geometry3D
polyhedron verts faces =
  let req = MpMap
        [ ("op", MpStr "RegisterPolyhedron")
        , ("vertices", MpArr (map encVec3 verts))
        , ("faces", MpArr (map (MpArr . map (MpUInt . fromIntegral)) faces))
        ]
      parse kvs = do
        hid <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef hid) (0.0, 0.0, 0.0))
  in rpcDraw req parse

revolve :: [(Double, Double)] -> (Double, Double) -> Int -> Draw Geometry3D
revolve = revolveWith defaultRevolve

revolveWith :: RevolveSpec -> [(Double, Double)] -> (Double, Double) -> Int -> Draw Geometry3D
revolveWith opts profRz (a0, a1) uSegs =
  let req = MpMap
        [ ("op", MpStr "RegisterRevolve")
        , ("profile_rz", MpArr [MpArr [MpFloat r, MpFloat z] | (r, z) <- profRz])
        , ("angle_range", MpArr [MpFloat a0, MpFloat a1])
        , ("u_segs", MpUInt (fromIntegral uSegs))
        , ("opts", MpMap
            [ ("clamp_full_turn", MpBool (revolveClampFull opts))
            , ("closed_v", MpBool (revolveClosedV opts))
            ])
        ]
      parse kvs = do
        hid <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef hid) (0.0, 0.0, 0.0))
  in rpcDraw req parse

polygonWithHoles :: ProfileRegion -> Draw Geometry3D
polygonWithHoles = registerRegion Nothing

extrude :: ExtrudeSpec -> ProfileRegion -> Draw Geometry3D
extrude spec
  | extrudeVSegs spec < 1 = const invalidSegments
  | otherwise = registerRegion (Just spec)

extrudeAsset :: ExtrudeSpec -> Double -> Asset2D -> Draw Geometry3D
extrudeAsset spec h asset
  | extrudeVSegs spec < 1 = invalidSegments
  | otherwise = rpcDraw request parse
  where
    request = MpMap
      [ ("op", MpStr "ExtrudeAsset"), ("asset", MpUInt (assetHandle asset))
      , ("height_world", MpFloat h), ("extrusion", encExtrude spec) ]
    parse kvs = do
      hid <- lookupKey "handle" kvs >>= expectUInt
      Right (Geometry3D (GeomHandleRef hid) (0,0,0))

encExtrude :: ExtrudeSpec -> MpVal
encExtrude (ExtrudeSpec h n cap) = MpMap
  [("height", MpFloat h), ("v_segs", MpInt n), ("capped", MpBool cap)]

registerRegion :: Maybe ExtrudeSpec -> ProfileRegion -> Draw Geometry3D
registerRegion solid (ProfileRegion outer holes) =
  let ring = MpArr . map (\(x,y) -> MpArr [MpFloat x, MpFloat y])
      req = MpMap
        [ ("op", MpStr "RegisterRegion")
        , ("outer", ring outer)
        , ("holes", MpArr (map ring holes))
        , ("extrusion", encMaybe encExtrude solid)
        ]
      parse kvs = do
        hid <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef hid) (0.0, 0.0, 0.0))
  in rpcDraw req parse

instancedMesh :: Geometry3D -> [([Double], Maybe (Double, Double, Double))] -> Draw Geometry3D
instancedMesh protoRaw insts = do
  proto <- bakeTranslate protoRaw
  let encInst (mat16, mRgb) =
        MpArr
          [ MpArr (map MpFloat mat16)
          , case mRgb of
              Nothing -> MpNil
              Just (r, g, b) -> MpArr [MpFloat r, MpFloat g, MpFloat b]
          ]
      req = MpMap
        [ ("op", MpStr "BuildInstancedMesh")
        , ("target", encGeomInput proto)
        , ("instances", MpArr (map encInst insts))
        ]
      parse kvs = do
        hid <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef hid) (0.0, 0.0, 0.0))
  rpcDraw req parse

applyScalarColormap :: ScalarSpec -> [Double] -> Geometry3D -> Draw Geometry3D
applyScalarColormap (ScalarSpec pal range) scalars gRaw = do
  let mRange = case range of
        AutoRange -> Nothing
        FixedRange lo hi -> Just (lo, hi)
  g <- bakeTranslate gRaw
  let encRange (lo, hi) = MpArr [MpFloat lo, MpFloat hi]
      req = MpMap
        [ ("op", MpStr "ApplyScalarColormap")
        , ("target", encGeomInput g)
        , ("scalars", MpArr (map MpFloat scalars))
        , ("palette", encColormap pal)
        , ("range", encMaybe encRange mRange)
        ]
      parse kvs = do
        hid <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef hid) (0.0, 0.0, 0.0))
  rpcDraw req parse

setVertexColors :: Geometry3D -> [(Double, Double, Double)] -> Draw Geometry3D
setVertexColors gRaw cols = do
  g <- bakeTranslate gRaw
  let req = MpMap
        [ ("op", MpStr "SetVertexColors")
        , ("target", encGeomInput g)
        , ("colors", MpArr [MpArr [MpFloat r, MpFloat gC, MpFloat b] | (r, gC, b) <- cols])
        ]
      parse kvs = do
        hid <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef hid) (0.0, 0.0, 0.0))
  rpcDraw req parse

paramSurfaceWithScalar
  :: ScalarSpec
  -> (Dual -> Dual -> (Dual, Dual, Dual))
  -> (Double -> Double -> Double)
  -> (Double, Double)
  -> (Double, Double)
  -> (Int, Int)
  -> (Bool, Bool)
  -> Draw Geometry3D
paramSurfaceWithScalar spec surfFn scalarFn (u0, u1) (v0, v1) (uSegs, vSegs) periodic = do
  mesh <- paramSurface surfFn (u0, u1) (v0, v1) (uSegs, vSegs) periodic
  let us = max 1 uSegs
      vs = max 1 vSegs
      uVals = [u0 + (u1 - u0) * fromIntegral i / fromIntegral us | i <- [0 .. us]]
      vVals = [v0 + (v1 - v0) * fromIntegral j / fromIntegral vs | j <- [0 .. vs]]
      scalars = [scalarFn u v | v <- vVals, u <- uVals]
  applyScalarColormap spec scalars mesh

boundingBox :: Geometry3D -> Draw (Pt3, Pt3)
boundingBox gRaw = do
  g <- bakeTranslate gRaw
  let req = MpMap
        [ ("op", MpStr "BoundingBox")
        , ("target", encGeomInput g)
        ]
      decodeV3 (MpArr [a, b, c]) = do
        x <- expectDouble a
        y <- expectDouble b
        z <- expectDouble c
        Right (x, y, z)
      decodeV3 _ = Left "expected 3-element point array"
      parse kvs = do
        mn <- lookupKey "min" kvs >>= decodeV3
        mx <- lookupKey "max" kvs >>= decodeV3
        Right (mn, mx)
  rpcDraw req parse

projectPoint :: CameraSpec -> Viewport -> Pt3 -> Draw (Maybe Pt2)
projectPoint cam (Viewport vw vh) pt =
  let req = MpMap
        [ ("op", MpStr "ProjectPoint")
        , ("camera", encCamSpec cam)
        , ("viewport_pt", MpArr [MpFloat vw, MpFloat vh])
        , ("point", encVec3 pt)
        ]
      parse kvs = case lookupKey "point" kvs of
        Right MpNil -> Right Nothing
        Right (MpArr [a, b]) -> do
          x <- expectDouble a
          y <- expectDouble b
          Right (Just (x, y))
        _ -> Right Nothing
  in rpcDraw req parse


importMesh3d :: FilePath -> MeshImportSpec -> Draw Geometry3D
importMesh3d fp opts =
  let req = MpMap
        [ ("op", MpStr "ImportMesh3D")
        , ("path", MpStr fp)
        , ("opts", MpMap
            [ ("crease_angle_deg", MpFloat (importCreaseAngleDeg opts))
            , ("recompute_normals", MpBool (importRecomputeNormals opts))
            , ("normalize_unit", MpBool (importNormalizeUnit opts))
            ])
        ]
      parse kvs = do
        hid <- lookupKey "handle" kvs >>= expectUInt
        Right (Geometry3D (GeomHandleRef hid) (0.0, 0.0, 0.0))
  in rpcDraw req parse

importObj :: FilePath -> Draw Geometry3D
importObj fp = importMesh3d fp defaultMeshImport

importStl :: FilePath -> Draw Geometry3D
importStl fp = importMesh3d fp defaultMeshImport

-- | Evaluates a built-in perceptual colormap at t in [0, 1] on the Haskell side.
