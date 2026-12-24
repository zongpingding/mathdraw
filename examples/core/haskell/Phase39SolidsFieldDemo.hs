module Main (main, renderPreview) where

import Control.Monad (void)
import Data.Maybe (fromMaybe)
import MathDraw.Core
import MathDraw.Core.Dual (Dual, constD, evalWithDeriv)
import System.Directory (createDirectoryIfMissing)
import System.Environment (lookupEnv)
import System.Exit (exitFailure)

identityMat4 :: Mat4
identityMat4 =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , 0.0, 0.0, 0.0, 1.0
  ]

translateMat4 :: Vec3 -> Mat4
translateMat4 (tx, ty, tz) =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , tx,  ty,  tz,  1.0
  ]

normalize3 :: Vec3 -> Vec3
normalize3 (x, y, z) =
  let len = sqrt (x * x + y * y + z * z)
  in if len <= 1.0e-12 then (0.0, 0.0, 1.0) else (x / len, y / len, z / len)

cross3 :: Vec3 -> Vec3 -> Vec3
cross3 (ax, ay, az) (bx, by, bz) =
  (ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx)

dot3 :: Vec3 -> Vec3 -> Double
dot3 (ax, ay, az) (bx, by, bz) = ax * bx + ay * by + az * bz

mat4FromPosDirScale :: Pt3 -> Vec3 -> Double -> Mat4
mat4FromPosDirScale (px, py, pz) dir s =
  let zAxis@(zx, zy, zz) = normalize3 dir
      ref = if abs zz < 0.9 then (0.0, 0.0, 1.0) else (1.0, 0.0, 0.0)
      xAxis@(xx, xy, xz) = normalize3 (cross3 ref zAxis)
      (yx, yy, yz) = cross3 zAxis xAxis
  in [ s * xx, s * xy, s * xz, 0.0
     , s * yx, s * yy, s * yz, 0.0
     , s * zx, s * zy, s * zz, 0.0
     , px,     py,     pz,     1.0
     ]

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

withAlpha :: Double -> Color -> Color
withAlpha a (Color r g b _) = Color r g b a

strokeSolid :: Color -> Double -> StrokeStyle
strokeSolid c w = StrokeStyle c w [] JoinRound CapRound 4

strokeDashed :: Color -> Double -> Double -> Double -> StrokeStyle
strokeDashed c w d g = StrokeStyle c w [d, g] JoinRound CapRound 4

defaultFlatten :: AssetFlattenSpec
defaultFlatten = AssetFlattenSpec 8

defaultTextLayout :: TextSpec
defaultTextLayout = TextSpec (FontSpec BundledFont 0 []) (ShapingSpec [] Nothing Nothing Nothing) 10

defaultRenderSpec :: RenderSpec
defaultRenderSpec = RenderSpec HiddenLine OpaqueOnly Nothing Nothing

baseMaterial :: Color -> MaterialSpec
baseMaterial col = MaterialSpec
  { matBaseColor      = col
  , matBackColor      = Nothing
  , matSpecular       = 0.20
  , matShininess      = 24.0
  , matCreaseAngleDeg = 35.0
  , matCelBands       = Nothing
  , matMeshEdge       = Nothing
  , matTransparency   = PerFacet
  , matShading        = Faceted
  }

-- Regular icosahedron vertices and triangular faces for sharp-crease polyhedron demo.
icosahedronData :: ([Pt3], [[Int]])
icosahedronData =
  let phi = (1.0 + sqrt 5.0) / 2.0
      s = 0.58 / sqrt (1.0 + phi * phi)
      raw =
        [ (-1,  phi, 0), ( 1,  phi, 0), (-1, -phi, 0), ( 1, -phi, 0)
        , ( 0, -1,  phi), ( 0,  1,  phi), ( 0, -1, -phi), ( 0,  1, -phi)
        , ( phi, 0, -1), ( phi, 0,  1), (-phi, 0, -1), (-phi, 0,  1)
        ]
      verts = [(x * s, y * s, z * s) | (x, y, z) <- raw]
      faces =
        [ [0,11,5], [0,5,1], [0,1,7], [0,7,10], [0,10,11]
        , [1,5,9], [5,11,4], [11,10,2], [10,7,6], [7,1,8]
        , [3,9,4], [3,4,2], [3,2,6], [3,6,8], [3,8,9]
        , [4,9,5], [2,4,11], [6,2,10], [8,6,7], [9,8,1]
        ]
  in (verts, faces)

