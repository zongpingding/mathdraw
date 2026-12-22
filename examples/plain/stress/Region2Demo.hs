-- =========================================================================
-- Stress Figure 11: Region2 2D/3D Showcase (MathDraw.Plain)
--   1. 2D Booleans (Union/Intersect/Difference/Xor) & Point Classification
--   2. Scalar Field Sublevel + Glyph Cutout + Masked Raster Heatmap
--   3. WrapRegion (Island-in-Hole + Satellite) onto Curved 3D Cylinder
--   4. 4-Level Island-in-Hole + Satellite Watertight 3D Extrusion
--   5. 3D Boolean CSG (Union + Difference) on Island-in-Hole Solid
--   6. Scalar Field + Glyph Stencil 3D Solid & Projected Shadow
-- =========================================================================
module Region2Demo (buildScene) where

import qualified Data.ByteString as BS
import Data.Word (Word8)
import MathDraw.Plain

panelW :: Double
panelW = 190.0

panelH :: Double
panelH = 190.0

titleBanner :: String -> Draw Overlay2DLayer
titleBanner txt = do
  lbl <- assetText (defaultTextSpec { textSizePt = 9.0 }) (rgb 0.12 0.15 0.22) txt
  let (w0, h0) = assetSizePt lbl
      h = 9.5
      w = h * (w0 / max 1.0 h0)
      x = max 6.0 ((panelW - w) * 0.5)
      y = panelH - 14.5
  pure (Overlay2DLayer Nothing FillNonZero 1.0 [OverlayStamp (StampedAsset2D x y w h lbl Nothing)])

mapCompToPt :: Double -> Double -> Double -> Double -> ProfileRegion -> ProfileRegion
mapCompToPt x0 y0 sx sy (ProfileRegion o hs) =
  let tr (x, y) = (x0 + x * sx, y0 + y * sy)
  in ProfileRegion (map tr o) (map (map tr) hs)

dotCmds :: Pt2 -> Double -> [PathCmd]
dotCmds (cx, cy) r =
  let pts = [ (cx + r * cos a, cy + r * sin a)
            | i <- [0 .. 11 :: Int]
            , let a = 2.0 * pi * fromIntegral i / 12.0
            ]
  in case pts of
       []     -> []
       (p:ps) -> MoveTo p : map LineTo ps ++ [ClosePath]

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

-- Shared 4-level concentric island-in-hole + satellite island in [-2, 2]^2
buildNested4 :: Draw Region2
buildNested4 = do
  rOut <- regionRect (-1.6, -1.6) (1.6, 1.6)
  rH1  <- regionRect (-1.1, -1.1) (1.1, 1.1)
  rIsl <- regionRect (-0.62, -0.62) (0.62, 0.62)
  rH2  <- regionRect (-0.24, -0.24) (0.24, 0.24)
  rSat <- regionDisk (2.25, 0.0) 0.45 36
  ring1 <- regionBool RegionDifference rOut rH1
  ring2 <- regionBool RegionDifference rIsl rH2
  core  <- regionBool RegionUnion ring1 ring2
  regionBool RegionUnion core rSat

-- Shared scalar field annulus + concentric island with glyph "M" cutout
buildFieldStencil :: Draw Region2
buildFieldStencil = do
  let spec = Field2Spec 140 140 (-2.2, -2.2) (2.2, 2.2)
      fn x y =
        let r = sqrt (x * x + y * y)
            th = atan2 y x
            ann = abs (r - (1.36 + 0.14 * cos (5.0 * th))) - 0.36
            isl = r - 0.52
        in min ann isl
  regField <- regionFromScalarFn spec 0.0 fn
  glyph <- assetText (defaultTextSpec { textSizePt = 32.0 }) black "M"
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
              dx = -(gx0 + gx1) * 0.5
              dy = -(gy0 + gy1) * 0.5
              sh (x, y) = (x + dx, y + dy)
              shComp c = ProfileRegion (map sh (profileOuter c)) (map (map sh) (profileHoles c))
          in regionToPathCmds (map shComp gComps)
  regGlyph <- regionFromPath FillNonZero defaultFlatten regGlyphCmds
  regionBool RegionDifference regField regGlyph

