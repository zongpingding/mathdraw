module Main (main, renderPreview) where

import Control.Monad (void)
import Data.Maybe (fromMaybe)
import MathDraw.Core
import System.Directory (createDirectoryIfMissing)
import System.Environment (lookupEnv)
import System.Exit (exitFailure)

idMat4 :: Mat4
idMat4 =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , 0.0, 0.0, 0.0, 1.0
  ]

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

withAlpha :: Double -> Color -> Color
withAlpha a (Color r g b _) = Color r g b a

strokeSolid :: Color -> Double -> StrokeStyle
strokeSolid col w = StrokeStyle col w [] JoinRound CapRound 4

strokeDashed :: Color -> Double -> Double -> Double -> StrokeStyle
strokeDashed col w onPt offPt = StrokeStyle col w [onPt, offPt] JoinRound CapRound 4

defaultTextSpec :: TextSpec
defaultTextSpec = TextSpec (FontSpec BundledFont 0 []) (ShapingSpec [] Nothing Nothing Nothing) 10

defaultRender :: RenderSpec
defaultRender = RenderSpec HiddenLine OpaqueOnly Nothing Nothing

bboxWireframe :: (Pt3, Pt3) -> StrokeStyle -> [CurveNode]
bboxWireframe ((x0, y0, z0), (x1, y1, z1)) st =
  let seg a b = CurveNode (Curve3D [a, b] []) st Nothing False Nothing []
  in [ seg (x0, y0, z0) (x1, y0, z0), seg (x1, y0, z0) (x1, y1, z0)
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
  aMain <- shapeText (defaultTextSpec { textSizePt = 9.0 }) mainTxt >>= assetGlyphRun inkMain
  aSub  <- shapeText (defaultTextSpec { textSizePt = 7.2 }) subTxt >>= assetGlyphRun inkSub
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
      bothSil = SilhouetteSpec (Just visSil) (Just hidSil)
      bbStroke = strokeDashed (withAlpha 0.48 (rgb 0.46 0.54 0.64)) 0.50 2.5 2.0
      importSpec = MeshImportSpec 35.0 False True

  -- Panel 1: External Wavefront .obj (Trefoil Torus Knot with explicit vn normals)
  knotObj <- meshImport importSpec "assets/meshes/trefoil_knot.obj"
  knotBB  <- meshBounds knotObj
  t1      <- panelTitle "importObj (Wavefront .obj)" "trefoil_knot.obj + Gouraud + BBox"
  let knotMat = MaterialSpec
        { matBaseColor      = withAlpha 0.92 (rgb 0.46 0.72 0.90)
        , matBackColor      = Nothing
        , matSpecular       = 0.30
        , matShininess      = 24.0
        , matCreaseAngleDeg = 30.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      sc1 = mempty
        { sceneMeshes     = [MeshNode knotObj idMat4 knotMat bothSil]
        , sceneCurves     = bboxWireframe knotBB bbStroke
        , sceneOverlays2d = [t1]
        }
      view1 = ViewSpec
        (CameraSpec (3.4, 3.6, 2.5) (0.0, 0.0, 0.12) 34.0 Nothing Nothing Nothing)
        (LightingSpec (1.4, 1.3, 2.4) 0.38 0.62)
        defaultRender
        Nothing
  p1 <- renderScene view1 vp sc1

  -- Panel 2: External Binary .stl (10-Tooth Spur Gear with crease-angle smooth normals)
  gearStl <- meshImport importSpec "assets/meshes/bevel_gear.stl"
  gearBB  <- meshBounds gearStl
  t2      <- panelTitle "importStl (Binary .stl)" "bevel_gear.stl + 35 deg crease normals"
  let gearMat = knotMat
        { matBaseColor = withAlpha 0.90 (rgb 0.88 0.74 0.54)
        , matSpecular  = 0.26
        }
      sc2 = mempty
        { sceneMeshes     = [MeshNode gearStl idMat4 gearMat bothSil]
        , sceneCurves     = bboxWireframe gearBB bbStroke
        , sceneOverlays2d = [t2]
        }
      view2 = ViewSpec
        (CameraSpec (3.2, 3.3, 2.6) (0.0, 0.0, 0.10) 34.0 Nothing Nothing Nothing)
        (LightingSpec (1.3, 1.5, 2.4) 0.38 0.62)
        defaultRender
        Nothing
  p2 <- renderScene view2 vp sc2

  let page = hcat [p1, strutX 12.0, p2]
  void (shipoutPdf "review/phase39_mesh_import_demo.pdf" (PdfSpec PdfOutlines Nothing) page)
  shipoutSvg "review/phase39_mesh_import_demo.svg" page

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  res <- runMathDraw sock buildDemo
  case res of
    Right () -> putStrLn "Rendered review/phase39_mesh_import_demo.pdf and .svg"
    Left err -> do
      putStrLn ("Phase39MeshImportDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
