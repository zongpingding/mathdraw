module ChainedBoolDemo (buildScene) where

import Data.List (nub, sortBy)
import Data.Ord (comparing)
import MathDraw.Core
import MathDraw.Core.Tuning

mm :: Double -> Double
mm x = x * 72.0 / 25.4

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

withAlpha :: Double -> Color -> Color
withAlpha a (Color r g b _) = Color r g b a

identityMat4 :: Mat4
identityMat4 =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , 0.0, 0.0, 0.0, 1.0
  ]

mulMat4 :: Mat4 -> Mat4 -> Mat4
mulMat4 a b =
  [ sum [at a r k * at b k c | k <- [0 .. 3]]
  | c <- [0 .. 3]
  , r <- [0 .. 3]
  ]
  where
    at m r c = m !! (c * 4 + r)

translateMat4 :: Vec3 -> Mat4
translateMat4 (tx, ty, tz) =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , tx,  ty,  tz,  1.0
  ]

rotXMat4 :: Double -> Mat4
rotXMat4 deg =
  let rad = deg * pi / 180.0
      c = cos rad
      s = sin rad
  in [ 1.0, 0.0, 0.0, 0.0
     , 0.0, c,   s,   0.0
     , 0.0, -s,  c,   0.0
     , 0.0, 0.0, 0.0, 1.0
     ]

rotYMat4 :: Double -> Mat4
rotYMat4 deg =
  let rad = deg * pi / 180.0
      c = cos rad
      s = sin rad
  in [ c,   0.0, -s,  0.0
     , 0.0, 1.0, 0.0, 0.0
     , s,   0.0, c,   0.0
     , 0.0, 0.0, 0.0, 1.0
     ]

rotZMat4 :: Double -> Mat4
rotZMat4 deg =
  let rad = deg * pi / 180.0
      c = cos rad
      s = sin rad
  in [ c,   s,   0.0, 0.0
     , -s,  c,   0.0, 0.0
     , 0.0, 0.0, 1.0, 0.0
     , 0.0, 0.0, 0.0, 1.0
     ]

vSub :: Pt3 -> Pt3 -> Vec3
vSub (x1, y1, z1) (x2, y2, z2) = (x1 - x2, y1 - y2, z1 - z2)

vDot :: Vec3 -> Vec3 -> Double
vDot (x1, y1, z1) (x2, y2, z2) = x1 * x2 + y1 * y2 + z1 * z2

vCross :: Vec3 -> Vec3 -> Vec3
vCross (x1, y1, z1) (x2, y2, z2) =
  (y1 * z2 - z1 * y2, z1 * x2 - x1 * z2, x1 * y2 - y1 * x2)

vNorm :: Vec3 -> Vec3
vNorm (x, y, z) =
  let l = sqrt (x * x + y * y + z * z)
  in if l <= 1.0e-12 then (0.0, 0.0, 1.0) else (x / l, y / l, z / l)

baseTuning :: TuningSpec
baseTuning = TuningSpec
  { tunHlrRayBias         = 0.0022
  , tunHlrRayBiasMin      = 0.010
  , tunHlrPierceEps       = 1.0e-4
  , tunSilOpenRayBias     = 0.004
  , tunSilSmoothNormBias  = 0.0014
  , tunSilSmoothViewBias  = 0.0004
  , tunSilCornerSplitDeg  = 38.0
  , tunSilSimplifyPt      = 0.30
  , tunRasterMaxPx        = 420
  , tunAntiSeamBevelPt    = 0.16
  , tunPanelBorderWidthPt = 0.40
  }

-- | Undulating 3-lobe wavy closed torus ring (Boolean Operation 1: Union).
buildWavyRing :: Draw Mesh3D
buildWavyRing = do
  let nSpine = 120 :: Int
      spine =
        [ let t = 2.0 * pi * fromIntegral i / fromIntegral nSpine
          in (1.42 * cos t, 1.42 * sin t, 0.36 * sin (3.0 * t))
        | i <- [0 .. nSpine - 1]
        ]
      tangents =
        [ let t = 2.0 * pi * fromIntegral i / fromIntegral nSpine
          in vNorm (-1.42 * sin t, 1.42 * cos t, 1.08 * cos (3.0 * t))
        | i <- [0 .. nSpine - 1]
        ]
      nProf = 24 :: Int
      rTube = 0.35
      prof = ClosedProfile
        [ let a = 2.0 * pi * fromIntegral k / fromIntegral nProf
          in (rTube * cos a, rTube * sin a)
        | k <- [0 .. nProf - 1]
        ]
      spec = SweepSpec { sweepCap = False, sweepClosed = Just True, sweepClosureEps = 1.0e-4 }
  raw <- meshSweep spec prof (Curve3D spine tangents)
  let xf = mulMat4 (rotYMat4 (-18.0)) (rotXMat4 24.0)
  meshTransform xf raw

