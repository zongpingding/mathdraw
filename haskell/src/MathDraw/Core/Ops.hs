module MathDraw.Core.Ops
  ( meshCylinder
  , meshSphere
  , meshCone
  , meshParamSurface
  , meshPolyhedron
  , meshRevolve
  , meshLoft
  , meshRegion
  , meshExtrude
  , meshSweep
  , regionFromPath
  , regionFromAsset
  , regionFromField
  , regionBool
  , regionComponents
  , regionSign
  , regionSignedDistance
  , meshImport
  , meshTransform
  , meshInstanced
  , meshSetVertexColors
  , meshUpdateVertices
  , meshFromField3D
  , meshFromImplicit
  , meshSignedDistance3D
  , meshSignedField3D
  , meshSplit
  , meshBool
  , meshProject
  , intersectSurfaces
  , intersectCurveSurface
  , meshBounds
  , projectPoint
  , assetImport
  , pdfDocOpen
  , pdfDocPage
  , assetFormula
  , assetPath
  , assetSvgPath
  , assetPixels
  , wrapOnto
  ) where

import Data.Bits (shiftL, (.|.))
import qualified Data.ByteString as BS
import qualified Data.ByteString.Builder as BSB
import qualified Data.ByteString.Lazy as BL
import Data.Word (Word64)
import GHC.Float (castWord64ToDouble)
import System.Directory (makeAbsolute)
import MathDraw.Core.Encode
import MathDraw.Core.Layout (Viewport (..))
import MathDraw.Core.Session (rpcDraw)
import MathDraw.Core.Types
import MathDraw.Core.Wire (decodeBranches, decodePoint2, decodePoint3, decodePointList, decodeSingularities, decodeSsiBackend, decodeSsiCompleteness, expectArr)
import MathDraw.Wire.MsgPack (MpVal (..), expectDouble, expectMap, expectUInt, lookupKey)

parseMeshHandle :: [(String, MpVal)] -> Either String Mesh3D
parseMeshHandle kvs = fmap Mesh3D (lookupKey "handle" kvs >>= expectUInt)

invalidSegments :: Draw a
invalidSegments = drawError (DrawError "INVALID_SEGMENTS" "Invalid subdivision count")

invalidTransform :: Draw a
invalidTransform = drawError (DrawError "INVALID_TRANSFORM" "expected 16-element column-major Mat4")

meshCylinder :: CylinderSpec -> Draw Mesh3D
meshCylinder c
  | cylUSegs c < 3 || cylVSegs c < 1 = invalidSegments
  | otherwise =
      let cylMap = MpMap
            [ ("center", encVec3 (cylCenter c))
            , ("radius", MpFloat (cylRadius c))
            , ("z_min", MpFloat (cylZMin c))
            , ("z_max", MpFloat (cylZMax c))
            , ("u_segs", MpInt (cylUSegs c))
            , ("v_segs", MpInt (cylVSegs c))
            , ("capped", MpBool (cylCapped c))
            ]
          req = MpMap [("op", MpStr "RegisterPrimitive"), ("spec", MpMap [("Cylinder", cylMap)])]
      in rpcDraw req parseMeshHandle

meshSphere :: SphereSpec -> Draw Mesh3D
meshSphere s
  | sphUSegs s < 3 || sphVSegs s < 2 = invalidSegments
  | otherwise =
      let sphMap = MpMap
            [ ("center", encVec3 (sphCenter s))
            , ("radius", MpFloat (sphRadius s))
            , ("u_segs", MpInt (sphUSegs s))
            , ("v_segs", MpInt (sphVSegs s))
            ]
          req = MpMap [("op", MpStr "RegisterPrimitive"), ("spec", MpMap [("Sphere", sphMap)])]
      in rpcDraw req parseMeshHandle

