module Main (main, renderPreview) where

import System.Exit (exitFailure)
import MathDraw.Core
import MathDraw.Core.Dual (Dual, constD)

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

bboxWireframe :: (Pt3, Pt3) -> StrokeStyle -> Scene3D
bboxWireframe ((x0, y0, z0), (x1, y1, z1)) st =
  let seg a b = stroke3d st Nothing (segment3d a b)
  in mconcat
      [ seg (x0, y0, z0) (x1, y0, z0), seg (x1, y0, z0) (x1, y1, z0)
      , seg (x1, y1, z0) (x0, y1, z0), seg (x0, y1, z0) (x0, y0, z0)
      , seg (x0, y0, z1) (x1, y0, z1), seg (x1, y0, z1) (x1, y1, z1)
      , seg (x1, y1, z1) (x0, y1, z1), seg (x0, y1, z1) (x0, y0, z1)
      , seg (x0, y0, z0) (x0, y0, z1), seg (x1, y0, z0) (x1, y0, z1)
      , seg (x1, y1, z0) (x1, y1, z1), seg (x0, y1, z0) (x0, y1, z1)
      ]

-- Crisp top-left 2D panel title overlay so titles never clip at viewport edges.
panelTitle :: String -> Double -> Draw Scene3D
panelTitle txt w = do
  a <- textLayout txt 9.0
  return $ overlay2d $ Overlay2DLayer Nothing []
    [stampAsset2d 12.0 162.0 w 10.0 (Just (rgb 0.10 0.16 0.24)) a]