-- | Oblique 6-pointed star through-bore prism (Boolean Operation 2: Difference).
buildStarBore :: Draw Mesh3D
buildStarBore = do
  let pts = 12 :: Int
      rOuter = 0.72
      rInner = 0.36
      ring =
        [ let a = 2.0 * pi * fromIntegral k / fromIntegral pts
              r = if even k then rOuter else rInner
          in (r * cos a, r * sin a)
        | k <- [0 .. pts - 1]
        ]
      cmds = case ring of
        []     -> []
        (p:ps) -> MoveTo p : map LineTo ps ++ [ClosePath]
  reg <- regionFromPath FillEvenOdd (AssetFlattenSpec 10) cmds
  raw <- meshRegion (Just (ExtrudeSpec 4.8 4 True)) reg
  let xf = mulMat4 (translateMat4 (-0.08, -0.18, -0.18))
            (mulMat4 (rotZMat4 26.0) (mulMat4 (rotXMat4 64.0) (translateMat4 (0.0, 0.0, -2.4))))
  meshTransform xf raw

-- | Exact watertight truncated octahedron (14 faces: 6 squares + 8 hexagons)
-- scaled and tilted to slice the sphere, wavy ring, and star cavity (Boolean Operation 3: Intersect).
buildTruncatedOctahedron :: Draw Mesh3D
buildTruncatedOctahedron = do
  let scale = 0.78
      perms =
        [ (s1 * a, s2 * b, s3 * c)
        | (a, b, c) <- [(2, 1, 0), (2, 0, 1), (1, 2, 0), (1, 0, 2), (0, 2, 1), (0, 1, 2)]
        , s1 <- [-1.0, 1.0]
        , s2 <- [-1.0, 1.0]
        , s3 <- [-1.0, 1.0]
        ]
      verts = nub [(scale * x, scale * y, scale * z) | (x, y, z) <- perms]
      indexed = zip [0 :: Int ..] verts
      squareNormals = [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)]
      hexNormals = [(sx, sy, sz) | sx <- [-1, 1], sy <- [-1, 1], sz <- [-1, 1]]
      buildFace nrm target =
        let n = vNorm nrm
            hits = [i | (i, p) <- indexed, abs (vDot nrm p - target * scale) < 1.0e-6]
            c = foldr (\(x, y, z) (ax, ay, az) -> (ax + x, ay + y, az + z)) (0, 0, 0) [verts !! i | i <- hits]
            cnt = fromIntegral (length hits)
            center = (fst3 c / cnt, snd3 c / cnt, thd3 c / cnt)
            helper = if abs (thd3 n) < 0.9 then (0.0, 0.0, 1.0) else (1.0, 0.0, 0.0)
            uAxis = vNorm (vCross helper n)
            vAxis = vCross n uAxis
            ang i =
              let d = vSub (verts !! i) center
              in atan2 (vDot d vAxis) (vDot d uAxis)
        in sortBy (comparing ang) hits
      faces = [buildFace n 2.0 | n <- squareNormals] ++ [buildFace n 3.0 | n <- hexNormals]
  raw <- meshPolyhedron verts faces
  let xf = mulMat4 (rotZMat4 14.0) (mulMat4 (rotYMat4 26.0) (rotXMat4 20.0))
  meshTransform xf raw
  where
    fst3 (x, _, _) = x
    snd3 (_, y, _) = y
    thd3 (_, _, z) = z

