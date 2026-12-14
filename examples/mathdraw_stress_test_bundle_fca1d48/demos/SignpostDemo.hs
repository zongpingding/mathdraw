module Main where

import Data.List (foldl')
import MathDraw.Core
import MathDraw.Std.Layout ((|||))

-- =========================================================================
-- Signpost Statics & Mechanics Diagram (Paul Gessler's TikZ figure)
-- Pure MathDraw.Core + MathDraw.Std.Layout:
--   - Left panel:  2D Cross-Section via overlay2d + Path2DItem + stampAsset2d
--   - Right panel: True 3D solids (cylinder Fixed Support, cylinder Steel Post,
--                  extrude Signboard), exact dimetric2 orthoCamera, ConeMarker3D
--                  arrows (axes, loads, dimensions, 36 distributed load arrows),
--                  uniform natural-height pdflatex texAsset labels.
-- =========================================================================

poly3d :: StrokeStyle -> Maybe StrokeStyle -> [Pt3] -> Scene3D
poly3d vis hid pts = stroke3d vis hid (Curve3DData pts [])

circlePath2d :: Double -> Double -> Double -> Int -> [PathCmd]
circlePath2d cx cy r n =
  let pts = [ (cx + r * cos a, cy + r * sin a)
            | i <- [0 .. n]
            , let a = 2.0 * pi * fromIntegral i / fromIntegral n
            ]
  in case pts of
       []     -> []
       (p:ps) -> moveTo p : map lineTo ps ++ [closePath]

arrowHead2d :: Pt2 -> Pt2 -> Double -> Double -> Color -> Path2DItem
arrowHead2d (x0, y0) (x1, y1) len halfW col =
  let dx = x1 - x0
      dy = y1 - y0
      d  = max 1.0e-9 (sqrt (dx*dx + dy*dy))
      ux = dx / d
      uy = dy / d
      px = -uy
      py =  ux
      bx = x1 - len * ux
      by = y1 - len * uy
      pL = (bx + halfW * px, by + halfW * py)
      pR = (bx - halfW * px, by - halfW * py)
  in path2dItem [moveTo (x1, y1), lineTo pL, lineTo pR, closePath] (Just col) Nothing

-- Center a stamped Asset2D at (cx, cy) using its natural pdflatex height * scale
stampNatural :: Double -> Double -> Double -> Color -> Asset2D -> StampedAsset2D
stampNatural cx cy scale col a =
  let wPt = assetWidthPt a * scale
      hPt = assetHeightPt a * scale
  in stampAsset2d (cx - 0.5 * wPt) (cy - 0.5 * hPt) wPt hPt (Just col) a

buildLeftPanel :: Draw Diagram2D
buildLeftPanel = do
  let vpW = mm 62
      vpH = mm 115
      cx  = vpW * 0.50
      cy  = vpH * 0.34
      rO  = mm 16.5
      rI  = rO * 0.75

      blk = rgb 0.06 0.06 0.08
      stThin = strokeSolid blk 0.65
      fillRing = Color 0.92 0.92 0.93 1.0
      fillHole = Color 1.0 1.0 1.0 1.0

      outerDisk = path2dItem (circlePath2d cx cy rO 96) (Just fillRing) (Just stThin)
      innerDisk = path2dItem (circlePath2d cx cy rI 96) (Just fillHole) (Just stThin)

      diLine  = path2dItem [moveTo (cx - rI, cy), lineTo (cx + rI, cy)] Nothing (Just stThin)
      diHeadL = arrowHead2d (cx, cy) (cx - rI, cy) 5.0 1.8 blk
      diHeadR = arrowHead2d (cx, cy) (cx + rI, cy) 5.0 1.8 blk

      yDimO   = cy + rO * 1.25
      extL    = path2dItem [moveTo (cx - rO, cy + rO * 0.15), lineTo (cx - rO, cy + rO * 1.48)] Nothing (Just stThin)
      extR    = path2dItem [moveTo (cx + rO, cy + rO * 0.15), lineTo (cx + rO, cy + rO * 1.48)] Nothing (Just stThin)
      doLine  = path2dItem [moveTo (cx - rO, yDimO), lineTo (cx + rO, yDimO)] Nothing (Just stThin)
      doHeadL = arrowHead2d (cx, yDimO) (cx - rO, yDimO) 5.0 1.8 blk
      doHeadR = arrowHead2d (cx, yDimO) (cx + rO, yDimO) 5.0 1.8 blk

  diAsset  <- texAsset "d_i"
  doAsset  <- texAsset "d_o"
  capAsset <- texAsset "\\textrm{Signpost Cross Section}"

  let stamps =
        [ stampNatural cx (cy + 8.0) 1.15 blk diAsset
        , stampNatural cx (yDimO + 8.5) 1.15 blk doAsset
        , stampNatural cx (cy - rO - 15.0) 1.15 blk capAsset
        ]

      ov = Overlay2DLayer Nothing
             [outerDisk, innerDisk, diLine, diHeadL, diHeadR, extL, extR, doLine, doHeadL, doHeadR]
             stamps

      noBorder = defaultTuning { tunPanelBorderWidthPt = 0.0 }
      leftScene = overlay2d ov |> tuning noBorder

  renderWith defaultRenderOptions (viewport vpW vpH) leftScene

buildRightPanel :: Draw Diagram2D
buildRightPanel = do
  -- 1. True 3D Solid Primitives (no manual 2D face splitting!)
  let fixedSupport = cylinder defaultCyl
        { cylCenter = (0.0, 0.0, 0.0)
        , cylRadius = 0.50
        , cylZMin   = -0.50
        , cylZMax   = 0.0
        , cylUSegs  = 48
        , cylVSegs  = 2
        , cylCapped = True
        }

      steelPost = cylinder defaultCyl
        { cylCenter = (0.0, 0.0, 0.0)
        , cylRadius = 0.20
        , cylZMin   = 0.0
        , cylZMax   = 4.0
        , cylUSegs  = 40
        , cylVSegs  = 4
        , cylCapped = True
        }

  signRaw <- extrude [(-0.25, -0.25), (4.0, -0.25), (4.0, 0.25), (-0.25, 0.25)] 1.0 1 True
  let signBoard = translate3d (0.0, 0.0, 4.0) signRaw

      edgePen = strokeSolid (rgb 0.08 0.08 0.10) 0.55

      supportMat = defaultMat
        { matBaseColor      = rgb 0.78 0.79 0.80
        , matSpecular       = 0.04
        , matShading        = Gouraud
        , matCreaseAngleDeg = 35.0
        }
      postMat = defaultMat
        { matBaseColor      = rgb 0.96 0.96 0.97
        , matSpecular       = 0.04
        , matShading        = Gouraud
        , matCreaseAngleDeg = 35.0
        }
      signMat = defaultMat
        { matBaseColor      = rgb 0.95 0.95 0.96
        , matSpecular       = 0.04
        , matShading        = Faceted
        , matCreaseAngleDeg = 30.0
        }

      solidNodes =
        (meshNode fixedSupport |> material supportMat |> silhouette edgePen)
        <> (meshNode steelPost |> material postMat |> silhouette edgePen)
        <> (meshNode signBoard |> material signMat |> silhouette edgePen)

  -- 2. Coordinate Axes (gray, with ConeMarker3D arrowheads)
  let axisCol = rgb 0.45 0.45 0.45
      axisPen = strokeSolid axisCol 0.55
      axisHead = ConeMarker3D 0.06 0.21 axisCol

      xAxis = poly3d axisPen Nothing [(0.0, 0.0, 0.0), (6.0, 0.0, 0.0)] |> endMarker axisHead
      yAxis = poly3d axisPen Nothing [(0.0, 0.0, 0.0), (0.0, 6.0, 0.0)] |> endMarker axisHead
      zAxis = poly3d axisPen Nothing [(0.0, 0.0, 0.0), (0.0, 0.0, 6.0)] |> endMarker axisHead

      -- Dashed vertical centerline (placed at y = -0.255 because stroke.rs currently
      -- drops hidden_stroke when all scene meshes are opaque)
      centerAxis = poly3d (strokeDashed axisCol 0.55 3.0 2.5) Nothing
                     [(0.0, -0.255, 0.0), (0.0, -0.255, 5.0)]

  -- 3. Point Loads F_z1 and F_y1 (ultra thick black arrows)
  let blk = rgb 0.04 0.04 0.05
      loadPen  = strokeSolid blk 1.85
      loadHead = ConeMarker3D 0.095 0.30 blk
      fz1Arrow = poly3d loadPen Nothing [(0.0, -0.22, 4.0), (0.0, -0.22, 2.75)] |> endMarker loadHead
      fy1Arrow = poly3d loadPen Nothing [(2.0, -2.45, 4.5), (2.0, -0.26, 4.5)] |> endMarker loadHead

  -- 4. Distributed Wind Load w_x (19 horizontal arrows, z = 0.50 .. 5.00 step 0.25)
  let thinPen  = strokeSolid blk 0.55
      smallHd  = ConeMarker3D 0.048 0.17 blk
      wxEnv    = poly3d thinPen Nothing [(-0.20, 0.0, 0.0), (-2.20, 0.0, 5.0)]
      wxZs     = [0.5 + 0.25 * fromIntegral i | i <- [0 .. 18 :: Int]]
      wxArrows =
        [ let xEnd = if z >= 4.0 then -0.26 else -0.21
              xStart = -2.0 * z / 5.0 - 0.20
          in poly3d thinPen Nothing [(xStart, 0.0, z), (xEnd, 0.0, z)] |> endMarker smallHd
        | z <- wxZs
        ]

  -- 5. Distributed Top Load w_z (17 vertical arrows, x = 0.00 .. 4.00 step 0.25)
  let wzEnv    = poly3d thinPen Nothing [(0.0, 0.0, 5.5), (4.0, 0.0, 5.5)]
      wzXs     = [0.25 * fromIntegral i | i <- [0 .. 16 :: Int]]
      wzArrows =
        [ poly3d thinPen Nothing [(x, 0.0, 5.5), (x, 0.0, 5.02)] |> endMarker smallHd
        | x <- wzXs
        ]

  -- 6. Dimension Lines & Extension Lines (h_1, h_2, b_2, x_1, z_1)
  let dimHd = ConeMarker3D 0.048 0.17 blk
      dim2 a b = poly3d thinPen Nothing [a, b] |> startMarker dimHd |> endMarker dimHd

      extH1 = poly3d thinPen Nothing [(4.05, 0.0, 4.0), (5.05, 0.0, 4.0)]
      extH2 = poly3d thinPen Nothing [(4.05, 0.0, 5.0), (5.05, 0.0, 5.0)]
      dimH1 = dim2 (4.5, 0.0, 0.0) (4.5, 0.0, 4.0)
      dimH2 = dim2 (4.5, 0.0, 4.0) (4.5, 0.0, 5.0)

      extB2 = poly3d thinPen Nothing [(4.0, 0.0, 3.95), (4.0, 0.0, 2.95)]
      dimB2 = dim2 (0.0, -0.22, 3.4) (4.0, -0.22, 3.4)

      yf = -0.255
      tickZ = poly3d thinPen Nothing [(2.0, yf, 4.5), (2.0, yf, 4.75)]
      tickX = poly3d thinPen Nothing [(2.0, yf, 4.5), (2.25, yf, 4.5)]
      dimZ1 = dim2 (2.125, yf, 4.5) (2.125, yf, 4.02)
      dimX1 = dim2 (2.0, yf, 4.625) (0.0, yf, 4.625)

  -- 7. Uniform-scale LaTeX Labels (using natural assetHeightPt * 1.15!)
  let lblScale = 1.15
      mkLbl anchor off col tex = do
        a <- texAsset tex
        pure (label3dAt anchor off (assetHeightPt a * lblScale) (Just col) a)

  lblX   <- mkLbl (6.0, 0.0, 0.0)    (5.0, -3.0)   axisCol "x"
  lblY   <- mkLbl (0.0, 6.0, 0.0)    (5.0, 3.0)    axisCol "y"
  lblZ   <- mkLbl (0.0, 0.0, 6.0)    (-3.0, 5.0)   axisCol "z"
  lblFix <- mkLbl (0.46, 0.2, -0.5)  (8.0, -8.0)   blk     "\\textrm{Fixed Support}"
  lblPst <- mkLbl (0.20, 0.1, 2.0)   (10.0, -3.0)  blk     "\\textrm{Steel Post}"
  lblFz1 <- mkLbl (0.0, -0.22, 2.75) (9.0, -3.0)   blk     "F_{z1}"
  lblFy1 <- mkLbl (2.0, -2.45, 4.5)  (7.0, -4.0)   blk     "F_{y1}"
  lblH1  <- mkLbl (4.5, 0.0, 2.0)    (6.0, -3.0)   blk     "h_1"
  lblH2  <- mkLbl (4.5, 0.0, 4.5)    (6.0, -3.0)   blk     "h_2"
  lblB2  <- mkLbl (2.0, -0.22, 3.4)  (-4.0, -12.0) blk     "b_2"
  lblZ1  <- mkLbl (2.125, yf, 4.25)  (6.0, -3.0)   blk     "z_1"
  lblX1  <- mkLbl (1.0, yf, 4.625)   (-5.0, -11.0) blk     "x_1"
  lblWz  <- mkLbl (2.0, 0.0, 5.5)    (-5.0, 6.0)   blk     "w_z"
  lblWx  <- mkLbl (-2.2, 0.0, 5.0)   (-34.0, 8.0)  blk     "w_x = \\frac{z}{h_1+h_2} w_0"

  -- 8. Exact TikZ dimetric2 orthographic camera:
  --    v = (0.3338, -0.8817, 0.3335) matches x=(0.935,-0.118), y=(0.354,0.312), z=(0,0.943)
  let tgt = (1.65, 0.35, 2.75)
      eye = (1.65 + 24.0 * 0.3338, 0.35 - 24.0 * 0.8817, 2.75 + 24.0 * 0.3335)
      cam = orthoCamera eye tgt 4.15
      noBorder = defaultTuning { tunPanelBorderWidthPt = 0.0 }

      scene =
        ( solidNodes
        <> xAxis <> yAxis <> zAxis <> centerAxis
        <> fz1Arrow <> fy1Arrow
        <> wxEnv <> foldl' (<>) mempty wxArrows
        <> wzEnv <> foldl' (<>) mempty wzArrows
        <> extH1 <> extH2 <> dimH1 <> dimH2
        <> extB2 <> dimB2 <> tickZ <> tickX <> dimZ1 <> dimX1
        <> lblX <> lblY <> lblZ <> lblFix <> lblPst
        <> lblFz1 <> lblFy1 <> lblH1 <> lblH2 <> lblB2
        <> lblZ1 <> lblX1 <> lblWz <> lblWx
        )
        |> camera cam
        |> lighting (LightingSpec (-0.30, -0.90, 0.55) 0.58 0.42)
        |> tuning noBorder

  renderWith defaultRenderOptions (viewport (mm 145) (mm 115)) scene

buildScene :: Draw ()
buildScene = do
  leftP  <- buildLeftPanel
  rightP <- buildRightPanel
  outputPdf "/tmp/signpost_repro.pdf" (leftP ||| rightP)

main :: IO ()
main = do
  res <- runMathDrawDefault buildScene
  case res of
    Left err -> putStrLn ("ERROR: " ++ show err)
    Right () -> putStrLn "Rendered /tmp/signpost_repro.pdf"