meshCone :: ConeSpec -> Draw Mesh3D
meshCone (ConeSpec center rb rt h uSegs vSegs capped apexEps)
  | uSegs < 3 || vSegs < 1 = invalidSegments
  | otherwise =
      let coneMap = MpMap
            [ ("center", encVec3 center)
            , ("r_bottom", MpFloat rb)
            , ("r_top", MpFloat rt)
            , ("height", MpFloat h)
            , ("u_segs", MpUInt (fromIntegral uSegs))
            , ("v_segs", MpUInt (fromIntegral vSegs))
            , ("capped", MpBool capped)
            , ("apex_eps_ratio", MpFloat apexEps)
            ]
          req = MpMap [("op", MpStr "RegisterPrimitive"), ("spec", MpMap [("Cone", coneMap)])]
      in rpcDraw req parseMeshHandle

meshParamSurface :: ParamGridSpec -> Draw Mesh3D
meshParamSurface g
  | paramUCount g < 2 || paramVCount g < 2 = invalidSegments
  | otherwise =
      let (u0, u1) = paramURange g
          (v0, v1) = paramVRange g
          req = MpMap
            [ ("op", MpStr "RegisterParamSurface")
            , ("u_count", MpUInt (fromIntegral (paramUCount g)))
            , ("v_count", MpUInt (fromIntegral (paramVCount g)))
            , ("u_range", MpArr [MpFloat u0, MpFloat u1])
            , ("v_range", MpArr [MpFloat v0, MpFloat v1])
            , ("points", MpArr (map encVec3 (paramPoints g)))
            , ("normals", MpArr (map encVec3 (paramNormals g)))
            , ("u_periodic", MpBool (paramUPeriodic g))
            , ("v_periodic", MpBool (paramVPeriodic g))
            ]
      in rpcDraw req parseMeshHandle

meshPolyhedron :: [Pt3] -> [[Int]] -> Draw Mesh3D
meshPolyhedron verts faces =
  let req = MpMap
        [ ("op", MpStr "RegisterPolyhedron")
        , ("vertices", MpArr (map encVec3 verts))
        , ("faces", MpArr (map (MpArr . map (MpUInt . fromIntegral)) faces))
        ]
  in rpcDraw req parseMeshHandle

meshRevolve :: RevolveSpec -> [(Double, Double)] -> (Double, Double) -> Int -> Draw Mesh3D
meshRevolve opts profRz (a0, a1) uSegs
  | uSegs < 3 = invalidSegments
  | otherwise =
      let req = MpMap
            [ ("op", MpStr "RegisterRevolve")
            , ("profile_rz", MpArr [MpArr [MpFloat r, MpFloat z] | (r, z) <- profRz])
            , ("angle_range", MpArr [MpFloat a0, MpFloat a1])
            , ("u_segs", MpUInt (fromIntegral uSegs))
            , ("opts", MpMap
                [ ("clamp_full_turn", MpBool (revolveClampFull opts))
                , ("closed_v", MpBool (revolveClosedV opts))
                , ("cap_ends", MpBool (revolveCapEnds opts))
                ])
            ]
      in rpcDraw req parseMeshHandle

meshLoft :: LoftSpec -> [[Pt3]] -> Draw Mesh3D
meshLoft (LoftSpec uSegs vSubdivs closedU smoothV) sections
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
      in rpcDraw req parseMeshHandle

meshRegion :: Region2 -> Draw Mesh3D
meshRegion (Region2 h) =
  let req = MpMap
        [ ("op", MpStr "RegisterRegion")
        , ("region", MpUInt h)
        ]
  in rpcDraw req parseMeshHandle

meshExtrude :: ExtrudeSpec -> Region2 -> Draw Mesh3D
meshExtrude spec (Region2 h)
  | extrudeVSegs spec < 1 = invalidSegments
  | otherwise =
      let req = MpMap
            [ ("op", MpStr "RegisterExtrude")
            , ("region", MpUInt h)
            , ("extrusion", encExtrude spec)
            ]
      in rpcDraw req parseMeshHandle

