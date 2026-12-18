module Main (main, renderPreview) where

import MathDraw.Plain
import System.Directory (createDirectoryIfMissing)
import System.Exit (exitFailure)

fineFlatten :: AssetFlattenSpec
fineFlatten = AssetFlattenSpec 8 0.15

fineTextLayout :: TextLayoutSpec
fineTextLayout = TextLayoutSpec fineFlatten Nothing

mat4FromPosDirScale :: Pt3 -> Vec3 -> Double -> Mat4
mat4FromPosDirScale (px, py, pz) dir s =
  let zAxis@(zx, zy, zz) = vUnit dir
      ref = if abs zz < 0.9 then (0.0, 0.0, 1.0) else (1.0, 0.0, 0.0)
      xAxis@(xx, xy, xz) = vUnit (vCross ref zAxis)
      (yx, yy, yz) = vCross zAxis xAxis
  in [ s * xx, s * xy, s * xz, 0.0
     , s * yx, s * yy, s * yz, 0.0
     , s * zx, s * zy, s * zz, 0.0
     , px,     py,     pz,     1.0
     ]

baseMaterial :: Color -> MaterialSpec
baseMaterial col = defaultMaterial
  |> withBaseColor col
  |> withSpecular 0.20
  |> withTransparency PerFacet
  |> (\m -> m { matCreaseAngleDeg = 35.0 })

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

evalHelixFrame :: Double -> (Double, Double) -> (Pt3, Vec3, Vec3, Vec3)
evalHelixFrame frac (t0, t1) =
  let t = t0 + max 0.0 (min 1.0 frac) * (t1 - t0)
      (p, tanV) = evalWithDeriv helixCurve t
      tVec = vUnit tanV
      eps = 1.0e-4
      (_, tanPrev) = evalWithDeriv helixCurve (t - eps)
      (_, tanNext) = evalWithDeriv helixCurve (t + eps)
      dT = vSub (vUnit tanNext) (vUnit tanPrev)
      nVec = vUnit (vSub dT (vScale (vDot dT tVec) tVec))
      bVec = vUnit (vCross tVec nVec)
  in (p, tVec, nVec, bVec)

bboxWireframe :: (Pt3, Pt3) -> StrokeStyle -> Scene3D
bboxWireframe ((x0, y0, z0), (x1, y1, z1)) st =
  let seg = seg3d st Nothing
  in mconcat
       [ seg (x0, y0, z0) (x1, y0, z0), seg (x1, y0, z0) (x1, y1, z0)
       , seg (x1, y1, z0) (x0, y1, z0), seg (x0, y1, z0) (x0, y0, z0)
       , seg (x0, y0, z1) (x1, y0, z1), seg (x1, y0, z1) (x1, y1, z1)
       , seg (x1, y1, z1) (x0, y1, z1), seg (x0, y1, z1) (x0, y0, z1)
       , seg (x0, y0, z0) (x0, y0, z1), seg (x1, y0, z0) (x1, y0, z1)
       , seg (x1, y1, z0) (x1, y1, z1), seg (x0, y1, z0) (x0, y1, z1)
       ]

-- Crisp top-left 2D panel title overlay so titles never clip at viewport edges.
panelTitle :: String -> Double -> Draw Overlay2DLayer
panelTitle txt w = do
  let titleInk = rgb 0.10 0.16 0.24
  a <- assetText fineTextLayout txt 9.0 titleInk
  pure (Overlay2DLayer Nothing [] [StampedAsset2D 12.0 162.0 w 10.0 a (Just titleInk)])

