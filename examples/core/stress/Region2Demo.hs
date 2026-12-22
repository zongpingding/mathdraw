-- =========================================================================
-- Stress Figure 11: Region2 2D/3D Showcase (Pure MathDraw.Core)
--   1. 2D Booleans (Union/Intersect/Difference/Xor) & Point Classification
--   2. Scalar Field Sublevel + Glyph Cutout + Masked Raster Heatmap
--   3. WrapRegion (Island-in-Hole + Satellite) onto Curved 3D Cylinder
--   4. 4-Level Island-in-Hole + Satellite Watertight 3D Extrusion
--   5. 3D Boolean CSG (Union + Difference) on Island-in-Hole Solid
--   6. Scalar Field + Glyph Stencil 3D Solid & Projected Shadow
-- =========================================================================
module Region2Demo (buildScene) where

import qualified Data.ByteString as BS
import qualified Data.ByteString.Builder as BSB
import qualified Data.ByteString.Lazy as BL
import Data.Word (Word8)
import MathDraw.Core

panelW :: Double
panelW = 190.0

panelH :: Double
panelH = 190.0

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

rgba :: Double -> Double -> Double -> Double -> Color
rgba = Color

strokeSolid :: Color -> Double -> StrokeStyle
strokeSolid c w = StrokeStyle c w [] JoinRound CapRound 4

noSil :: SilhouetteSpec
noSil = SilhouetteSpec Nothing Nothing

matIdent :: Mat4
matIdent =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , 0.0, 0.0, 0.0, 1.0
  ]

matTrans :: (Double, Double, Double) -> Mat4
matTrans (tx, ty, tz) =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , tx,  ty,  tz,  1.0
  ]

flatSpec :: AssetFlattenSpec
flatSpec = AssetFlattenSpec 10

textSpec :: TextSpec
textSpec = TextSpec (FontSpec BundledFont 0 []) (ShapingSpec [] Nothing Nothing Nothing) 10

baseMat :: Color -> ShadingMode -> MaterialSpec
baseMat col sh = MaterialSpec
  { matBaseColor      = col
  , matBackColor      = Nothing
  , matSpecular       = 0.25
  , matShininess      = 24.0
  , matCreaseAngleDeg = 32.0
  , matCelBands       = Nothing
  , matMeshEdge       = Nothing
  , matTransparency   = PerSheetGroup
  , matShading        = sh
  }

mkView :: Pt3 -> Pt3 -> Double -> ViewSpec
mkView eye tgt orthoH = ViewSpec
  { viewCamera   = CameraSpec eye tgt 35.0 (Just orthoH) Nothing Nothing
  , viewLighting = LightingSpec (0.5, -0.6, 0.8) 0.35 0.65
  , viewRender   = RenderSpec HiddenLine HiddenLine Nothing Nothing
  , viewTuning   = Nothing
  }

rectCmds :: Pt2 -> Pt2 -> [PathCmd]
rectCmds (x0, y0) (x1, y1) =
  [MoveTo (x0, y0), LineTo (x1, y0), LineTo (x1, y1), LineTo (x0, y1), ClosePath]

diskCmds :: Pt2 -> Double -> Int -> [PathCmd]
diskCmds (cx, cy) r n =
  let pts = [ (cx + r * cos a, cy + r * sin a)
            | i <- [0 .. n - 1]
            , let a = 2.0 * pi * fromIntegral i / fromIntegral n
            ]
  in case pts of
       []     -> []
       (p:ps) -> MoveTo p : map LineTo ps ++ [ClosePath]

ringToCmds :: [Pt2] -> [PathCmd]
ringToCmds []     = []
ringToCmds (p:ps) = MoveTo p : map LineTo ps ++ [ClosePath]

compsToCmds :: [ProfileRegion] -> [PathCmd]
compsToCmds = concatMap (\(ProfileRegion o hs) -> ringToCmds o ++ concatMap ringToCmds hs)

mapCompToPt :: Double -> Double -> Double -> Double -> ProfileRegion -> ProfileRegion
mapCompToPt x0 y0 sx sy (ProfileRegion o hs) =
  let tr (x, y) = (x0 + x * sx, y0 + y * sy)
  in ProfileRegion (map tr o) (map (map tr) hs)