meshSweep :: SweepSpec -> Profile2D -> Curve3D -> Draw Mesh3D
meshSweep opts prof spine =
  let req = MpMap
        [ ("op", MpStr "Sweep")
        , ("spine", MpArr (map encVec3 (curvePoints spine)))
        , ("tangents", MpArr (map encVec3 (curveTangents spine)))
        , ("profile", encProfile prof)
        , ("opts", MpMap
            [ ("sweep_cap", MpBool (sweepCap opts))
            , ("closed_spine", encMaybe MpBool (sweepClosed opts))
            , ("closure_eps", MpFloat (sweepClosureEps opts))
            ])
        ]
  in rpcDraw req parseMeshHandle

parseRegionHandle :: [(String, MpVal)] -> Either String Region2
parseRegionHandle kvs = fmap Region2 (lookupKey "handle" kvs >>= expectUInt)

regionFromPath :: FillRule -> AssetFlattenSpec -> [PathCmd] -> Draw Region2
regionFromPath rule flatten cmds =
  let req = MpMap
        [ ("op", MpStr "RegionFromPath")
        , ("fill_rule", encFillRule rule)
        , ("flatten", encFlattenSpec flatten)
        , ("cmds", MpArr (map encPathCmd cmds))
        ]
  in rpcDraw req parseRegionHandle

regionFromAsset :: Double -> Asset2D -> Draw Region2
regionFromAsset h asset =
  let req = MpMap
        [ ("op", MpStr "RegionFromAsset")
        , ("asset", MpUInt (assetHandle asset))
        , ("height_world", MpFloat h)
        ]
  in rpcDraw req parseRegionHandle

regionFromField :: Field2Spec -> Double -> BS.ByteString -> Draw Region2
regionFromField (Field2Spec cols rows (x0, y0) (x1, y1)) level valuesLe
  | cols < 2 || rows < 2 || x1 <= x0 || y1 <= y0
      || expected /= toInteger (BS.length valuesLe)
      || expected > 128 * 1024 * 1024 =
      drawError (DrawError "INVALID_FIELD" "Invalid field grid spec or byte buffer length")
  | otherwise =
      let req = MpMap
            [ ("op", MpStr "RegionFromField")
            , ("cols", MpUInt (fromIntegral cols))
            , ("rows", MpUInt (fromIntegral rows))
            , ("min", encPt2 (x0, y0))
            , ("max", encPt2 (x1, y1))
            , ("level", MpFloat level)
            , ("values_le", MpBin valuesLe)
            ]
      in rpcDraw req parseRegionHandle
  where expected = toInteger cols * toInteger rows * 8

regionBool :: RegionOp -> Region2 -> Region2 -> Draw Region2
regionBool op (Region2 ha) (Region2 hb) =
  let req = MpMap
        [ ("op", MpStr "RegionBool")
        , ("region_op", encRegionOp op)
        , ("a", MpUInt ha)
        , ("b", MpUInt hb)
        ]
  in rpcDraw req parseRegionHandle

decodeProfileRegion :: MpVal -> Either String ProfileRegion
decodeProfileRegion val = do
  kvs <- expectMap val
  rawOuter <- lookupKey "outer" kvs >>= expectArr
  outer <- mapM decodePoint2 rawOuter
  rawHoles <- lookupKey "holes" kvs >>= expectArr
  holes <- mapM (\hv -> expectArr hv >>= mapM decodePoint2) rawHoles
  Right (ProfileRegion outer holes)

regionComponents :: Region2 -> Draw [ProfileRegion]
regionComponents (Region2 h) =
  let req = MpMap [("op", MpStr "RegionComponents"), ("region", MpUInt h)]
      parse kvs = lookupKey "components" kvs >>= expectArr >>= mapM decodeProfileRegion
  in rpcDraw req parse

decodePointClassCode :: Integral a => a -> Either String PointClass
decodePointClassCode 0 = Right PtOutside
decodePointClassCode 1 = Right PtBoundary
decodePointClassCode 2 = Right PtInside
decodePointClassCode _ = Left "invalid PointClass tag"