-- Panel 1: 4 Boolean ops on island-in-hole + bar, with regionClassify probe dots
panel1Booleans :: Draw Box2D
panel1Booleans = do
  a <- buildNested4
  bar <- regionRect (-1.8, -0.35) (2.5, 0.35)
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
  quadItems <- mapM (\(op, (ox, oy), col) -> do
    res <- regionBool op a bar
    comps <- regionComponents res
    cls <- regionClassify res probePts
    let sx = 15.5
        sy = 15.5
        cx = ox + 34.0
        cy = oy + 38.0
        ptComps = map (mapCompToPt cx cy sx sy) comps
        shapeItem = Path2DItem (regionToPathCmds ptComps) (Just (withAlpha 0.80 col)) FillEvenOdd
                      (Just (strokeSolid (rgb 0.12 0.14 0.18) 0.55))
        dotItems =
          [ Path2DItem (dotCmds (cx + x * sx, cy + y * sy) 2.1) (Just (classColor c)) FillNonZero
              (Just (strokeSolid white 0.45))
          | ((x, y), c) <- zip probePts cls
          ]
    pure (shapeItem : dotItems)
    ) ops
  banner <- titleBanner "1. 2D Booleans & Point Classify"
  let layer = Overlay2DLayer Nothing FillNonZero 1.0 (map OverlayPath (concat quadItems) ++ overlayNodes banner)
  renderOverlay (Viewport panelW panelH) layer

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

-- Panel 2: Scalar field + glyph cutout + masked assetPixels heatmap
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
  hm <- assetPixels (PixelSpec 96 96 RGBA8 True) (heatmapBytes 96 96)
  lbl <- assetText (defaultTextSpec { textSizePt = 9.0 }) (rgb 0.12 0.15 0.22) "2. Field + Glyph + Masked Heatmap"
  let (w0, h0) = assetSizePt lbl
      lh = 9.5
      lw = lh * (w0 / max 1.0 h0)
      clipLayer = clipByRegion ptComps
        (Overlay2DLayer Nothing FillNonZero 1.0 [OverlayStamp (StampedAsset2D (x0 - box * 0.5) (y0 - box * 0.5) box box hm Nothing)])
      outline = paintRegion Nothing (Just (strokeSolid (rgb 0.10 0.14 0.22) 0.85)) ptComps
      gradCurve = coloredMidlineItems x0 y0 sx sy
  hdr <- renderOverlay (Viewport panelW hdrH)
    (Overlay2DLayer Nothing FillNonZero 1.0 [OverlayStamp (StampedAsset2D (max 4.0 ((panelW - lw) * 0.5)) 4.0 lw lh lbl Nothing)])
  body <- renderOverlay (Viewport panelW bodyH)
    (Overlay2DLayer (overlayClip clipLayer) FillEvenOdd 1.0 (overlayNodes clipLayer ++ overlayNodes outline ++ map OverlayPath gradCurve))
  pure (vcat [hdr, body])

-- Panel 3: WrapRegion onto a curved 3D cylinder
panel3WrapRegion :: Draw Box2D
panel3WrapRegion = do
  cyl <- meshCylinder (defaultCylinder { cylRadius = 1.15, cylZMin = -1.15, cylZMax = 1.15, cylUSegs = 64, cylVSegs = 2 })
  -- Island-in-hole + satellite island in [0, 1]^2 UV patch space
  r1 <- regionRect (0.06, 0.14) (0.64, 0.86)
  r2 <- regionRect (0.18, 0.28) (0.52, 0.72)
  r3 <- regionRect (0.28, 0.40) (0.42, 0.60)
  r4 <- regionDisk (0.82, 0.50) 0.15 36
  ringA <- regionBool RegionDifference r1 r2
  coreA <- regionBool RegionUnion ringA r3
  regUV <- regionBool RegionUnion coreA r4
  bandUV <- regionRect (0.02, 0.04) (0.98, 0.10)
  let rect = UVRect (-2.15) 0.45 (-0.82) 0.72
      wSpec = WrapSpec 0.015 0.03
      wStyle = defaultWrapStyle { wrapBack = FadeBack 0.25 }
  dMain <- wrapOnto cyl rect wSpec wStyle (WrapRegion regUV (rgb 0.16 0.48 0.82))
  dBand <- wrapOnto cyl rect wSpec wStyle (WrapRegion bandUV (rgb 0.88 0.42 0.18))
  banner <- titleBanner "3. WrapRegion on Curved Cylinder"
  let mat = defaultMaterial |> withBaseColor (rgb 0.90 0.92 0.96) |> withShading Gouraud
      sil = silSolid (strokeSolid (rgb 0.16 0.18 0.24) 0.65)
      scene = meshNode cyl mat sil <> wrappedNode dMain <> wrappedNode dBand <> overlayNode banner
      cam0 = defaultCamera { camEye = (3.6, -4.4, 2.4), camTarget = (0.0, 0.0, 0.0) }
      lit = LightingSpec (0.5, -0.6, 0.8) 0.35 0.65
      vp = Viewport panelW panelH
  viewFit <- fitView 14.0 vp (defaultView |> withCamera cam0 |> withLighting lit) scene
  renderScene viewFit vp scene