buildDemo :: Draw ()
buildDemo = do
  let vp = Viewport 210.0 180.0
      visSil = strokeSolid (rgb 0.14 0.18 0.24) 0.85
      hidSil = strokeDashed (withAlpha 0.60 (rgb 0.22 0.28 0.36)) 0.50 2.4 2.0
      bothSil = silBoth visSil hidSil
      visOnlySil = silSolid visSil

  -- Panel 1: Cone (analytical apex normal) + Frustum + tilted conic section curve
  coneObj <- meshCone (ConeSpec (-0.95, 0.0, -0.85) 0.78 0.0 1.75 48 16 True 1.0e-4)
  frusObj <- meshCone (ConeSpec (0.95, 0.0, -0.85) 0.78 0.36 1.65 48 12 True 1.0e-4)
  let coneMat = baseMaterial (withAlpha 0.78 (rgb 0.68 0.80 0.94))
        |> withSpecular 0.26
        |> withTransparency PerSheetGroup
        |> withShading Gouraud
      frusMat = baseMaterial (withAlpha 0.86 (rgb 0.92 0.76 0.60))
        |> withSpecular 0.22
        |> withTransparency PerSheetGroup
        |> withShading Gouraud
      conicEllipse = sampleCurveNum
        (\a ->
          let denom = 1.0 + 0.28 * (0.78 / 1.75) * cos a
              z = (0.0 + 0.28 * (0.78 * 0.90 / 1.75) * cos a) / denom
              r = 0.78 * (0.90 - z) / 1.75 + 0.008
          in (-0.95 + r * cos a, r * sin a, z))
        (0.0, 2.0 * pi)
        96
  lbl1 <- panelTitle "cone & frustum (Analytical Apex)" 166.0
  let sc1 = mconcat
        [ meshNode coneObj coneMat bothSil
        , meshNode frusObj frusMat bothSil
        , curveNode
            conicEllipse
            (strokeSolid (rgb 0.80 0.14 0.18) 1.45)
            (Just (strokeDashed (withAlpha 0.55 (rgb 0.80 0.14 0.18)) 0.95 2.4 2.0))
        , overlayNode lbl1
        ]
      v1 = defaultView
        |> withCamera (CameraSpec (0.1, 6.4, 2.3) (0.0, 0.0, 0.12) 32.0 Nothing Nothing Nothing)
        |> withLighting (LightingSpec (1.3, 1.4, 2.2) 0.36 0.64)
  p1 <- renderScene v1 vp sc1

  -- Panel 2: Smooth circle-to-square-to-circle Loft + svgPath emblem centered on front face
  loftObj <- meshLoft (LoftSpec 40 8 True True)
    [ loftSection (-0.95) 0.86 1.0
    , loftSection (-0.25) 0.74 0.52
    , loftSection ( 0.40) 0.68 0.45
    , loftSection ( 1.00) 0.84 1.0
    ]
  badgeSvg <- assetSvgPath fineFlatten
    "M50 8 L63 36 L94 40 L71 61 L77 92 L50 76 L23 92 L29 61 L6 40 L37 36 Z"
    (Just (rgb 0.88 0.20 0.22))
    (Just (strokeSolid (rgb 0.98 0.92 0.42) 3.0))
  wrappedLoft <- wrapOnto
    loftObj
    (UVRect 0.02 0.26 0.28 0.72)
    (WrapSpec 0.02 0.05)
    defaultWrapStyle
    (WrapAsset badgeSvg)
  lbl2 <- panelTitle "loft + SurfaceInstance wrapWith" 160.0
  let loftMat = baseMaterial (withAlpha 0.86 (rgb 0.76 0.86 0.84))
        |> withSpecular 0.26
        |> withTransparency PerSheetGroup
        |> withShading Gouraud
      sc2 = mconcat
        [ meshNode loftObj loftMat bothSil
        , wrappedNode wrappedLoft
        , overlayNode lbl2
        ]
      v2 = defaultView
        |> withCamera (CameraSpec (3.6, 3.8, 2.0) (0.0, 0.0, 0.14) 32.0 Nothing Nothing Nothing)
        |> withLighting (LightingSpec (1.4, 1.2, 2.2) 0.36 0.64)
  p2 <- renderScene v2 vp sc2

  -- Panel 3: polyhedron (icosahedron) + revolve (vase) + extrude (star prism)
  let (icoV, icoF) = icosahedronData
  ico0 <- meshPolyhedron icoV icoF
  let vaseProf =
        [ (0.36 + 0.18 * sin (pi * fromIntegral i / 20.0) - 0.12 * cos (2.0 * pi * fromIntegral i / 20.0)
          , -0.75 + 1.50 * fromIntegral i / 20.0)
        | i <- [0 .. 20 :: Int]
        ]
  vase0 <- meshRevolve defaultRevolve vaseProf (0.0, 2.0 * pi) 40
  starReg <- regionFromRings FillNonZero [starProfile2D 6 0.56 0.28]
  star0 <- meshRegion (Just (ExtrudeSpec 1.25 4 True)) starReg
  lbl3 <- panelTitle "polyhedron / revolve / extrude" 154.0
  let icoMat = baseMaterial (withAlpha 0.92 (rgb 0.66 0.76 0.94)) |> withShading Faceted
      vasMat = baseMaterial (withAlpha 0.86 (rgb 0.88 0.72 0.74))
        |> withShading Gouraud
        |> withTransparency PerSheetGroup
      strMat = baseMaterial (withAlpha 0.92 (rgb 0.94 0.82 0.54)) |> withShading Faceted
      sc3 = mconcat
        [ meshNodeAt (matTranslate (-1.28, 0.0, 0.05)) ico0 icoMat visOnlySil
        , meshNode vase0 vasMat bothSil
        , meshNodeAt (matTranslate (1.28, 0.0, -0.62)) star0 strMat visOnlySil
        , overlayNode lbl3
        ]
      v3 = defaultView
        |> withCamera (CameraSpec (0.0, 7.2, 2.5) (0.0, 0.0, 0.12) 32.0 Nothing Nothing Nothing)
        |> withLighting (LightingSpec (1.2, 1.4, 2.2) 0.36 0.64)
  p3 <- renderScene v3 vp sc3

  -- Panel 4: instancedMesh 3D swirling vector field + Frenet frame + boundingBox
  arrowProto <- meshCone (ConeSpec (0.0, 0.0, 0.0) 0.075 0.0 0.28 28 2 True 1.0e-4)
  let fieldInsts =
        [ let vx = -y
              vy = x
              vz = 0.45
              mag = vNorm (vx, vy, vz)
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
      frameLen = 0.55
      mkAxis col dir = CurveNode
        { curveGeometry    = Curve3D [fp, vAdd fp (vScale frameLen dir)] []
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
  let fldMat = baseMaterial (rgb 0.85 0.85 0.85) |> withShading Gouraud
      bbStroke = strokeDashed (withAlpha 0.55 (rgb 0.45 0.52 0.62)) 0.55 2.5 2.0
      sc4 = mconcat
        [ meshNode fieldMesh fldMat noSilhouette
        , curveNode hCurve (strokeSolid (rgb 0.16 0.20 0.28) 1.15) Nothing
        , mempty { sceneCurves = frenetNodes }
        , bboxWireframe bb bbStroke
        , overlayNode lbl4
        ]
      v4 = defaultView
        |> withCamera (CameraSpec (4.5, 4.3, 2.7) (0.0, 0.0, 0.15) 34.0 Nothing Nothing Nothing)
        |> withLighting (LightingSpec (1.3, 1.4, 2.2) 0.40 0.60)
  p4 <- renderScene v4 vp sc4

  let page = grid2D 10.0 10.0 [[p1, p2], [p3, p4]]
  shipoutPdf "review/phase39_solids_field_demo.pdf" Nothing page
  shipoutSvg "review/phase39_solids_field_demo.svg" page

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  res <- runMathDrawDefault buildDemo
  case res of
    Right () -> putStrLn "Rendered review/phase39_solids_field_demo.pdf and .svg"
    Left err -> do
      putStrLn ("Phase39SolidsFieldDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
