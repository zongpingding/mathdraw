module MathDraw.Core.Encode where

import MathDraw.Core.Types
import MathDraw.Std.Layout (Viewport (..))
import MathDraw.Std.Layout.Internal (Diagram2D (..))
import MathDraw.Wire.MsgPack (MpVal (..), expectDouble, expectUInt, lookupKey)


encVec3 :: Vec3 -> MpVal
encVec3 (x, y, z) = MpArr [MpFloat x, MpFloat y, MpFloat z]

encColor :: Color -> MpVal
encColor (Color r g b a) =
  MpMap [("r", MpFloat r), ("g", MpFloat g), ("b", MpFloat b), ("a", MpFloat a)]

encStroke :: StrokeStyle -> MpVal
encStroke s = MpMap
  [ ("color", encColor (strokeColor s))
  , ("width_pt", MpFloat (strokeWidth s))
  , ("dash_pt", MpArr (map MpFloat (strokeDash s)))
  ]

encMaybe :: (a -> MpVal) -> Maybe a -> MpVal
encMaybe _ Nothing  = MpNil
encMaybe f (Just x) = f x

encSolver :: GeometrySolver -> MpVal
encSolver s = MpStr $ case s of
  SolverAuto     -> "Auto"
  SolverLightCut -> "LightCut"
  SolverManifold -> "Manifold"

encTransparency :: TransparencyMode -> MpVal
encTransparency t = MpStr $ case t of
  PerFacet         -> "PerFacet"
  PerSheetGroup    -> "PerSheetGroup"
  WholeObjectGroup -> "WholeObjectGroup"

encShading :: ShadingMode -> MpVal
encShading Faceted = MpStr "Faceted"
encShading Gouraud = MpStr "Gouraud"

encGeomInput :: Geometry3D -> MpVal
encGeomInput g = case geomRef g of
  GeomHandleRef h -> MpMap [("Handle", MpUInt h)]
  GeomInlineCyl c ->
    let cylMap = MpMap
          [ ("center", encVec3 (cylCenter c))
          , ("radius", MpFloat (cylRadius c))
          , ("z_min", MpFloat (cylZMin c))
          , ("z_max", MpFloat (cylZMax c))
          , ("u_segs", MpInt (cylUSegs c))
          , ("v_segs", MpInt (cylVSegs c))
          , ("capped", MpBool (cylCapped c))
          ]
    in MpMap [("Inline", MpMap [("Cylinder", cylMap)])]
  GeomInlineSphere s ->
    let sphMap = MpMap
          [ ("center", encVec3 (sphCenter s))
          , ("radius", MpFloat (sphRadius s))
          , ("u_segs", MpInt (sphUSegs s))
          , ("v_segs", MpInt (sphVSegs s))
          ]
    in MpMap [("Inline", MpMap [("Sphere", sphMap)])]

encProfile :: Profile2D -> MpVal
encProfile (ClosedProfile pts) =
  MpMap [("Closed", MpMap [("points", MpArr [MpArr [MpFloat x, MpFloat y] | (x, y) <- pts])])]
encProfile (OpenProfile pts) =
  MpMap [("Open", MpMap [("points", MpArr [MpArr [MpFloat x, MpFloat y] | (x, y) <- pts])])]

encEdge :: MeshEdge -> MpVal
encEdge edge = MpMap [("kind", MpStr tag), ("stroke", encStroke pen)]
  where (tag, pen) = case edge of
          TriangleEdges s -> ("TriangleEdges", s)
          ParameterGrid s -> ("ParameterGrid", s)

encMaterial :: MaterialSpec -> MpVal
encMaterial m = MpMap
  [ ("base_color", encColor (matBaseColor m))
  , ("specular", MpFloat (matSpecular m))
  , ("shininess", MpFloat (matShininess m))
  , ("crease_angle_deg", MpFloat (matCreaseAngleDeg m))
  , ("cel_bands", encMaybe (MpUInt . fromIntegral) (matCelBands m))
  , ("back_color", encMaybe encColor (matBackColor m))
  , ("mesh_edge", encMaybe encEdge (matMeshEdge m))
  , ("transparency", encTransparency (matTransparency m))
  , ("shading", encShading (matShading m))
  ]