regionSign :: Region2 -> [Pt2] -> Draw [PointClass]
regionSign (Region2 h) pts =
  let req = MpMap
        [ ("op", MpStr "RegionSign")
        , ("region", MpUInt h)
        , ("points", MpArr (map encPt2 pts))
        ]
      parse kvs = do
        raw <- lookupKey "classes" kvs
        case raw of
          MpBin bs -> mapM decodePointClassCode (BS.unpack bs)
          MpArr xs -> mapM (\v -> expectUInt v >>= decodePointClassCode) xs
          _        -> Left "expected classes array or binary"
  in rpcDraw req parse

decodeDoublesLE :: BS.ByteString -> Either String [Double]
decodeDoublesLE bs
  | BS.length bs `mod` 8 /= 0 = Left "distances_le byte length is not a multiple of 8"
  | otherwise = Right (go 0)
  where
    len = BS.length bs
    go i
      | i >= len = []
      | otherwise =
          let b k = fromIntegral (BS.index bs (i + k)) :: Word64
              w = b 0
                .|. (b 1 `shiftL` 8)
                .|. (b 2 `shiftL` 16)
                .|. (b 3 `shiftL` 24)
                .|. (b 4 `shiftL` 32)
                .|. (b 5 `shiftL` 40)
                .|. (b 6 `shiftL` 48)
                .|. (b 7 `shiftL` 56)
          in castWord64ToDouble w : go (i + 8)

regionSignedDistance :: Region2 -> [Pt2] -> Draw [Double]
regionSignedDistance (Region2 h) pts =
  let req = MpMap
        [ ("op", MpStr "RegionSignedDistance")
        , ("region", MpUInt h)
        , ("points", MpArr (map encPt2 pts))
        ]
      parse kvs = do
        raw <- lookupKey "distances_le" kvs
        case raw of
          MpBin bs -> decodeDoublesLE bs
          MpArr xs -> mapM expectDouble xs
          _        -> Left "expected distances_le binary or array"
  in rpcDraw req parse

meshImport :: MeshImportSpec -> FilePath -> Draw Mesh3D
meshImport opts fp = Draw $ \conn -> do
  absPath <- makeAbsolute fp
  let req = MpMap
        [ ("op", MpStr "ImportMesh3D")
        , ("path", MpStr absPath)
        , ("opts", MpMap
            [ ("crease_angle_deg", MpFloat (importCreaseAngleDeg opts))
            , ("recompute_normals", MpBool (importRecomputeNormals opts))
            , ("normalize_unit", MpBool (importNormalizeUnit opts))
            ])
        ]
  unDraw (rpcDraw req parseMeshHandle) conn

meshTransform :: Mat4 -> Mesh3D -> Draw Mesh3D
meshTransform mat16 target
  | length mat16 /= 16 = invalidTransform
  | otherwise =
      let req = MpMap
            [ ("op", MpStr "TransformMesh")
            , ("target", encMeshHandle target)
            , ("matrix", MpArr (map MpFloat mat16))
            ]
      in rpcDraw req parseMeshHandle

meshInstanced :: Mesh3D -> [(Mat4, Maybe (Double, Double, Double))] -> Draw Mesh3D
meshInstanced proto insts
  | any (\(m, _) -> length m /= 16) insts = invalidTransform
  | otherwise =
      let encInst (mat16, mRgb) =
            MpArr
              [ MpArr (map MpFloat mat16)
              , case mRgb of
                  Nothing        -> MpNil
                  Just (r, g, b) -> MpArr [MpFloat r, MpFloat g, MpFloat b]
              ]
          req = MpMap
            [ ("op", MpStr "BuildInstancedMesh")
            , ("target", encMeshHandle proto)
            , ("instances", MpArr (map encInst insts))
            ]
      in rpcDraw req parseMeshHandle

