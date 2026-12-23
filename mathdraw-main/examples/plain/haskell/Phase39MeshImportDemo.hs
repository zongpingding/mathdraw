module Main (main, renderPreview) where

import MathDraw.Plain
import System.Directory (createDirectoryIfMissing)
import System.Exit (exitFailure)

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

panelTitle :: String -> String -> Draw Overlay2DLayer
panelTitle mainTxt subTxt = do
  let inkMain = rgb 0.10 0.16 0.24
      inkSub  = rgb 0.36 0.42 0.50
  aMain <- assetText (defaultTextSpec { textSizePt = 9.0 }) inkMain mainTxt
  aSub  <- assetText (defaultTextSpec { textSizePt = 7.2 }) inkSub subTxt
  let (mw, mh) = assetSizePt aMain
      (sw, sh) = assetSizePt aSub
      wMain = 9.5 * mw / max 1.0e-3 mh
      wSub  = 7.4 * sw / max 1.0e-3 sh
  pure $ Overlay2DLayer Nothing FillNonZero 1.0 (map OverlayStamp
    [ StampedAsset2D 12.0 174.0 (min 200.0 wMain) 9.5 aMain (Just inkMain)
    , StampedAsset2D 12.0 162.0 (min 200.0 wSub) 7.4 aSub (Just inkSub)
    ])

buildDemo :: Draw ()
buildDemo = do
  let vp = Viewport 225.0 195.0
      visSil = strokeSolid (rgb 0.14 0.18 0.24) 0.78
      hidSil = strokeDashed (withAlpha 0.45 (rgb 0.22 0.28 0.36)) 0.48 2.4 2.0
      bothSil = silBoth visSil hidSil
      bbStroke = strokeDashed (withAlpha 0.48 (rgb 0.46 0.54 0.64)) 0.50 2.5 2.0
      importSpec = defaultMeshImport { importNormalizeUnit = True }

  -- Panel 1: External Wavefront .obj (Trefoil Torus Knot with explicit vn normals)
  knotObj <- meshImport importSpec "assets/meshes/trefoil_knot.obj"
  knotBB  <- meshBounds knotObj
  t1      <- panelTitle "importObj (Wavefront .obj)" "trefoil_knot.obj + Gouraud + BBox"
  let knotMat = defaultMaterial
        |> withBaseColor (withAlpha 0.92 (rgb 0.46 0.72 0.90))
        |> withSpecular 0.30
        |> withShading Gouraud
        |> (\m -> m { matCreaseAngleDeg = 30.0 })
      sc1 = mconcat
        [ meshNode knotObj knotMat bothSil
        , bboxWireframe knotBB bbStroke
        , overlayNode t1
        ]
      view1 = defaultView
        |> withCamera (CameraSpec (3.4, 3.6, 2.5) (0.0, 0.0, 0.12) 34.0 Nothing Nothing Nothing)
        |> withLighting (LightingSpec (1.4, 1.3, 2.4) 0.38 0.62)
  p1 <- renderScene view1 vp sc1

  -- Panel 2: External Binary .stl (10-Tooth Spur Gear with crease-angle smooth normals)
  gearStl <- meshImport importSpec "assets/meshes/bevel_gear.stl"
  gearBB  <- meshBounds gearStl
  t2      <- panelTitle "importStl (Binary .stl)" "bevel_gear.stl + 35 deg crease normals"
  let gearMat = knotMat
        |> withBaseColor (withAlpha 0.90 (rgb 0.88 0.74 0.54))
        |> withSpecular 0.26
      sc2 = mconcat
        [ meshNode gearStl gearMat bothSil
        , bboxWireframe gearBB bbStroke
        , overlayNode t2
        ]
      view2 = defaultView
        |> withCamera (CameraSpec (3.2, 3.3, 2.6) (0.0, 0.0, 0.10) 34.0 Nothing Nothing Nothing)
        |> withLighting (LightingSpec (1.3, 1.5, 2.4) 0.38 0.62)
  p2 <- renderScene view2 vp sc2

  let page = hcatSep 12.0 [p1, p2]
  pdf "review/phase39_mesh_import_demo.pdf" page
  shipoutSvg "review/phase39_mesh_import_demo.svg" page

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  res <- runMathDrawDefault buildDemo
  case res of
    Right () -> putStrLn "Rendered review/phase39_mesh_import_demo.pdf and .svg"
    Left err -> do
      putStrLn ("Phase39MeshImportDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