titleBanner :: String -> Draw Overlay2DLayer
titleBanner txt = do
  lbl <- shapeText (textSpec { textSizePt = 9.0 }) txt >>= assetGlyphRun (rgb 0.12 0.15 0.22)
  let (w0, h0) = assetSizePt lbl
      h = 9.5
      w = h * (w0 / max 1.0 h0)
      x = max 6.0 ((panelW - w) * 0.5)
      y = panelH - 14.5
  pure (Overlay2DLayer Nothing FillNonZero 1.0 [OverlayStamp (StampedAsset2D x y w h lbl Nothing)])

heatmapBytes :: Int -> Int -> BS.ByteString
heatmapBytes w h = BS.pack (concat [px ix iy | iy <- [0 .. h - 1], ix <- [0 .. w - 1]])
  where
    px ix iy =
      let u = (fromIntegral ix / fromIntegral (max 1 (w - 1))) :: Double
          v = (fromIntegral iy / fromIntegral (max 1 (h - 1))) :: Double
          r = round (255.0 * (0.14 + 0.80 * u)) :: Word8
          g = round (255.0 * (0.28 + 0.62 * (1.0 - abs (u - v)))) :: Word8
          b = round (255.0 * (0.86 - 0.66 * v)) :: Word8
      in [r, g, b, 255]

buildNested4 :: Draw Region2
buildNested4 = do
  rOut <- regionFromPath FillNonZero flatSpec (rectCmds (-1.6, -1.6) (1.6, 1.6))
  rH1  <- regionFromPath FillNonZero flatSpec (rectCmds (-1.1, -1.1) (1.1, 1.1))
  rIsl <- regionFromPath FillNonZero flatSpec (rectCmds (-0.62, -0.62) (0.62, 0.62))
  rH2  <- regionFromPath FillNonZero flatSpec (rectCmds (-0.24, -0.24) (0.24, 0.24))
  rSat <- regionFromPath FillNonZero flatSpec (diskCmds (2.25, 0.0) 0.45 36)
  ring1 <- regionBool RegionDifference rOut rH1
  ring2 <- regionBool RegionDifference rIsl rH2
  core  <- regionBool RegionUnion ring1 ring2
  regionBool RegionUnion core rSat

buildFieldStencil :: Draw Region2
buildFieldStencil = do
  let cols = 140 :: Int
      rows = 140 :: Int
      (x0, y0) = (-2.2, -2.2)
      (x1, y1) = (2.2, 2.2)
      dx = (x1 - x0) / fromIntegral (cols - 1)
      dy = (y1 - y0) / fromIntegral (rows - 1)
      fn x y =
        let r = sqrt (x * x + y * y)
            th = atan2 y x
            ann = abs (r - (1.36 + 0.14 * cos (5.0 * th))) - 0.36
            isl = r - 0.52
        in min ann isl
      rowB r =
        let y = if r == rows - 1 then y1 else y0 + fromIntegral r * dy
        in mconcat [ BSB.doubleLE (fn (if c == cols - 1 then x1 else x0 + fromIntegral c * dx) y)
                   | c <- [0 .. cols - 1] ]
      bytes = BL.toStrict (BSB.toLazyByteString (mconcat [rowB r | r <- [0 .. rows - 1]]))
  regField <- regionFromField (Field2Spec cols rows (x0, y0) (x1, y1)) 0.0 bytes
  glyph <- shapeText (textSpec { textSizePt = 32.0 }) "M" >>= assetGlyphRun (rgb 0.0 0.0 0.0)
  regGlyph0 <- regionFromAsset 0.52 glyph
  gComps <- regionComponents regGlyph0
  let gPts = concatMap (\c -> profileOuter c ++ concat (profileHoles c)) gComps
      regGlyphCmds = case gPts of
        [] -> []
        _  ->
          let gx0 = minimum (map fst gPts)
              gx1 = maximum (map fst gPts)
              gy0 = minimum (map snd gPts)
              gy1 = maximum (map snd gPts)
              gdx = -(gx0 + gx1) * 0.5
              gdy = -(gy0 + gy1) * 0.5
              sh (x, y) = (x + gdx, y + gdy)
              shComp c = ProfileRegion (map sh (profileOuter c)) (map (map sh) (profileHoles c))
          in compsToCmds (map shComp gComps)
  regGlyph <- regionFromPath FillNonZero flatSpec regGlyphCmds
  regionBool RegionDifference regField regGlyph