meshSetVertexColors :: [(Double, Double, Double)] -> Mesh3D -> Draw Mesh3D
meshSetVertexColors cols target =
  let req = MpMap
        [ ("op", MpStr "SetVertexColors")
        , ("target", encMeshHandle target)
        , ("colors", MpArr [MpArr [MpFloat r, MpFloat g, MpFloat b] | (r, g, b) <- cols])
        ]
  in rpcDraw req parseMeshHandle

meshUpdateVertices :: [Pt3] -> Maybe [(Double, Double, Double)] -> Mesh3D -> Draw Mesh3D
meshUpdateVertices pts mCols target =
  let colsVal = case mCols of
        Nothing   -> MpNil
        Just cols -> MpArr [MpArr [MpFloat r, MpFloat g, MpFloat b] | (r, g, b) <- cols]
      req = MpMap
        [ ("op", MpStr "UpdateMeshVertices")
        , ("target", encMeshHandle target)
        , ("positions", MpArr [encVec3 p | p <- pts])
        , ("vertex_colors", colsVal)
        ]
  in rpcDraw req parseMeshHandle

maxField3Samples :: Integer
maxField3Samples = 16777216

validateField3 :: Field3Spec -> Double -> Either DrawError Integer
validateField3 (Field3Spec nx ny nz (x0, y0, z0) (x1, y1, z1)) level
  | nx < 2 || ny < 2 || nz < 2
      || x1 <= x0 || y1 <= y0 || z1 <= z0
      || any (\x -> isNaN x || isInfinite x) [x0, y0, z0, x1, y1, z1, level] =
      Left (DrawError "INVALID_FIELD" "Invalid Field3Spec dimensions, bounds, or level")
  | count > maxField3Samples =
      Left (DrawError "FIELD_BUDGET_EXCEEDED"
            ("Field3Spec sample count " ++ show count ++ " exceeds limit 16777216 (128 MiB)"))
  | otherwise = Right count
  where
    count = toInteger nx * toInteger ny * toInteger nz

encField3Spec :: Field3Spec -> MpVal
encField3Spec (Field3Spec nx ny nz mn mx) = MpMap
  [ ("nx", MpUInt (fromIntegral nx))
  , ("ny", MpUInt (fromIntegral ny))
  , ("nz", MpUInt (fromIntegral nz))
  , ("min", encVec3 mn)
  , ("max", encVec3 mx)
  ]

encFieldBoundary :: FieldBoundaryMode -> MpVal
encFieldBoundary FieldOpen   = MpStr "Open"
encFieldBoundary FieldCapBox = MpStr "CapBox"

encSdfSignMode :: SdfSignMode -> MpVal
encSdfSignMode SdfWindingNumber = MpStr "WindingNumber"
encSdfSignMode SdfPseudonormal  = MpStr "Pseudonormal"

meshFromField3D :: Field3Spec -> Double -> FieldBoundaryMode -> BS.ByteString -> Draw Mesh3D
meshFromField3D spec level bmode valuesLe =
  case validateField3 spec level of
    Left err -> drawError err
    Right count
      | count * 8 /= toInteger (BS.length valuesLe) ->
          drawError (DrawError "INVALID_FIELD" "Field3D byte buffer length does not match nx*ny*nz*8")
      | otherwise ->
          let req = MpMap
                [ ("op", MpStr "MeshFromField3D")
                , ("spec", encField3Spec spec)
                , ("level", MpFloat level)
                , ("boundary", encFieldBoundary bmode)
                , ("values_le", MpBin valuesLe)
                ]
          in rpcDraw req parseMeshHandle

meshFromImplicit :: Field3Spec -> Double -> FieldBoundaryMode -> Int -> ImplicitEq -> Draw Mesh3D
meshFromImplicit spec level bmode projSteps (ImplicitEq eqStr) =
  case validateField3 spec level of
    Left err -> drawError err
    Right _ ->
      let clamped = max 0 (min 4 projSteps)
          req = MpMap
            [ ("op", MpStr "MeshFromImplicit")
            , ("eq", MpStr eqStr)
            , ("spec", encField3Spec spec)
            , ("level", MpFloat level)
            , ("boundary", encFieldBoundary bmode)
            , ("project_steps", MpUInt (fromIntegral clamped))
            ]
      in rpcDraw req parseMeshHandle