buildDemo :: Draw ()
buildDemo = do
  let vp = viewport 210.0 180.0
      visSil = strokeSolid (rgb 0.14 0.18 0.24) 0.85
      hidSil = strokeDashed (rgb 0.22 0.28 0.36 |> withAlpha 0.60) 0.50 2.4 2.0

  -- Panel 1: Cone (analytical apex normal) + Frustum + tilted conic section curve
  coneObj <- cone defaultCone { coneCenter = (-0.95, 0.0, -0.85), coneBottomRadius = 0.78, coneTopRadius = 0.0, coneHeight = 1.75, coneUSegs = 48, coneVSegs = 16 }
  frusObj <- cone defaultCone { coneCenter = (0.95, 0.0, -0.85), coneBottomRadius = 0.78, coneTopRadius = 0.36, coneHeight = 1.65, coneUSegs = 48, coneVSegs = 12 }
  let coneMat = defaultMaterial
        { matBaseColor = rgb 0.68 0.80 0.94 |> withAlpha 0.78
        , matSpecular = 0.26
        , matTransparency = PerSheetGroup
        , matShading = Gouraud
        }
      frusMat = defaultMaterial
        { matBaseColor = rgb 0.92 0.76 0.60 |> withAlpha 0.86
        , matSpecular = 0.22
        , matTransparency = PerSheetGroup
        , matShading = Gouraud
        }
      conicEllipse = curve3dFromPts
        [ let a = 2.0 * pi * fromIntegral i / 96.0
              denom = 1.0 + 0.28 * (0.78 / 1.75) * cos a
              z = (0.0 + 0.28 * (0.78 * 0.90 / 1.75) * cos a) / denom
              r = 0.78 * (0.90 - z) / 1.75 + 0.008
          in (-0.95 + r * cos a, r * sin a, z)
        | i <- [0 .. 96 :: Int]
        ]
  lbl1 <- panelTitle "cone & frustum (Analytical Apex)" 166.0
  let sc1 = (
        (coneObj |> meshNode |> material coneMat |> silhouette visSil |> hiddenSilhouette hidSil)
        <> (frusObj |> meshNode |> material frusMat |> silhouette visSil |> hiddenSilhouette hidSil)
        <> stroke3d (strokeSolid (rgb 0.80 0.14 0.18) 1.45)
                    (Just (strokeDashed (rgb 0.80 0.14 0.18 |> withAlpha 0.55) 0.95 2.4 2.0))
                    conicEllipse
        <> lbl1
        ) |> lighting (LightingSpec (1.3, 1.4, 2.2) 0.36 0.64)
        |> camera (CameraSpec (0.1, 6.4, 2.3) (0.0, 0.0, 0.12) 32.0 Nothing)
  p1 <- renderWith defaultRender vp sc1

  -- Panel 2: Smooth circle-to-square-to-circle Loft + svgPath emblem centered on front face
  loftObj <- loft defaultLoft { loftVSubdivs = 8, loftSmoothV = True }
    [ loftSection (-0.95) 0.86 1.0
    , loftSection (-0.25) 0.74 0.52
    , loftSection ( 0.40) 0.68 0.45
    , loftSection ( 1.00) 0.84 1.0
    ]
  badgeSvg <- svgPath
    "M50 8 L63 36 L94 40 L71 61 L77 92 L50 76 L23 92 L29 61 L6 40 L37 36 Z"
    (Just (rgb 0.88 0.20 0.22))
    (Just (strokeSolid (rgb 0.98 0.92 0.42) 3.0))
  wrappedLoft <- wrapWith
    loftObj
    (uvRect (0.02, 0.26) (0.28, 0.72))
    (WrapSpec 0.02 0.05)
    defaultWrapStyle
    (WrapAsset badgeSvg)
  lbl2 <- panelTitle "loft + ParametricHost wrapWith" 160.0
  let loftMat = defaultMaterial
        { matBaseColor = rgb 0.76 0.86 0.84 |> withAlpha 0.86
        , matSpecular = 0.26
        , matTransparency = PerSheetGroup
        , matShading = Gouraud
        }
      sc2 = (
        (loftObj |> meshNode |> material loftMat |> silhouette visSil |> hiddenSilhouette hidSil)
        <> wrappedNode wrappedLoft
        <> lbl2
        ) |> lighting (LightingSpec (1.4, 1.2, 2.2) 0.36 0.64)
        |> camera (CameraSpec (3.6, 3.8, 2.0) (0.0, 0.0, 0.14) 32.0 Nothing)
  p2 <- renderWith defaultRender vp sc2

  -- Panel 3: polyhedron (icosahedron) + revolve (vase) + extrude (star prism)
  let (icoV, icoF) = icosahedronData
  ico0 <- polyhedron icoV icoF
  let ico = translate3d (-1.28, 0.0, 0.05) ico0
  let vaseProf =
        [ (0.36 + 0.18 * sin (pi * fromIntegral i / 20.0) - 0.12 * cos (2.0 * pi * fromIntegral i / 20.0)
          , -0.75 + 1.50 * fromIntegral i / 20.0)
        | i <- [0 .. 20 :: Int]
        ]
  vase0 <- revolve vaseProf (0.0, 2.0 * pi) 40
  let vase = translate3d (0.0, 0.0, 0.0) vase0
  star0 <- extrude defaultExtrude { extrudeHeight = 1.25, extrudeVSegs = 4 } (simpleRegion (starProfile2D 6 0.56 0.28))
  let star = translate3d (1.28, 0.0, -0.62) star0
  lbl3 <- panelTitle "polyhedron / revolve / extrude" 154.0
  let icoMat = defaultMaterial { matBaseColor = rgb 0.66 0.76 0.94 |> withAlpha 0.92, matShading = Faceted }
      vasMat = defaultMaterial { matBaseColor = rgb 0.88 0.72 0.74 |> withAlpha 0.86, matShading = Gouraud, matTransparency = PerSheetGroup }
      strMat = defaultMaterial { matBaseColor = rgb 0.94 0.82 0.54 |> withAlpha 0.92, matShading = Faceted }
      sc3 = (
        (ico  |> meshNode |> material icoMat |> silhouette visSil)
        <> (vase |> meshNode |> material vasMat |> silhouette visSil |> hiddenSilhouette hidSil)
        <> (star |> meshNode |> material strMat |> silhouette visSil)
        <> lbl3
        ) |> lighting (LightingSpec (1.2, 1.4, 2.2) 0.36 0.64)
        |> camera (CameraSpec (0.0, 7.2, 2.5) (0.0, 0.0, 0.12) 32.0 Nothing)
  p3 <- renderWith defaultRender vp sc3

  -- Panel 4: instancedMesh 3D swirling vector field + Frenet frame + boundingBox
  arrowProto <- cone defaultCone { coneCenter = (0.0, 0.0, 0.0), coneBottomRadius = 0.075, coneTopRadius = 0.0, coneHeight = 0.28, coneUSegs = 28, coneVSegs = 2 }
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
  fieldMesh <- instancedMesh arrowProto fieldInsts
  bb <- boundingBox fieldMesh
  let hCurve = curve3d helixCurve (-1.8, 1.8) 96
      (fp, fT, fN, fB) = evalCurveFrame 0.55 hCurve
      add3 (ax, ay, az) (bx, by, bz) s = (ax + bx * s, ay + by * s, az + bz * s)
      frameLen = 0.55
      frenetScene =
        (stroke3d (strokeSolid (rgb 0.82 0.14 0.16) 1.5) Nothing (segment3d fp (add3 fp fT frameLen))
          |> endMarker (ConeMarker3D 0.045 0.14 (rgb 0.82 0.14 0.16)))
        <> (stroke3d (strokeSolid (rgb 0.08 0.56 0.36) 1.5) Nothing (segment3d fp (add3 fp fN frameLen))
          |> endMarker (ConeMarker3D 0.045 0.14 (rgb 0.08 0.56 0.36)))
        <> (stroke3d (strokeSolid (rgb 0.14 0.38 0.82) 1.5) Nothing (segment3d fp (add3 fp fB frameLen))
          |> endMarker (ConeMarker3D 0.045 0.14 (rgb 0.14 0.38 0.82)))
  lbl4 <- panelTitle "instancedMesh Field + Frenet + BBox" 174.0
  let fldMat = defaultMaterial { matBaseColor = rgb 0.85 0.85 0.85, matShading = Gouraud }
      bbStroke = strokeDashed (rgb 0.45 0.52 0.62 |> withAlpha 0.55) 0.55 2.5 2.0
      sc4 = (
        (fieldMesh |> meshNode |> material fldMat)
        <> stroke3d (strokeSolid (rgb 0.16 0.20 0.28) 1.15) Nothing hCurve
        <> frenetScene
        <> bboxWireframe bb bbStroke
        <> lbl4
        ) |> lighting (LightingSpec (1.3, 1.4, 2.2) 0.40 0.60)
        |> camera (CameraSpec (4.5, 4.3, 2.7) (0.0, 0.0, 0.15) 34.0 Nothing)
  p4 <- renderWith defaultRender vp sc4

  let page = (p1 ||| strutX 10.0 ||| p2) === strutY 10.0 === (p3 ||| strutX 10.0 ||| p4)
  outputPdf "review/phase39_solids_field_demo.pdf" page
  outputSvg "review/phase39_solids_field_demo.svg" page

renderPreview :: IO ()
renderPreview = do
  res <- runMathDrawDefault buildDemo
  case res of
    Right () -> putStrLn "Rendered review/phase39_solids_field_demo.pdf and .svg"
    Left err -> do
      putStrLn ("Phase39SolidsFieldDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