panel1Booleans :: Draw Box2D
panel1Booleans = do
  a <- buildNested4
  bar <- regionFromPath FillNonZero flatSpec (rectCmds (-1.8, -0.35) (2.5, 0.35))
  let ops =
        [ (RegionUnion,      (10.0,  94.0), rgb 0.24 0.56 0.82)
        , (RegionIntersect,  (100.0, 94.0), rgb 0.84 0.46 0.20)
        , (RegionDifference, (10.0,  10.0), rgb 0.30 0.66 0.44)
        , (RegionXor,        (100.0, 10.0), rgb 0.62 0.38 0.78)
        ]
      probePts = [(0.0, 0.0), (0.42, 0.0), (0.85, 0.0), (1.35, 0.0), (1.6, 0.0), (2.25, 0.0)]
      classColor PtInside   = rgb 0.12 0.72 0.26
      classColor PtBoundary = rgb 0.94 0.68 0.10
      classColor PtOutside  = rgb 0.86 0.22 0.22
  quadItems <- mapM (\(op, (ox, oy), Color r g b _) -> do
    res <- regionBool op a bar
    comps <- regionComponents res
    cls <- regionClassify res probePts
    let sx = 15.5
        sy = 15.5
        cx = ox + 34.0
        cy = oy + 38.0
        ptComps = map (mapCompToPt cx cy sx sy) comps
        shapeItem = Path2DItem (compsToCmds ptComps) (Just (rgba r g b 0.80)) FillEvenOdd
                      (Just (strokeSolid (rgb 0.12 0.14 0.18) 0.55))
        dotItems =
          [ Path2DItem (diskCmds (cx + x * sx, cy + y * sy) 2.1 12) (Just (classColor c)) FillNonZero
              (Just (strokeSolid (rgb 1.0 1.0 1.0) 0.45))
          | ((x, y), c) <- zip probePts cls
          ]
    pure (shapeItem : dotItems)
    ) ops
  banner <- titleBanner "1. 2D Booleans & Point Classify"
  renderOverlay (Viewport panelW panelH) (Overlay2DLayer Nothing FillNonZero 1.0 (map OverlayPath (concat quadItems) ++ overlayNodes banner))

-- 1D color function (deep indigo -> cyan -> gold -> crimson) along t in [0, 1]
curveColorFn :: Double -> Color
curveColorFn rawT =
  let t = max 0.0 (min 1.0 rawT)
      lerp a b u = a + (b - a) * u
      mix3 (r0, g0, b0) (r1, g1, b1) u = rgb (lerp r0 r1 u) (lerp g0 g1 u) (lerp b0 b1 u)
  in if t < 0.333
       then mix3 (0.14, 0.12, 0.56) (0.04, 0.62, 0.78) (t / 0.333)
     else if t < 0.667
       then mix3 (0.04, 0.62, 0.78) (0.96, 0.72, 0.12) ((t - 0.333) / 0.334)
       else mix3 (0.96, 0.72, 0.12) (0.82, 0.12, 0.24) ((t - 0.667) / 0.333)

-- Sample the undulating annulus midline as a 1D color-gradient curve in viewport pts
coloredMidlineItems :: Double -> Double -> Double -> Double -> [Path2DItem]
coloredMidlineItems x0 y0 sx sy =
  let n = 160 :: Int
      samplePt i =
        let t = fromIntegral i / fromIntegral n
            th = 2.0 * pi * t
            r = 1.36 + 0.14 * cos (5.0 * th)
        in (x0 + r * cos th * sx, y0 + r * sin th * sy)
      pts = [samplePt i | i <- [0 .. n]]
      seg i (a, b) =
        let t = (fromIntegral i + 0.5) / fromIntegral n
            st = strokeSolid (curveColorFn t) 2.1
        in Path2DItem [MoveTo a, LineTo b] Nothing FillNonZero (Just st)
  in zipWith seg [0 :: Int ..] (zip pts (drop 1 pts))

