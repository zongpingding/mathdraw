module Main (main) where

import Control.Monad (void)
import Data.Maybe (fromMaybe)
import MathDraw.Core
import MathDraw.Core.Dual (Dual, constD, evalWithDeriv)
import System.Directory (createDirectoryIfMissing)
import System.Environment (lookupEnv)
import System.Exit (die)

identityMat4 :: Mat4
identityMat4 =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , 0.0, 0.0, 0.0, 1.0
  ]

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

cobalt :: Color
cobalt = rgb 0.18 0.42 0.72

defaultTextLayout :: TextSpec
defaultTextLayout = TextSpec (FontSpec BundledFont 0 []) (ShapingSpec [] Nothing Nothing Nothing) 10

defaultLightingSpec :: LightingSpec
defaultLightingSpec = LightingSpec (1.2, 1.4, 2.2) 0.36 0.64

defaultRenderSpec :: RenderSpec
defaultRenderSpec = RenderSpec HiddenLine OpaqueOnly Nothing Nothing

sampleCurve :: (Dual -> (Dual, Dual, Dual)) -> (Double, Double) -> Int -> Curve3D
sampleCurve f (t0, t1) n =
  let pairs =
        [ evalWithDeriv f (t0 + (t1 - t0) * fromIntegral i / fromIntegral n)
        | i <- [0 .. n]
        ]
  in Curve3D (map fst pairs) (map snd pairs)

title :: String -> Draw Overlay2DLayer
title txt = do
  let ink = rgb 0.10 0.16 0.24
  a <- shapeText (defaultTextLayout { textSizePt = 9.0 }) txt >>= assetGlyphRun ink
  let (aw, ah) = assetSizePt a
      w = 9.0 * aw / ah
      label = StampedAsset2D ((200.0 - w) / 2.0) 153.0 w 9.0 a (Just ink)
  pure (Overlay2DLayer Nothing FillNonZero 1.0 [OverlayStamp (label)])

panel :: String -> Mesh3D -> Bool -> Double -> Draw Box2D
panel label obj grid zoom = do
  heading <- title label
  let ink = rgb 0.08 0.17 0.30
      edges = if grid then Just (StrokeStyle ink 0.3 [] JoinRound CapRound 4) else Nothing
      mat = MaterialSpec
        { matBaseColor      = cobalt
        , matBackColor      = Nothing
        , matSpecular       = 0.20
        , matShininess      = 24.0
        , matCreaseAngleDeg = 5.0
        , matCelBands       = Nothing
        , matMeshEdge       = fmap TriangleEdges edges
        , matTransparency   = PerFacet
        , matShading        = Gouraud
        }
      sil = SilhouetteSpec (Just (StrokeStyle ink 1.0 [] JoinRound CapRound 4)) Nothing
      z = if zoom < 1.0 then 1.8 else 1.07
      cam = CameraSpec (4.0, -5.0, z + 1.1) (0.0, 0.0, z) 35.0 (Just zoom) Nothing Nothing
      scene = mempty
        { sceneMeshes     = [MeshNode obj identityMat4 mat sil]
        , sceneOverlays2d = [heading]
        }
      view = ViewSpec cam defaultLightingSpec defaultRenderSpec Nothing
  renderScene view (Viewport 200.0 170.0) scene

row :: Int -> Draw Box2D
row n = do
  solid <- meshCone (ConeSpec (0.0, 0.0, 0.0) 1.0 0.0 2.0 n 3 True 1.0e-4)
  wall <- meshRevolve (RevolveSpec True False False) [(1.0, 0.0), (0.0, 2.0)] (-pi, pi) n
  let suffix = "  /  " ++ show n
  a <- panel ("Cone" ++ suffix) solid False 1.5
  b <- panel ("Revolve" ++ suffix) wall False 1.5
  c <- panel "Apex detail" wall False 0.39
  d <- panel "Explicit mesh" solid True 1.5
  pure (hcat [a, b, c, d])

construction :: Draw Box2D
construction = do
  let n = 8 :: Int
      ring = sampleCurve (\t -> (cos t, sin t, constD 0.0)) (0.0, 2.0 * pi) n
      square = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
  spun <- meshRevolve (RevolveSpec True False False) [(1.0, 0.0), (0.0, 2.0)] (0.0, 2.0 * pi) n
  lofted <- meshLoft (LoftSpec n 1 True False) [curvePoints ring, [(0.0, 0.0, 2.0)]]
  swept <- meshSweep (SweepSpec True Nothing 1.0e-4) (OpenProfile [(-1.0, -2.0), (0.0, 0.0)]) ring
  sqReg <- regionFromPath FillNonZero (AssetFlattenSpec 10)
    (case square of { [] -> []; (p:ps) -> MoveTo p : map LineTo ps ++ [ClosePath] })
  prism <- meshExtrude (ExtrudeSpec 2.0 1 True) sqReg
  a <- panel "Revolve" spun False 1.5
  b <- panel "Loft to point" lofted False 1.5
  c <- panel "Circular sweep" swept False 1.5
  d <- panel "Extrude / prism" prism False 2.0
  pure (hcat [a, b, c, d])

example :: Draw ()
example = do
  low <- row 8
  high <- row 48
  methods <- construction
  let page = vcat [low, high, methods]
  void (shipoutPdf "review/revolution_edges.pdf" (PdfSpec PdfOutlines Nothing) page)
  shipoutSvg "review/revolution_edges.svg" page

main :: IO ()
main = do
  createDirectoryIfMissing True "review"
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  runMathDraw sock example >>= either (die . show) pure