-- Star 2D profile for extrude demo.
starProfile2D :: Int -> Double -> Double -> [Pt2]
starProfile2D nPts rOut rIn =
  [ let a = 2.0 * pi * fromIntegral i / fromIntegral (2 * nPts)
        r = if even i then rOut else rIn
    in (r * cos a, r * sin a)
  | i <- [0 .. 2 * nPts - 1]
  ]

-- Circle-to-superellipse-to-circle cross sections for smooth loft demo.
loftSection :: Double -> Double -> Double -> [Pt3]
loftSection z r pExp =
  [ let a = 2.0 * pi * fromIntegral i / 40.0
        ca = cos a
        sa = sin a
        sgn v = if v < 0.0 then -1.0 else 1.0
        x = r * sgn ca * (abs ca ** pExp)
        y = r * sgn sa * (abs sa ** pExp)
    in (x, y, z)
  | i <- [0 .. 39 :: Int]
  ]

helixCurve :: Dual -> (Dual, Dual, Dual)
helixCurve t =
  ( constD 0.72 * cos t
  , constD 0.72 * sin t
  , constD 0.34 * t
  )

sampleCurve :: (Dual -> (Dual, Dual, Dual)) -> (Double, Double) -> Int -> Curve3D
sampleCurve f (t0, t1) n =
  let pairs =
        [ evalWithDeriv f (t0 + (t1 - t0) * fromIntegral i / fromIntegral n)
        | i <- [0 .. n]
        ]
  in Curve3D (map fst pairs) (map snd pairs)

evalHelixFrame :: Double -> (Double, Double) -> (Pt3, Vec3, Vec3, Vec3)
evalHelixFrame frac (t0, t1) =
  let t = t0 + max 0.0 (min 1.0 frac) * (t1 - t0)
      (p, tanV) = evalWithDeriv helixCurve t
      tVec = normalize3 tanV
      eps = 1.0e-4
      (_, tanPrev) = evalWithDeriv helixCurve (t - eps)
      (_, tanNext) = evalWithDeriv helixCurve (t + eps)
      (tx0, ty0, tz0) = normalize3 tanPrev
      (tx1, ty1, tz1) = normalize3 tanNext
      dT = (tx1 - tx0, ty1 - ty0, tz1 - tz0)
      proj = dot3 dT tVec
      (tx, ty, tz) = tVec
      (dx, dy, dz) = dT
      nVec = normalize3 (dx - proj * tx, dy - proj * ty, dz - proj * tz)
      bVec = normalize3 (cross3 tVec nVec)
  in (p, tVec, nVec, bVec)

segNode :: StrokeStyle -> Pt3 -> Pt3 -> CurveNode
segNode st a b = CurveNode (Curve3D [a, b] []) st Nothing False Nothing []

bboxWireframe :: (Pt3, Pt3) -> StrokeStyle -> [CurveNode]
bboxWireframe ((x0, y0, z0), (x1, y1, z1)) st =
  [ segNode st (x0, y0, z0) (x1, y0, z0), segNode st (x1, y0, z0) (x1, y1, z0)
  , segNode st (x1, y1, z0) (x0, y1, z0), segNode st (x0, y1, z0) (x0, y0, z0)
  , segNode st (x0, y0, z1) (x1, y0, z1), segNode st (x1, y0, z1) (x1, y1, z1)
  , segNode st (x1, y1, z1) (x0, y1, z1), segNode st (x0, y1, z1) (x0, y0, z1)
  , segNode st (x0, y0, z0) (x0, y0, z1), segNode st (x1, y0, z0) (x1, y0, z1)
  , segNode st (x1, y1, z0) (x1, y1, z1), segNode st (x0, y1, z0) (x0, y1, z1)
  ]