panel2FieldHeatmap :: Region2 -> Draw Box2D
panel2FieldHeatmap regFinal = do
  comps <- regionComponents regFinal
  let hdrH = 18.0
      bodyH = panelH - hdrH
      pad = 14.0
      box = min (panelW - 2.0 * pad) (bodyH - 2.0 * pad)
      sx = box / 4.4
      sy = box / 4.4
      x0 = panelW * 0.5
      y0 = bodyH * 0.5
      ptComps = map (mapCompToPt x0 y0 sx sy) comps
      cmds = compsToCmds ptComps
  hm <- assetPixels (PixelSpec 96 96 RGBA8 True) (heatmapBytes 96 96)
  lbl <- shapeText (textSpec { textSizePt = 9.0 }) "2. Field + Glyph + Masked Heatmap" >>= assetGlyphRun (rgb 0.12 0.15 0.22)
  let (w0, h0) = assetSizePt lbl
      lh = 9.5
      lw = lh * (w0 / max 1.0 h0)
      item = Path2DItem cmds Nothing FillNonZero (Just (strokeSolid (rgb 0.10 0.14 0.22) 0.85))
      stamp = StampedAsset2D (x0 - box * 0.5) (y0 - box * 0.5) box box hm Nothing
  hdr <- renderOverlay (Viewport panelW hdrH)
    (Overlay2DLayer Nothing FillNonZero 1.0 [OverlayStamp (StampedAsset2D (max 4.0 ((panelW - lw) * 0.5)) 4.0 lw lh lbl Nothing)])
  let gradCurve = coloredMidlineItems x0 y0 sx sy
  body <- renderOverlay (Viewport panelW bodyH) (Overlay2DLayer (Just cmds) FillEvenOdd 1.0 (OverlayStamp stamp : map OverlayPath (item : gradCurve)))
  pure (vcat [hdr, body])

panel3WrapRegion :: Draw Box2D
panel3WrapRegion = do
  cyl <- meshCylinder (CylinderSpec (0.0, 0.0, 0.0) 1.15 (-1.15) 1.15 64 2 True)
  r1 <- regionFromPath FillNonZero flatSpec (rectCmds (0.06, 0.14) (0.64, 0.86))
  r2 <- regionFromPath FillNonZero flatSpec (rectCmds (0.18, 0.28) (0.52, 0.72))
  r3 <- regionFromPath FillNonZero flatSpec (rectCmds (0.28, 0.40) (0.42, 0.60))
  r4 <- regionFromPath FillNonZero flatSpec (diskCmds (0.82, 0.50) 0.15 36)
  ringA <- regionBool RegionDifference r1 r2
  coreA <- regionBool RegionUnion ringA r3
  regUV <- regionBool RegionUnion coreA r4
  bandUV <- regionFromPath FillNonZero flatSpec (rectCmds (0.02, 0.04) (0.98, 0.10))
  let rect = UVRect (-2.15) 0.45 (-0.82) 0.72
      wSpec = WrapSpec 0.015 0.03
      wStyle = WrapStyle 1.0 Nothing (FadeBack 0.25)
  dMain <- wrapOnto cyl rect wSpec wStyle (WrapRegion regUV (rgb 0.16 0.48 0.82))
  dBand <- wrapOnto cyl rect wSpec wStyle (WrapRegion bandUV (rgb 0.88 0.42 0.18))
  banner <- titleBanner "3. WrapRegion on Curved Cylinder"
  let sil = SilhouetteSpec (Just (strokeSolid (rgb 0.16 0.18 0.24) 0.65)) Nothing
      scene = mempty
        { sceneMeshes     = [MeshNode cyl matIdent (baseMat (rgb 0.90 0.92 0.96) Gouraud) sil]
        , sceneWrapped    = [dMain, dBand]
        , sceneOverlays2d = [banner]
        }
  renderScene (mkView (3.6, -4.4, 2.4) (0.0, 0.0, 0.0) 1.75) (Viewport panelW panelH) scene