encodePoints3LE :: [Pt3] -> BS.ByteString
encodePoints3LE pts =
  BL.toStrict (BSB.toLazyByteString (mconcat [BSB.doubleLE x <> BSB.doubleLE y <> BSB.doubleLE z | (x, y, z) <- pts]))

chunkList :: Int -> [a] -> [[a]]
chunkList _ [] = []
chunkList n xs =
  let (h, t) = splitAt n xs
  in h : chunkList n t

meshSignedDistance3D :: SdfSignMode -> Mesh3D -> [Pt3] -> Draw [Double]
meshSignedDistance3D mode target pts =
  fmap concat (mapM queryBatch (chunkList 250000 pts))
  where
    queryBatch batch =
      let req = MpMap
            [ ("op", MpStr "MeshSignedDistance3D")
            , ("target", encMeshHandle target)
            , ("sign_mode", encSdfSignMode mode)
            , ("query", MpMap [("kind", MpStr "Points"), ("points_le", MpBin (encodePoints3LE batch))])
            ]
          parse kvs = do
            raw <- lookupKey "distances_le" kvs
            case raw of
              MpBin bs -> decodeDoublesLE bs
              MpArr xs -> mapM expectDouble xs
              _        -> Left "expected distances_le binary or array"
      in rpcDraw req parse

meshSignedField3D :: SdfSignMode -> Mesh3D -> Field3Spec -> Draw BS.ByteString
meshSignedField3D mode target spec =
  case validateField3 spec 0.0 of
    Left err -> drawError err
    Right _ ->
      let req = MpMap
            [ ("op", MpStr "MeshSignedDistance3D")
            , ("target", encMeshHandle target)
            , ("sign_mode", encSdfSignMode mode)
            , ("query", MpMap [("kind", MpStr "Grid"), ("spec", encField3Spec spec)])
            ]
          parse kvs = do
            raw <- lookupKey "distances_le" kvs
            case raw of
              MpBin bs -> Right bs
              _        -> Left "expected distances_le binary"
      in rpcDraw req parse

encCutter :: Cutter -> MpVal
encCutter (PlaneCutter (a, b, c, d) opts) = MpMap
  [ ("kind", MpStr "Plane")
  , ("plane", MpArr [MpFloat a, MpFloat b, MpFloat c, MpFloat d])
  , ("spec", MpMap
      [ ("cut_cap", MpBool (planeCutCap opts))
      , ("plane_eps", MpFloat (planeCutEps opts))
      ])
  ]
encCutter (MeshCutter cutterMesh) = MpMap
  [ ("kind", MpStr "Mesh")
  , ("cutter", encMeshHandle cutterMesh)
  ]
encCutter (ImplicitCutter (ImplicitEq eqStr) opts) = MpMap
  [ ("kind", MpStr "Implicit")
  , ("eq", MpStr eqStr)
  , ("spec", MpMap
      [ ("edge_length", encMaybe MpFloat (implicitCutEdgeLength opts))
      , ("level", MpFloat (implicitCutLevel opts))
      , ("tolerance", encMaybe MpFloat (implicitCutTolerance opts))
      ])
  ]

meshSplit :: SplitSpec -> Cutter -> Mesh3D -> Draw SplitResult
meshSplit spec cutter target =
  let req = MpMap
        [ ("op", MpStr "Split")
        , ("target", encMeshHandle target)
        , ("cutter", encCutter cutter)
        , ("spec", MpMap
            [ ("solver", encSolver (splitSolver spec))
            , ("crease_angle_deg", MpFloat (splitCreaseAngleDeg spec))
            ])
        ]
  in rpcDraw req parseSplitResult