encTuning :: TuningSpec -> MpVal
encTuning t = MpMap
  [ ("hlr_ray_bias", MpFloat (tunHlrRayBias t))
  , ("hlr_ray_bias_min", MpFloat (tunHlrRayBiasMin t))
  , ("hlr_pierce_eps", MpFloat (tunHlrPierceEps t))
  , ("sil_open_ray_bias", MpFloat (tunSilOpenRayBias t))
  , ("sil_smooth_normal_bias", MpFloat (tunSilSmoothNormBias t))
  , ("sil_smooth_view_bias", MpFloat (tunSilSmoothViewBias t))
  , ("sil_corner_split_deg", MpFloat (tunSilCornerSplitDeg t))
  , ("sil_simplify_pt", MpFloat (tunSilSimplifyPt t))
  , ("raster_max_px", MpUInt (fromIntegral (max 16 (tunRasterMaxPx t))))
  , ("anti_seam_bevel_pt", MpFloat (tunAntiSeamBevelPt t))
  , ("panel_border_width_pt", MpFloat (tunPanelBorderWidthPt t))
  ]

encFlattenSpec :: AssetFlattenSpec -> MpVal
encFlattenSpec o = MpMap
  [ ("curve_steps", MpUInt (fromIntegral (max 2 (flattenCurveSteps o))))
  , ("miter_min_cos", MpFloat (flattenMiterMinCos o))
  ]

encDiagram :: Diagram2D -> MpVal
encDiagram d = case d of
  Panel2D pid w h ->
    MpMap [("kind", MpStr "Panel"), ("id", MpUInt pid), ("width_pt", MpFloat w), ("height_pt", MpFloat h)]
  HCat2D xs -> MpMap [("kind", MpStr "HCat"), ("items", MpArr (map encDiagram xs))]
  VCat2D xs -> MpMap [("kind", MpStr "VCat"), ("items", MpArr (map encDiagram xs))]
  StrutX2D w -> MpMap [("kind", MpStr "StrutX"), ("width_pt", MpFloat w)]
  StrutY2D h -> MpMap [("kind", MpStr "StrutY"), ("height_pt", MpFloat h)]

encSource :: WrapSource -> MpVal
encSource (WrapPolygon ps color) = MpMap
  [ ("kind", MpStr "Polygon")
  , ("points", MpArr [MpArr [MpFloat x, MpFloat y] | (x,y) <- ps])
  , ("color", encColor color)
  ]
encSource (WrapAsset a) = MpMap [("kind", MpStr "Asset"), ("asset", MpUInt (assetHandle a))]

encBack :: WrapBack -> MpVal
encBack HideBack = MpNil
encBack ShowBack = MpFloat 1
encBack (FadeBack k) = MpFloat k


encBoolOp :: BoolOp -> MpVal
encBoolOp op = MpStr $ case op of
  BoolUnion      -> "Union"
  BoolIntersect  -> "Intersect"
  BoolDifference -> "Difference"

encSceneItem :: SceneItem -> MpVal
encSceneItem (SceneMeshItem g mat sil hsil) = MpMap
  [ ("target", encGeomInput g)
  , ("translate", encVec3 (geomTranslate g))
  , ("material", encMaterial mat)
  , ("silhouette_stroke", encMaybe encStroke sil)
  , ("hidden_silhouette_stroke", encMaybe encStroke hsil)
  ]

encScene3D :: Scene3D -> MpVal
encScene3D scene = MpMap
  [ ("meshes", MpArr (map encSceneItem (sceneMeshes scene)))
  , ("curves", MpArr (map encCurve (sceneCurves scene) ++ map (uncurry encMarkedCurve) (sceneMarkedCurves scene)))
  , ("decals", MpArr [MpUInt h | Wrapped3D h <- sceneWrapped scene])
  , ("labels", MpArr (map encLabel3D (sceneLabels scene)))
  , ("markers_3d", MpArr (map encMarker3D (sceneMarkers3d scene)))
  , ("overlays_2d", MpArr (map encOverlay2D (sceneOverlays2d scene)))
  , ("lighting", MpMap
      [ ("dir", encVec3 (lightDir (sceneLighting scene)))
      , ("ambient", MpFloat (lightAmbient (sceneLighting scene)))
      , ("diffuse", MpFloat (lightDiffuse (sceneLighting scene)))
      ])
  , ("camera", MpMap
      [ ("eye", encVec3 (camEye (sceneCamera scene)))
      , ("target", encVec3 (camTarget (sceneCamera scene)))
      , ("fov_y_deg", MpFloat (camFovDeg (sceneCamera scene)))
      , ("ortho_half_height", encMaybe MpFloat (camOrthoHalfHeight (sceneCamera scene)))
      , ("near", encMaybe MpFloat (fmap fst (sceneCameraClip scene)))
      , ("far", encMaybe MpFloat (fmap snd (sceneCameraClip scene)))
      ])
  , ("tuning", encTuning (sceneTuning scene))
  ]