-- | Rich vector compass-lattice band decal (double rails, diamond medallions, graduation ticks).
buildLatticeBandAsset :: Color -> Color -> Draw Asset2D
buildLatticeBandAsset goldCol accentCol = do
  let w = 240.0
      h = 56.0
      rail y = [MoveTo (4.0, y), LineTo (w - 4.0, y)]
      diamond cx cy rx ry =
        [ MoveTo (cx, cy - ry)
        , LineTo (cx + rx, cy)
        , LineTo (cx, cy + ry)
        , LineTo (cx - rx, cy)
        , ClosePath
        ]
      star4 cx cy ro ri =
        let pts =
              [ let a = fromIntegral k * pi / 4.0
                    r = if even k then ro else ri
                in (cx + r * cos a, cy + r * sin a)
              | k <- [0 .. 7 :: Int]
              ]
        in case pts of
          []     -> []
          (p:ps) -> MoveTo p : map LineTo ps ++ [ClosePath]
      ticks = concat
        [ [MoveTo (x, 6.0), LineTo (x, 12.0), MoveTo (x, h - 12.0), LineTo (x, h - 6.0)]
        | i <- [1 .. 23 :: Int]
        , let x = 10.0 * fromIntegral i
        ]
      medallions = concat
        [ diamond (20.0 + 40.0 * fromIntegral i) (h / 2.0) 13.0 13.0
        | i <- [0 .. 5 :: Int]
        ]
      stars = concat
        [ star4 (40.0 + 40.0 * fromIntegral i) (h / 2.0) 9.5 3.5
        | i <- [0 .. 4 :: Int]
        ]
      thickPen = StrokeStyle goldCol 0.95 [] JoinRound CapRound 4
      finePen  = StrokeStyle goldCol 0.55 [] JoinRound CapRound 4
  assetPath
    [ Path2DItem (rail 5.0 ++ rail 9.0 ++ rail (h - 9.0) ++ rail (h - 5.0)) Nothing FillNonZero (Just thickPen)
    , Path2DItem ticks Nothing FillNonZero (Just finePen)
    , Path2DItem medallions (Just (withAlpha 0.85 accentCol)) FillNonZero (Just thickPen)
    , Path2DItem stars (Just goldCol) FillNonZero Nothing
    ]

-- | Circular emblem frame decal for the upper-front spherical dome.
buildDomeEmblemAsset :: Color -> Draw Asset2D
buildDomeEmblemAsset inkCol = do
  let n = 48 :: Int
      circle r =
        let pts = [(40.0 + r * cos a, 40.0 + r * sin a) | k <- [0 .. n - 1], let a = 2.0 * pi * fromIntegral k / fromIntegral n]
        in case pts of
          []     -> []
          (p:ps) -> MoveTo p : map LineTo ps ++ [ClosePath]
      spokes = concat
        [ let a = fromIntegral k * pi / 4.0
          in [MoveTo (40.0 + 23.0 * cos a, 40.0 + 23.0 * sin a), LineTo (40.0 + 34.0 * cos a, 40.0 + 34.0 * sin a)]
        | k <- [0 .. 7 :: Int]
        ]
      pen = StrokeStyle inkCol 0.90 [] JoinRound CapRound 4
  assetPath
    [ Path2DItem (circle 35.0 ++ circle 24.0) Nothing FillNonZero (Just pen)
    , Path2DItem spokes Nothing FillNonZero (Just (StrokeStyle inkCol 0.65 [] JoinRound CapRound 4))
    ]

titleOverlay :: Double -> Double -> String -> Draw Scene3D
titleOverlay vpW vpH txt = do
  let inkCol = rgb 0.10 0.16 0.24
      tSpec = TextSpec (FontSpec BundledFont 0 []) (ShapingSpec [] Nothing Nothing Nothing) 10
  a <- shapeText (tSpec { textSizePt = 8.5 }) txt >>= assetGlyphRun inkCol
  let (aw, ah) = assetSizePt a
      w = 8.5 * aw / max 1.0e-6 ah
      label = StampedAsset2D ((vpW - w) / 2.0) (vpH - 16.5) w 8.5 a (Just inkCol)
  pure (mempty { sceneOverlays2d = [Overlay2DLayer Nothing FillNonZero 1.0 [OverlayStamp (label)]] })

buildPanel
  :: String
  -> String
  -> Color
  -> Color
  -> Mesh3D
  -> Mesh3D
  -> Asset2D
  -> Asset2D
  -> Draw Box2D