parseSplitResult :: [(String, MpVal)] -> Either String SplitResult
parseSplitResult kvs = do
  neg <- lookupKey "negative" kvs >>= expectUInt
  pos <- lookupKey "positive" kvs >>= expectUInt
  Right (SplitResult (Mesh3D neg) (Mesh3D pos))

meshBool :: BoolSpec -> BoolOp -> Mesh3D -> Mesh3D -> Draw Mesh3D
meshBool spec op a b =
  let req = MpMap
        [ ("op", MpStr "BoolOp")
        , ("bool_op", encBoolOp op)
        , ("a", encMeshHandle a)
        , ("b", encMeshHandle b)
        , ("solver", encSolver (boolSolver spec))
        , ("crease_angle_deg", MpFloat (boolCreaseAngleDeg spec))
        ]
  in rpcDraw req parseMeshHandle

meshProject :: Plane3D -> Maybe Vec3 -> Mesh3D -> Draw Mesh3D
meshProject (a, b, c, d) mDir target =
  let req = MpMap
        [ ("op", MpStr "ProjectMesh")
        , ("target", encMeshHandle target)
        , ("plane", MpArr [MpFloat a, MpFloat b, MpFloat c, MpFloat d])
        , ("dir", encMaybe encVec3 mDir)
        ]
  in rpcDraw req parseMeshHandle

intersectSurfaces :: SsiSpec -> ImplicitEq -> ImplicitEq -> Draw SsiResult
intersectSurfaces opts (ImplicitEq eq1) (ImplicitEq eq2) =
  let (bmin, bmax) = ssiBbox opts
      req = MpMap
        [ ("op", MpStr "IntersectSurfaces")
        , ("eq1", MpStr eq1)
        , ("eq2", MpStr eq2)
        , ("bbox_min", encVec3 bmin)
        , ("bbox_max", encVec3 bmax)
        , ("grid_res", MpInt (ssiGridRes opts))
        , ("timeout_ms", encMaybe (MpInt) (ssiTimeoutMs opts))
        , ("max_newton_iters", MpInt (ssiMaxNewtonIters opts))
        , ("tol", MpFloat (ssiTol opts))
        , ("max_trace_steps", MpInt (ssiMaxTraceSteps opts))
        , ("require_symbolic", MpBool (ssiRequireSymbolic opts))
        ]
      parse kvs = do
        brs <- decodeBranches kvs
        sgs <- decodeSingularities kvs
        bk   <- decodeSsiBackend kvs
        comp <- decodeSsiCompleteness kvs
        parsedComp <- case (bk, comp) of
          (Left _, Nothing)                 -> Right Nothing
          (Right _, Just "exact")           -> Right (Just SsiExact)
          (Right _, Just "candidates_only") -> Right (Just SsiCandidatesOnly)
          _ -> Left "invalid SSI backend and completeness combination"
        let backend = either SsiNumericalFallback SsiSymbolic bk
        Right (SsiResult (map (\pts -> Curve3D pts []) brs) sgs backend parsedComp)
  in rpcDraw req parse

intersectCurveSurface :: Curve3D -> Mesh3D -> Draw [Pt3]
intersectCurveSurface c target =
  let req = MpMap
        [ ("op", MpStr "IntersectCurveSurface")
        , ("curve", MpArr (map encVec3 (curvePoints c)))
        , ("target", encMeshHandle target)
        ]
      parse kvs = lookupKey "points" kvs >>= decodePointList
  in rpcDraw req parse

meshBounds :: Mesh3D -> Draw (Pt3, Pt3)
meshBounds target =
  let req = MpMap
        [ ("op", MpStr "BoundingBox")
        , ("target", encMeshHandle target)
        ]
      parse kvs = do
        mn <- lookupKey "min" kvs >>= decodePoint3
        mx <- lookupKey "max" kvs >>= decodePoint3
        Right (mn, mx)
  in rpcDraw req parse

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

