module Main (main, renderPreview) where

import System.Exit (exitFailure)
import MathDraw.Core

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

panelTitle :: String -> String -> Draw Scene3D
panelTitle mainTxt subTxt = do
  aMain <- textLayout mainTxt 9.0
  aSub  <- textLayout subTxt 7.2
  let wMain = 9.5 * assetWidthPt aMain / max 1.0e-3 (assetHeightPt aMain)
      wSub  = 7.4 * assetWidthPt aSub / max 1.0e-3 (assetHeightPt aSub)
  return $ overlay2d $ Overlay2DLayer Nothing []
    [ stampAsset2d 12.0 174.0 (min 200.0 wMain) 9.5 (Just (rgb 0.10 0.16 0.24)) aMain
    , stampAsset2d 12.0 162.0 (min 200.0 wSub) 7.4 (Just (rgb 0.36 0.42 0.50)) aSub
    ]

buildDemo :: Draw ()
buildDemo = do
  let vp = viewport 225.0 195.0
      visSil = strokeSolid (rgb 0.14 0.18 0.24) 0.78
      hidSil = strokeDashed (rgb 0.22 0.28 0.36 |> withAlpha 0.45) 0.48 2.4 2.0
      bbStroke = strokeDashed (rgb 0.46 0.54 0.64 |> withAlpha 0.48) 0.50 2.5 2.0

  -- Panel 1: External Wavefront .obj (Trefoil Torus Knot with explicit vn normals)
  knotObj <- importObj "assets/meshes/trefoil_knot.obj"
  knotBB  <- boundingBox knotObj
  t1      <- panelTitle "importObj (Wavefront .obj)" "trefoil_knot.obj + Gouraud + BBox"
  let knotMat = defaultMaterial
        { matBaseColor = rgb 0.46 0.72 0.90 |> withAlpha 0.92
        , matSpecular = 0.30
        , matTransparency = PerSheetGroup
        , matShading = Gouraud
        }
      sc1 = (
        (knotObj |> meshNode |> material knotMat |> silhouette visSil |> hiddenSilhouette hidSil)
        <> bboxWireframe knotBB bbStroke
        <> t1
        ) |> lighting (LightingSpec (1.4, 1.3, 2.4) 0.38 0.62)
        |> camera (CameraSpec (3.4, 3.6, 2.5) (0.0, 0.0, 0.12) 34.0 Nothing)
  p1 <- renderWith defaultRender vp sc1

  -- Panel 2: External Binary .stl (10-Tooth Spur Gear with crease-angle smooth normals)
  gearStl <- importMesh3d "assets/meshes/bevel_gear.stl" (defaultMeshImport { importCreaseAngleDeg = 35.0 })
  gearBB  <- boundingBox gearStl
  t2      <- panelTitle "importStl (Binary .stl)" "bevel_gear.stl + 35 deg crease normals"
  let gearMat = defaultMaterial
        { matBaseColor = rgb 0.88 0.74 0.54 |> withAlpha 0.90
        , matSpecular = 0.26
        , matTransparency = PerSheetGroup
        , matShading = Gouraud
        }
      sc2 = (
        (gearStl |> meshNode |> material gearMat |> silhouette visSil |> hiddenSilhouette hidSil)
        <> bboxWireframe gearBB bbStroke
        <> t2
        ) |> lighting (LightingSpec (1.3, 1.5, 2.4) 0.38 0.62)
        |> camera (CameraSpec (3.2, 3.3, 2.6) (0.0, 0.0, 0.10) 34.0 Nothing)
  p2 <- renderWith defaultRender vp sc2

  let page = p1 ||| strutX 12.0 ||| p2
  outputPdf "review/phase39_mesh_import_demo.pdf" page
  outputSvg "review/phase39_mesh_import_demo.svg" page

renderPreview :: IO ()
renderPreview = do
  res <- runMathDrawDefault buildDemo
  case res of
    Right () -> putStrLn "Rendered review/phase39_mesh_import_demo.pdf and .svg"
    Left err -> do
      putStrLn ("Phase39MeshImportDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