buildPanel headingText stampText bodyCol accentCol decalHost solidMesh bandAsset emblemAsset = do
  let vpW = mm 66.0
      vpH = mm 72.0
      goldInk = rgb 0.99 0.91 0.56
      ivoryInk = rgb 0.98 0.97 0.92
      wrapSpec = WrapSpec 0.012 0.045
      frontStyle = WrapStyle 0.95 Nothing HideBack
      sideStyle  = WrapStyle 0.80 Nothing (FadeBack 0.45)
      tSpec = TextSpec (FontSpec BundledFont 0 []) (ShapingSpec [] Nothing Nothing Nothing) 10

  -- Wrap equatorial compass-lattice band onto the front hemisphere (crossed & split by the wavy ring).
  bandDecal <- wrapOnto decalHost (UVRect (-1.60) 0.25 1.02 1.52) wrapSpec frontStyle (WrapAsset bandAsset)
  -- Wrap circular emblem & stage stamp onto the upper-front curved dome.
  emblemDecal <- wrapOnto decalHost (UVRect (-1.08) (-0.38) 0.42 0.92) wrapSpec frontStyle (WrapAsset emblemAsset)
  badgeTextAsset <- shapeText (tSpec { textSizePt = 10.0 }) stampText >>= assetGlyphRun ivoryInk
  stampDecal <- wrapOnto decalHost (UVRect (-0.98) (-0.48) 0.77 0.57) (WrapSpec 0.016 0.045) frontStyle (WrapAsset badgeTextAsset)
  -- Secondary lattice band on the right-upper flank for multi-decal depth & shading contrast.
  sideDecal <- wrapOnto decalHost (UVRect 0.35 1.45 0.62 1.05) wrapSpec sideStyle (WrapAsset bandAsset)

  heading <- titleOverlay vpW vpH headingText

  let mat = MaterialSpec
        { matBaseColor      = withAlpha 0.96 bodyCol
        , matBackColor      = Just (withAlpha 0.96 accentCol)
        , matSpecular       = 0.30
        , matShininess      = 28.0
        , matCreaseAngleDeg = 32.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      sil = SilhouetteSpec
        (Just (StrokeStyle (rgb 0.09 0.13 0.20) 0.45 [] JoinRound CapRound 4))
        (Just (StrokeStyle (withAlpha 0.70 goldInk) 0.35 [1.8, 1.5] JoinRound CapRound 4))
      cam = CameraSpec
        { camEye             = (5.4, -4.4, 3.0)
        , camTarget          = (0.0, 0.0, -0.05)
        , camFovDeg          = 35.0
        , camOrthoHalfHeight = Nothing
        , camNear            = Nothing
        , camFar             = Nothing
        }
      bgCol = rgb 0.96 0.97 0.98
      scene = mempty
        { sceneMeshes  = [MeshNode solidMesh identityMat4 mat sil]
        , sceneWrapped = [bandDecal, emblemDecal, stampDecal, sideDecal]
        } <> heading
      view = ViewSpec
        { viewCamera   = cam
        , viewLighting = LightingSpec (1.4, -1.0, 2.4) 0.34 0.66
        , viewRender   = RenderSpec HiddenLine OpaqueOnly (Just bgCol) Nothing
        , viewTuning   = Just baseTuning
        }
  renderScene view (Viewport vpW vpH) scene

buildScene :: Draw Box2D
buildScene = do
  -- Base solid S0: high-resolution sphere carrying the analytic UV chart for surface decals.
  s0 <- meshSphere (SphereSpec (0.0, 0.0, 0.0) 1.55 64 40)

  -- Three distinct boolean operands:
  -- 1. Union with undulating 3-lobe wavy closed torus ring.
  -- 2. Difference with oblique 6-pointed star through-bore prism.
  -- 3. Intersect with tilted 14-face truncated octahedron crystal.
  b1 <- buildWavyRing
  b2 <- buildStarBore
  b3 <- buildTruncatedOctahedron

  let bSpec = BoolSpec SolverManifold 32.0
  m1 <- meshBool bSpec BoolUnion      s0 b1
  m2 <- meshBool bSpec BoolDifference m1 b2
  m3 <- meshBool bSpec BoolIntersect  m2 b3

  let goldCol = rgb 0.98 0.88 0.48
  band1 <- buildLatticeBandAsset goldCol (rgb 0.12 0.26 0.52)
  band2 <- buildLatticeBandAsset goldCol (rgb 0.10 0.36 0.34)
  band3 <- buildLatticeBandAsset goldCol (rgb 0.50 0.22 0.12)
  emblem <- buildDomeEmblemAsset goldCol

  p1 <- buildPanel "1. Union (S0 U WavyRing)"     "CSG-I"   (rgb 0.20 0.44 0.74) (rgb 0.12 0.24 0.44) s0 m1 band1 emblem
  p2 <- buildPanel "2. Diff (M1 \\ StarBore)"     "CSG-II"  (rgb 0.16 0.54 0.50) (rgb 0.10 0.32 0.30) s0 m2 band2 emblem
  p3 <- buildPanel "3. Intersect (M2 n TruncOct)" "CSG-III" (rgb 0.82 0.46 0.24) (rgb 0.48 0.24 0.12) s0 m3 band3 emblem

  pure (hcat [p1, strutX (mm 4.0), p2, strutX (mm 4.0), p3])