encCurve :: Curve3D -> MpVal
encCurve c = MpMap
  [ ("points", MpArr (map encVec3 (curvePoints c)))
  , ("visible_stroke", encStroke (curveVisible c))
  , ("hidden_stroke", encMaybe encStroke (curveHidden c))
  , ("engineering_lines", MpBool (curveEngineering c))
  , ("vertex_colors", encMaybe (MpArr . map encColor) (curveVertexColors c))
  ]


encUVItem :: UVItem -> MpVal
encUVItem (UVCurve c) = MpMap [("kind", MpStr "Curve"), ("curve", encCurve c)]
encUVItem (UVDecal (Wrapped3D h)) = MpMap [("kind", MpStr "Decal"), ("decal", MpUInt h)]

encFog :: FogSpec -> MpVal
encFog f = MpMap [("kind", MpStr tag), ("color", encColor col), ("start", MpFloat start), (key, MpFloat value)]
  where (tag, col, start, key, value) = case f of
          LinearFog c a b -> ("Linear", c, a, "end", b)
          ExponentialFog c a k -> ("Exponential", c, a, "density", k)

encRenderSpec :: RenderSpec -> MpVal
encRenderSpec opts = MpMap
  [ ("curve_visibility", MpStr (show (curveVisibility opts)))
  , ("background", encMaybe encColor (bgColor opts))
  , ("fog", encMaybe encFog (renderFog opts))
  , ("outline_visibility", MpStr (show (outlineVisibility opts)))
  ]

encViewport :: Viewport -> MpVal
encViewport (Viewport w h) = MpArr [MpFloat w, MpFloat h]

encView :: UVView -> MpVal
encView (UVView opts vp scene) = MpMap
  [ ("options", encRenderSpec opts)
  , ("viewport_pt", encViewport vp)
  , ("scene", encScene3D scene)
  ]


encLabel3D :: Label3D -> MpVal
encLabel3D lbl = MpMap
  [ ("anchor", encVec3 (labelAnchor lbl))
  , ("offset_pt", let (ox, oy) = labelOffsetPt lbl in MpArr [MpFloat ox, MpFloat oy])
  , ("asset", MpUInt (assetHandle (labelAsset lbl)))
  , ("width_pt", MpFloat (labelWidthPt lbl))
  , ("height_pt", MpFloat (labelHeightPt lbl))
  , ("color_override", encMaybe encColor (labelColor lbl))
  ]


parseAssetInfo :: [(String, MpVal)] -> Either String Asset2D
parseAssetInfo kvs = do
  h <- lookupKey "handle" kvs >>= expectUInt
  w <- lookupKey "width_pt" kvs >>= expectDouble
  ht <- lookupKey "height_pt" kvs >>= expectDouble
  Right (Asset2D h w ht)


encPathCmd :: PathCmd -> MpVal
encPathCmd (MoveTo (x, y)) =
  MpMap [("op", MpStr "MoveTo"), ("x", MpFloat x), ("y", MpFloat y)]
encPathCmd (LineTo (x, y)) =
  MpMap [("op", MpStr "LineTo"), ("x", MpFloat x), ("y", MpFloat y)]
encPathCmd (CubicTo (x1, y1) (x2, y2) (x, y)) =
  MpMap
    [ ("op", MpStr "CubicTo")
    , ("x1", MpFloat x1), ("y1", MpFloat y1)
    , ("x2", MpFloat x2), ("y2", MpFloat y2)
    , ("x", MpFloat x), ("y", MpFloat y)
    ]
encPathCmd (QuadTo (x1, y1) (x, y)) =
  MpMap
    [ ("op", MpStr "QuadTo")
    , ("x1", MpFloat x1), ("y1", MpFloat y1)
    , ("x", MpFloat x), ("y", MpFloat y)
    ]
encPathCmd (ArcTo rx ry rot la sw (x, y)) =
  MpMap
    [ ("op", MpStr "ArcTo")
    , ("rx", MpFloat rx), ("ry", MpFloat ry), ("x_rot_deg", MpFloat rot)
    , ("large_arc", MpBool la), ("sweep", MpBool sw)
    , ("x", MpFloat x), ("y", MpFloat y)
    ]