-- Crisp top-left 2D panel title overlay so titles never clip at viewport edges.
panelTitle :: String -> Double -> Draw Overlay2DLayer
panelTitle txt w = do
  let ink = rgb 0.10 0.16 0.24
  a <- shapeText (defaultTextLayout { textSizePt = 9.0 }) txt >>= assetGlyphRun ink
  pure (Overlay2DLayer Nothing FillNonZero 1.0 [OverlayStamp (StampedAsset2D 12.0 162.0 w 10.0 a (Just ink))])

buildDemo :: Draw ()
buildDemo = do
  let vp = Viewport 210.0 180.0
      visSil = strokeSolid (rgb 0.14 0.18 0.24) 0.85
      hidSil = strokeDashed (withAlpha 0.60 (rgb 0.22 0.28 0.36)) 0.50 2.4 2.0
      bothSil = SilhouetteSpec (Just visSil) (Just hidSil)
      visOnlySil = SilhouetteSpec (Just visSil) Nothing
      noSil = SilhouetteSpec Nothing Nothing

  -- Panel 1: Cone (analytical apex normal) + Frustum + tilted conic section curve
  coneObj <- meshCone (ConeSpec (-0.95, 0.0, -0.85) 0.78 0.0 1.75 48 16 True 1.0e-4)
  frusObj <- meshCone (ConeSpec (0.95, 0.0, -0.85) 0.78 0.36 1.65 48 12 True 1.0e-4)
  let coneMat = (baseMaterial (withAlpha 0.78 (rgb 0.68 0.80 0.94)))
        { matSpecular = 0.26
        , matTransparency = PerSheetGroup
        , matShading = Gouraud
        }
      frusMat = (baseMaterial (withAlpha 0.86 (rgb 0.92 0.76 0.60)))
        { matSpecular = 0.22
        , matTransparency = PerSheetGroup
        , matShading = Gouraud
        }
      conicEllipse = Curve3D
        [ let a = 2.0 * pi * fromIntegral i / 96.0
              denom = 1.0 + 0.28 * (0.78 / 1.75) * cos a
              z = (0.0 + 0.28 * (0.78 * 0.90 / 1.75) * cos a) / denom
              r = 0.78 * (0.90 - z) / 1.75 + 0.008
          in (-0.95 + r * cos a, r * sin a, z)
        | i <- [0 .. 96 :: Int]
        ]
        []
  lbl1 <- panelTitle "cone & frustum (Analytical Apex)" 166.0
  let sc1 = Scene3D
        { sceneMeshes =
            [ MeshNode coneObj identityMat4 coneMat bothSil
            , MeshNode frusObj identityMat4 frusMat bothSil
            ]
        , sceneCurves =
            [ CurveNode
                conicEllipse
                (strokeSolid (rgb 0.80 0.14 0.18) 1.45)
                (Just (strokeDashed (withAlpha 0.55 (rgb 0.80 0.14 0.18)) 0.95 2.4 2.0))
                False
                Nothing
                []
            ]
        , sceneWrapped = []
        , sceneLabels = []
        , sceneMarkers3d = []
        , sceneOverlays2d = [lbl1]
        }
      v1 = ViewSpec
        (CameraSpec (0.1, 6.4, 2.3) (0.0, 0.0, 0.12) 32.0 Nothing Nothing Nothing)
        (LightingSpec (1.3, 1.4, 2.2) 0.36 0.64)
        defaultRenderSpec
        Nothing
  p1 <- renderScene v1 vp sc1

  -- Panel 2: Smooth circle-to-square-to-circle Loft + svgPath emblem centered on front face
  loftObj <- meshLoft (LoftSpec 40 8 True True)
    [ loftSection (-0.95) 0.86 1.0
    , loftSection (-0.25) 0.74 0.52
    , loftSection ( 0.40) 0.68 0.45
    , loftSection ( 1.00) 0.84 1.0
    ]
  badgeSvg <- assetSvgPath defaultFlatten
    "M50 8 L63 36 L94 40 L71 61 L77 92 L50 76 L23 92 L29 61 L6 40 L37 36 Z"
    (Just (rgb 0.88 0.20 0.22))
    (Just (strokeSolid (rgb 0.98 0.92 0.42) 3.0))
  wrappedLoft <- wrapOnto
    loftObj
    (UVRect 0.02 0.26 0.28 0.72)
    (WrapSpec 0.02 0.05)
    (WrapStyle 1.0 Nothing HideBack)
    (WrapAsset badgeSvg)
  lbl2 <- panelTitle "loft + SurfaceInstance wrapWith" 160.0
  let loftMat = (baseMaterial (withAlpha 0.86 (rgb 0.76 0.86 0.84)))
        { matSpecular = 0.26
        , matTransparency = PerSheetGroup
        , matShading = Gouraud
        }
      sc2 = Scene3D
        { sceneMeshes     = [MeshNode loftObj identityMat4 loftMat bothSil]
        , sceneCurves     = []
        , sceneWrapped    = [wrappedLoft]
        , sceneLabels     = []
        , sceneMarkers3d  = []
        , sceneOverlays2d = [lbl2]
        }
      v2 = ViewSpec
        (CameraSpec (3.6, 3.8, 2.0) (0.0, 0.0, 0.14) 32.0 Nothing Nothing Nothing)
        (LightingSpec (1.4, 1.2, 2.2) 0.36 0.64)
        defaultRenderSpec
        Nothing
  p2 <- renderScene v2 vp sc2

  -- Panel 3: polyhedron (icosahedron) + revolve (vase) + extrude (star prism)
  let (icoV, icoF) = icosahedronData
  ico0 <- meshPolyhedron icoV icoF
  let vaseProf =
        [ (0.36 + 0.18 * sin (pi * fromIntegral i / 20.0) - 0.12 * cos (2.0 * pi * fromIntegral i / 20.0)
          , -0.75 + 1.50 * fromIntegral i / 20.0)
        | i <- [0 .. 20 :: Int]
        ]
  vase0 <- meshRevolve (RevolveSpec True False False) vaseProf (0.0, 2.0 * pi) 40
  starReg <- regionFromPath FillNonZero (AssetFlattenSpec 10)
    (case starProfile2D 6 0.56 0.28 of { [] -> []; (p:ps) -> MoveTo p : map LineTo ps ++ [ClosePath] })
  star0 <- meshExtrude (ExtrudeSpec 1.25 4 True) starReg
  lbl3 <- panelTitle "polyhedron / revolve / extrude" 154.0
  let icoMat = (baseMaterial (withAlpha 0.92 (rgb 0.66 0.76 0.94))) { matShading = Faceted }
      vasMat = (baseMaterial (withAlpha 0.86 (rgb 0.88 0.72 0.74))) { matShading = Gouraud, matTransparency = PerSheetGroup }
      strMat = (baseMaterial (withAlpha 0.92 (rgb 0.94 0.82 0.54))) { matShading = Faceted }
      sc3 = Scene3D
        { sceneMeshes =
            [ MeshNode ico0  (translateMat4 (-1.28, 0.0, 0.05)) icoMat visOnlySil
            , MeshNode vase0 identityMat4                       vasMat bothSil
            , MeshNode star0 (translateMat4 (1.28, 0.0, -0.62)) strMat visOnlySil
            ]
        , sceneCurves     = []
        , sceneWrapped    = []
        , sceneLabels     = []
        , sceneMarkers3d  = []
        , sceneOverlays2d = [lbl3]
        }
      v3 = ViewSpec
        (CameraSpec (0.0, 7.2, 2.5) (0.0, 0.0, 0.12) 32.0 Nothing Nothing Nothing)
        (LightingSpec (1.2, 1.4, 2.2) 0.36 0.64)
        defaultRenderSpec
        Nothing
  p3 <- renderScene v3 vp sc3

  -- Panel 4: instancedMesh 3D swirling vector field + Frenet frame + boundingBox
  arrowProto <- meshCone (ConeSpec (0.0, 0.0, 0.0) 0.075 0.0 0.28 28 2 True 1.0e-4)
  let fieldInsts =
        [ let vx = -y
              vy = x
              vz = 0.45
              mag = sqrt (vx * vx + vy * vy + vz * vz)
              tCol = min 1.0 (mag / 1.5)
              col = (0.15 + 0.78 * tCol, 0.35 + 0.40 * (1.0 - tCol), 0.82 - 0.65 * tCol)
          in (mat4FromPosDirScale (x, y, z) (vx, vy, vz) (0.85 + 0.35 * tCol), Just col)
        | x <- [-0.9, -0.3, 0.3, 0.9]
        , y <- [-0.9, -0.3, 0.3, 0.9]
        , z <- [-0.6, 0.0, 0.6]
        , x * x + y * y > 0.12
        ]
  fieldMesh <- meshInstanced arrowProto fieldInsts
  bb <- meshBounds fieldMesh
  let hCurve = sampleCurve helixCurve (-1.8, 1.8) 96
      (fp, fT, fN, fB) = evalHelixFrame 0.55 (-1.8, 1.8)
      add3 (ax, ay, az) (bx, by, bz) s = (ax + bx * s, ay + by * s, az + bz * s)
      frameLen = 0.55
      mkAxis col dir = CurveNode
        { curveGeometry    = Curve3D [fp, add3 fp dir frameLen] []
        , curveVisible     = strokeSolid col 1.5
        , curveHidden      = Nothing
        , curveEngineering = False
        , curveColors      = Nothing
        , curveMarkers     = [CurveMarker 1.0 (ConeMarker3D 0.045 0.14 col ConeAlignChord)]
        }
      frenetNodes =
        [ mkAxis (rgb 0.82 0.14 0.16) fT
        , mkAxis (rgb 0.08 0.56 0.36) fN
        , mkAxis (rgb 0.14 0.38 0.82) fB
        ]
  lbl4 <- panelTitle "instancedMesh Field + Frenet + BBox" 174.0
  let fldMat = (baseMaterial (rgb 0.85 0.85 0.85)) { matShading = Gouraud }
      bbStroke = strokeDashed (withAlpha 0.55 (rgb 0.45 0.52 0.62)) 0.55 2.5 2.0
      sc4 = Scene3D
        { sceneMeshes = [MeshNode fieldMesh identityMat4 fldMat noSil]
        , sceneCurves =
            CurveNode hCurve (strokeSolid (rgb 0.16 0.20 0.28) 1.15) Nothing False Nothing []
            : frenetNodes ++ bboxWireframe bb bbStroke
        , sceneWrapped    = []
        , sceneLabels     = []
        , sceneMarkers3d  = []
        , sceneOverlays2d = [lbl4]
        }
      v4 = ViewSpec
        (CameraSpec (4.5, 4.3, 2.7) (0.0, 0.0, 0.15) 34.0 Nothing Nothing Nothing)
        (LightingSpec (1.3, 1.4, 2.2) 0.40 0.60)
        defaultRenderSpec
        Nothing
  p4 <- renderScene v4 vp sc4

  let page = vcat
        [ hcat [p1, strutX 10.0, p2]
        , strutY 10.0
        , hcat [p3, strutX 10.0, p4]
        ]
  void (shipoutPdf "review/phase39_solids_field_demo.pdf" (PdfSpec PdfOutlines Nothing) page)
  shipoutSvg "review/phase39_solids_field_demo.svg" page

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  res <- runMathDraw sock buildDemo
  case res of
    Right () -> putStrLn "Rendered review/phase39_solids_field_demo.pdf and .svg"
    Left err -> do
      putStrLn ("Phase39SolidsFieldDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