panel4NestedExtrude :: Draw Box2D
panel4NestedExtrude = do
  reg <- buildNested4
  solid <- meshRegion (Just (ExtrudeSpec 0.85 2 True)) reg
  banner <- titleBanner "4. Island-in-Hole 3D Extrude"
  let sil = SilhouetteSpec (Just (strokeSolid (rgb 0.10 0.14 0.20) 0.55)) Nothing
      scene = mempty
        { sceneMeshes     = [MeshNode solid matIdent (baseMat (rgb 0.30 0.62 0.76) Gouraud) sil]
        , sceneOverlays2d = [banner]
        }
  renderScene (mkView (4.8, -5.8, 4.6) (0.3, 0.0, 0.4) 2.65) (Viewport panelW panelH) scene

panel5Bool3D :: Draw Box2D
panel5Bool3D = do
  rOut <- regionFromPath FillNonZero flatSpec (rectCmds (-2.0, -2.0) (2.0, 2.0))
  rH1  <- regionFromPath FillNonZero flatSpec (rectCmds (-1.2, -1.2) (1.2, 1.2))
  rIsl <- regionFromPath FillNonZero flatSpec (rectCmds (-0.65, -0.65) (0.65, 0.65))
  reg  <- regionBool RegionDifference rOut rH1 >>= \ring -> regionBool RegionUnion ring rIsl
  base <- meshRegion (Just (ExtrudeSpec 1.1 2 True)) reg
  barR <- regionFromPath FillNonZero flatSpec (rectCmds (-2.3, -0.28) (2.3, 0.28))
  bar0 <- meshRegion (Just (ExtrudeSpec 0.55 1 True)) barR
  bar  <- meshTransform (matTrans (0.0, 0.0, 0.30)) bar0
  let bSpec = BoolSpec SolverAuto 32.0
  fused <- meshBool bSpec BoolUnion base bar
  drill <- meshCylinder (CylinderSpec (0.0, 0.0, 0.0) 0.32 (-0.4) 1.6 28 1 True)
  final <- meshBool bSpec BoolDifference fused drill
  banner <- titleBanner "5. 3D Bool on Island-in-Hole"
  let sil = SilhouetteSpec (Just (strokeSolid (rgb 0.12 0.12 0.16) 0.55)) Nothing
      scene = mempty
        { sceneMeshes     = [MeshNode final matIdent (baseMat (rgb 0.82 0.48 0.30) Gouraud) sil]
        , sceneOverlays2d = [banner]
        }
  renderScene (mkView (4.6, -5.6, 4.5) (0.0, 0.0, 0.5) 2.75) (Viewport panelW panelH) scene

panel6FieldSolid :: Region2 -> Draw Box2D
panel6FieldSolid regFinal = do
  solid <- meshRegion (Just (ExtrudeSpec 0.65 2 True)) regFinal
  shadow <- meshProject (0.0, 0.0, 1.0, 0.35) (Just (0.25, 0.30, -1.0)) solid
  banner <- titleBanner "6. Field + Glyph 3D & Shadow"
  let sil = SilhouetteSpec (Just (strokeSolid (rgb 0.10 0.14 0.22) 0.55)) Nothing
      scene = mempty
        { sceneMeshes =
            [ MeshNode shadow matIdent (baseMat (rgba 0.12 0.16 0.24 0.28) Faceted) noSil
            , MeshNode solid  matIdent (baseMat (rgb 0.38 0.56 0.84) Gouraud) sil
            ]
        , sceneOverlays2d = [banner]
        }
  renderScene (mkView (4.2, -5.2, 4.0) (0.0, 0.0, 0.2) 2.45) (Viewport panelW panelH) scene

buildScene :: Draw Box2D
buildScene = withScope (TransferToParent boxResources) $ do
  regField <- buildFieldStencil
  p1 <- panel1Booleans
  p2 <- panel2FieldHeatmap regField
  p3 <- panel3WrapRegion
  p4 <- panel4NestedExtrude
  p5 <- panel5Bool3D
  p6 <- panel6FieldSolid regField
  let row1 = hcat [p1, strutX 10.0, p2, strutX 10.0, p3]
      row2 = hcat [p4, strutX 10.0, p5, strutX 10.0, p6]
  pure (vcat [row1, strutY 10.0, row2])