-- Panel 4: 4-level island-in-hole + satellite watertight 3D extrusion
panel4NestedExtrude :: Draw Box2D
panel4NestedExtrude = do
  reg <- buildNested4
  solid <- meshRegion (Just (defaultExtrude { extrudeHeight = 0.85, extrudeVSegs = 2 })) reg
  banner <- titleBanner "4. Island-in-Hole 3D Extrude"
  let mat = defaultMaterial |> withBaseColor (rgb 0.30 0.62 0.76) |> withShading Gouraud
      sil = silSolid (strokeSolid (rgb 0.10 0.14 0.20) 0.55)
      scene = meshNode solid mat sil <> overlayNode banner
      cam0 = defaultCamera { camEye = (4.8, -5.8, 4.6), camTarget = (0.3, 0.0, 0.4) }
      vp = Viewport panelW panelH
  viewFit <- fitView 14.0 vp (defaultView |> withCamera cam0) scene
  renderScene viewFit vp scene

-- Panel 5: 3D Boolean Union + Difference on island-in-hole solid
panel5Bool3D :: Draw Box2D
panel5Bool3D = do
  rOut <- regionRect (-2.0, -2.0) (2.0, 2.0)
  rH1  <- regionRect (-1.2, -1.2) (1.2, 1.2)
  rIsl <- regionRect (-0.65, -0.65) (0.65, 0.65)
  reg  <- regionBool RegionDifference rOut rH1 >>= \ring -> regionBool RegionUnion ring rIsl
  base <- meshRegion (Just (defaultExtrude { extrudeHeight = 1.1, extrudeVSegs = 2 })) reg
  barR <- regionRect (-2.3, -0.28) (2.3, 0.28)
  bar0 <- meshRegion (Just (defaultExtrude { extrudeHeight = 0.55, extrudeVSegs = 1 })) barR
  bar  <- meshTransform (matTranslate (0.0, 0.0, 0.30)) bar0
  fused <- meshBool defaultBool BoolUnion base bar
  drill <- meshCylinder (defaultCylinder { cylRadius = 0.32, cylZMin = -0.4, cylZMax = 1.6, cylUSegs = 28 })
  final <- meshBool defaultBool BoolDifference fused drill
  banner <- titleBanner "5. 3D Bool on Island-in-Hole"
  let mat = defaultMaterial |> withBaseColor (rgb 0.82 0.48 0.30) |> withShading Gouraud
      sil = silSolid (strokeSolid (rgb 0.12 0.12 0.16) 0.55)
      scene = meshNode final mat sil <> overlayNode banner
      cam0 = defaultCamera { camEye = (4.6, -5.6, 4.5), camTarget = (0.0, 0.0, 0.5) }
      vp = Viewport panelW panelH
  viewFit <- fitView 14.0 vp (defaultView |> withCamera cam0) scene
  renderScene viewFit vp scene

-- Panel 6: Scalar field + glyph stencil 3D solid & projected shadow
panel6FieldSolid :: Region2 -> Draw Box2D
panel6FieldSolid regFinal = do
  solid <- meshRegion (Just (defaultExtrude { extrudeHeight = 0.65, extrudeVSegs = 2 })) regFinal
  shadow <- meshProject (0.0, 0.0, 1.0, 0.35) (Just (0.25, 0.30, -1.0)) solid
  banner <- titleBanner "6. Field + Glyph 3D & Shadow"
  let solidMat = defaultMaterial |> withBaseColor (rgb 0.38 0.56 0.84) |> withShading Gouraud
      shadMat  = defaultMaterial |> withBaseColor (withAlpha 0.28 (rgb 0.12 0.16 0.24)) |> withShading Faceted
      sil = silSolid (strokeSolid (rgb 0.10 0.14 0.22) 0.55)
      scene = meshNode shadow shadMat noSilhouette <> meshNode solid solidMat sil <> overlayNode banner
      cam0 = defaultCamera { camEye = (4.2, -5.2, 4.0), camTarget = (0.0, 0.0, 0.2) }
      vp = Viewport panelW panelH
  viewFit <- fitView 14.0 vp (defaultView |> withCamera cam0) scene
  renderScene viewFit vp scene

buildScene :: Draw Box2D
buildScene = withScope (TransferToParent boxResources) $ do
  regField <- buildFieldStencil
  p1 <- panel1Booleans
  p2 <- panel2FieldHeatmap regField
  p3 <- panel3WrapRegion
  p4 <- panel4NestedExtrude
  p5 <- panel5Bool3D
  p6 <- panel6FieldSolid regField
  pure (grid2D 10.0 10.0 [[p1, p2, p3], [p4, p5, p6]])