encPathCmd ClosePath = MpMap [("op", MpStr "Close")]

encPath2DItem :: Path2DItem -> MpVal
encPath2DItem it = MpMap
  [ ("cmds", MpArr (map encPathCmd (pathCmds it)))
  , ("fill", maybe MpNil encColor (pathFill it))
  , ("stroke", maybe MpNil encStroke (pathStroke it))
  ]

encStampedAsset :: StampedAsset2D -> MpVal
encStampedAsset st = MpMap
  [ ("x_pt", MpFloat (stampXPt st))
  , ("y_pt", MpFloat (stampYPt st))
  , ("width_pt", MpFloat (stampWidthPt st))
  , ("height_pt", MpFloat (stampHeightPt st))
  , ("asset", MpUInt (assetHandle (stampAsset st)))
  , ("color_override", maybe MpNil encColor (stampColor st))
  ]

encOverlay2D :: Overlay2DLayer -> MpVal
encOverlay2D ov = MpMap
  [ ("clip_cmds", maybe MpNil (MpArr . map encPathCmd) (overlayClip ov))
  , ("items", MpArr (map encPath2DItem (overlayItems ov)))
  , ("stamps", MpArr (map encStampedAsset (overlayStamps ov)))
  ]

encConeAlign :: ConeAlign -> MpVal
encConeAlign ConeAlignChord       = MpStr "Chord"
encConeAlign ConeAlignBaseTangent = MpStr "BaseTangent"

encMarkerKind :: MarkerKind -> MpVal
encMarkerKind (ArrowMarker a w h col) = encScreen True a w h (Just col)
encMarkerKind (ScreenMarker a w h col) = encScreen False a w h col
encMarkerKind (ConeMarker3D r len col) =
  encMarkerKind (ConeMarker3DAligned r len col ConeAlignChord)
encMarkerKind (ConeMarker3DAligned r len col aln) = MpMap
  [ ("kind", MpStr "Cone3D")
  , ("radius", MpFloat r)
  , ("length", MpFloat len)
  , ("color", encColor col)
  , ("align", encConeAlign aln)
  ]

encCurveMarker :: CurveMarker -> MpVal
encCurveMarker cmk = MpMap
  [ ("position", MpFloat (markerPos cmk))
  , ("kind", encMarkerKind (markerKind cmk))
  ]

encMarkedCurve :: Curve3D -> [CurveMarker] -> MpVal
encMarkedCurve c mks = MpMap
  [ ("points", MpArr (map encVec3 (curvePoints c)))
  , ("visible_stroke", encStroke (curveVisible c))
  , ("hidden_stroke", maybe MpNil encStroke (curveHidden c))
  , ("engineering_lines", MpBool (curveEngineering c))
  , ("vertex_colors", encMaybe (MpArr . map encColor) (curveVertexColors c))
  , ("markers", MpArr (map encCurveMarker mks))
  ]

encMarker3D :: Marker3D -> MpVal
encMarker3D m = MpMap
  [ ("position", encVec3 (marker3dPos m))
  , ("asset", MpUInt (assetHandle (marker3dAsset m)))
  , ("width_pt", MpFloat (marker3dWidthPt m))
  , ("height_pt", MpFloat (marker3dHeightPt m))
  , ("color", maybe MpNil encColor (marker3dColor m))
  , ("depth_test", MpBool (marker3dDepthTest m))
  ]

encColormap :: Colormap -> MpVal
encColormap Viridis  = MpStr "Viridis"
encColormap Plasma   = MpStr "Plasma"
encColormap CoolWarm = MpStr "CoolWarm"
encColormap Turbo    = MpStr "Turbo"

encCamSpec :: CameraSpec -> MpVal
encCamSpec cam = MpMap
  [ ("eye", encVec3 (camEye cam))
  , ("target", encVec3 (camTarget cam))
  , ("fov_y_deg", MpFloat (camFovDeg cam))
  , ("ortho_half_height", encMaybe MpFloat (camOrthoHalfHeight cam))
  ]

encScreen :: Bool -> Asset2D -> Double -> Double -> Maybe Color -> MpVal
encScreen tip a w h col = MpMap
  [ ("kind", MpStr "ScreenAsset"), ("tip", MpBool tip)
  , ("asset", MpUInt (assetHandle a)), ("width_pt", MpFloat w)
  , ("height_pt", MpFloat h), ("color", maybe MpNil encColor col)
  ]