assetImport :: AssetImportKind -> FilePath -> Draw Asset2D
assetImport kind path = Draw $ \conn -> do
  absPath <- makeAbsolute path
  let req = MpMap
        [ ("op", MpStr "ImportAsset")
        , ("path", MpStr absPath)
        , ("kind", encImportKind kind)
        ]
  unDraw (rpcDraw req parseAssetInfo) conn

pdfDocOpen :: FilePath -> Draw PdfDoc
pdfDocOpen path = Draw $ \conn -> do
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

pdfDocPage :: Int -> PdfDoc -> Draw Asset2D
pdfDocPage pageNum doc =
  let req = MpMap
        [ ("op", MpStr "ExtractPdfPage")
        , ("doc", MpUInt (pdfDocHandle doc))
        , ("page", MpUInt (fromIntegral pageNum))
        ]
  in rpcDraw req parseAssetInfo

assetFormula :: FormulaBackend -> String -> Draw Asset2D
assetFormula backend src =
  let req = MpMap
        [ ("op", MpStr "FormulaAsset")
        , ("backend", encFormulaBackend backend)
        , ("source", MpStr src)
        ]
  in rpcDraw req parseAssetInfo

assetPath :: [Path2DItem] -> Draw Asset2D
assetPath items =
  let req = MpMap
        [ ("op", MpStr "BuildPath2D")
        , ("items", MpArr (map encPath2DItem items))
        ]
  in rpcDraw req parseAssetInfo

assetSvgPath :: AssetFlattenSpec -> String -> Maybe Color -> Maybe StrokeStyle -> Draw Asset2D
assetSvgPath opts dStr mFill mStroke =
  let req = MpMap
        [ ("op", MpStr "ParseSvgPath")
        , ("d", MpStr dStr)
        , ("fill", maybe MpNil encColor mFill)
        , ("stroke", maybe MpNil encStroke mStroke)
        , ("flatten_opts", encFlattenSpec opts)
        ]
  in rpcDraw req parseAssetInfo

assetPixels :: PixelSpec -> BS.ByteString -> Draw Asset2D
assetPixels (PixelSpec w h fmt smooth) pixels
  | w <= 0 || h <= 0 || expected /= toInteger (BS.length pixels) || expected > 128 * 1024 * 1024 =
      drawError (DrawError "INVALID_RASTER" "Invalid dimensions or pixel buffer length")
  | otherwise =
      let req = MpMap
            [ ("op", MpStr "BuildPixelAsset")
            , ("width", MpInt w)
            , ("height", MpInt h)
            , ("rgba", MpBool (fmt == RGBA8))
            , ("interpolate", MpBool smooth)
            , ("pixels", MpBin pixels)
            ]
      in rpcDraw req parseAssetInfo
  where expected = toInteger w * toInteger h * (if fmt == RGB8 then 3 else 4)

wrapOnto :: Mesh3D -> UVRect -> WrapSpec -> WrapStyle -> WrapSource -> Draw Wrapped3D
wrapOnto host (UVRect u0 u1 v0 v1) opts style source =
  let req = MpMap
        [ ("op", MpStr "WrapWith")
        , ("host", encMeshHandle host)
        , ("rect", MpMap [("u_min", MpFloat u0), ("u_max", MpFloat u1), ("v_min", MpFloat v0), ("v_max", MpFloat v1)])
        , ("opts", MpMap [("wrap_lift", MpFloat (wrapLift opts)), ("max_subdiv_step", MpFloat (wrapSubdivMax opts))])
        , ("style", MpMap
            [ ("opacity", MpFloat (wrapOpacity style))
            , ("tint", encMaybe encColor (wrapTint style))
            , ("back", encBack (wrapBack style))
            ])
        , ("source", encSource source)
        ]
  in rpcDraw req (\kvs -> fmap Wrapped3D (lookupKey "handle" kvs >>= expectUInt))
