-- High-level 2D calculus plotting over MathDraw.Core overlays (bottom-up pt coordinates).
module MathDraw.Lab.Calculus
  ( CurveSpec (..)
  , Plot2D
  , plot
  , plotWith
  , addCurve
  , addCurveStyled
  , addShadedIntegral
  , addPointMarker
  , addMathLabel
  , withTheme
  , withXRange
  , withYRange
  , withAxes
  , withGrid
  , withTitle
  , withLabels
  , withAsymptotes
  , withDiscontinuities
  , withViewport
  , withLegend
  , render2d
  ) where

import GHC.Stack (HasCallStack)
import qualified MathDraw.Core as C
import MathDraw.Lab.Annotation
import MathDraw.Lab.Base
import MathDraw.Lab.Internal.Diagnostic
import MathDraw.Lab.Internal.Plot2D
import MathDraw.Lab.Style

data CurveSpec = CurveSpec
  { csFunc   :: Double -> Double
  , csDomain :: (Double, Double)
  , csStroke :: C.StrokeStyle
  , csLabel  :: Maybe String
  , csBreaks :: [Double]
  }

data ShadeSpec = ShadeSpec
  { shFunc   :: Double -> Double
  , shDomain :: (Double, Double)
  , shColor  :: C.Color
  , shBreaks :: [Double]
  }

data MarkerSpec2D = MarkerSpec2D
  { mkPoint  :: C.Pt2
  , mkRadius :: Double
  , mkColor  :: C.Color
  }

data MathLabelSpec = MathLabelSpec
  { mlDataPt :: C.Pt2
  , mlCol    :: C.Color
  , mlLeader :: Bool
  , mlLatex  :: String
  }

data Plot2D = Plot2D
  { p2Curves     :: [CurveSpec]
  , p2Shades     :: [ShadeSpec]
  , p2Markers    :: [MarkerSpec2D]
  , p2MathLabels :: [MathLabelSpec]
  , p2Theme      :: StyleSpec
  , p2XRange     :: Maybe (Double, Double)
  , p2YRange     :: Maybe (Double, Double)
  , p2ShowAxes   :: Bool
  , p2ShowGrid   :: Bool
  , p2Title      :: Maybe String
  , p2XLabel     :: Maybe String
  , p2YLabel     :: Maybe String
  , p2Asymptotes :: [Double]
  , p2Viewport   :: C.Viewport
  , p2ShowLegend :: Bool
  }

defaultPlot :: CurveSpec -> Plot2D
defaultPlot c = Plot2D
  { p2Curves     = [c]
  , p2Shades     = []
  , p2Markers    = []
  , p2MathLabels = []
  , p2Theme      = defaultTheme2D
  , p2XRange     = Just (csDomain c)
  , p2YRange     = Nothing
  , p2ShowAxes   = False
  , p2ShowGrid   = False
  , p2Title      = Nothing
  , p2XLabel     = Nothing
  , p2YLabel     = Nothing
  , p2Asymptotes = []
  , p2Viewport   = C.Viewport 280.0 200.0
  , p2ShowLegend = False
  }

plot :: (Double -> Double) -> (Double, Double) -> Plot2D
plot f dom = plotWith (strokeOf steelBlue 1.4) Nothing f dom

plotWith :: C.StrokeStyle -> Maybe String -> (Double -> Double) -> (Double, Double) -> Plot2D
plotWith st lbl f dom = defaultPlot (CurveSpec f dom st lbl [])

addCurve :: C.StrokeStyle -> Maybe String -> (Double -> Double) -> (Double, Double) -> Plot2D -> Plot2D
addCurve st lbl f dom p = p { p2Curves = p2Curves p ++ [CurveSpec f dom st lbl []] }

addCurveStyled :: StyleSpec -> Maybe String -> (Double -> Double) -> (Double, Double) -> Plot2D -> Plot2D
addCurveStyled st lbl f dom p =
  let resolved = resolveStyle (p2Theme p) st
  in case rsStroke resolved of
       Nothing -> p
       Just s  -> addCurve s lbl f dom p

addShadedIntegral :: C.Color -> (Double -> Double) -> (Double, Double) -> Plot2D -> Plot2D
addShadedIntegral col f dom p =
  p { p2Shades = p2Shades p ++ [ShadeSpec f dom col []] }

addPointMarker :: C.Color -> Double -> C.Pt2 -> Plot2D -> Plot2D
addPointMarker col rad pt p =
  p { p2Markers = p2Markers p ++ [MarkerSpec2D pt rad col] }

addMathLabel :: C.Pt2 -> C.Color -> Bool -> String -> Plot2D -> Plot2D
addMathLabel pt col leader latex p =
  p { p2MathLabels = p2MathLabels p ++ [MathLabelSpec pt col leader latex] }

withTheme :: StyleSpec -> Plot2D -> Plot2D
withTheme th p = p { p2Theme = th }

withXRange :: (Double, Double) -> Plot2D -> Plot2D
withXRange r p = p { p2XRange = Just r }

withYRange :: (Double, Double) -> Plot2D -> Plot2D
withYRange r p = p { p2YRange = Just r }

withAxes :: Plot2D -> Plot2D
withAxes p = p { p2ShowAxes = True }

withGrid :: Plot2D -> Plot2D
withGrid p = p { p2ShowGrid = True }

withTitle :: String -> Plot2D -> Plot2D
withTitle t p = p { p2Title = Just t }

withLabels :: String -> String -> Plot2D -> Plot2D
withLabels xl yl p = p { p2XLabel = Just xl, p2YLabel = Just yl }

withAsymptotes :: [Double] -> Plot2D -> Plot2D
withAsymptotes xs p = p { p2Asymptotes = p2Asymptotes p ++ xs }

withDiscontinuities :: [Double] -> Plot2D -> Plot2D
withDiscontinuities bs p =
  p { p2Curves = map (\c -> c { csBreaks = csBreaks c ++ bs }) (p2Curves p)
    , p2Shades = map (\s -> s { shBreaks = shBreaks s ++ bs }) (p2Shades p)
    }

withViewport :: Double -> Double -> Plot2D -> Plot2D
withViewport w h p = p { p2Viewport = C.Viewport w h }

withLegend :: Plot2D -> Plot2D
withLegend p = p { p2ShowLegend = True }

render2d :: HasCallStack => Plot2D -> Figure
render2d p = do
  bounds <- validateAndBuildBounds p
  let vp@(C.Viewport vw vh) = p2Viewport p
      rect = computePlotRect vp (p2Title p) (p2XLabel p) (p2YLabel p)
      bgItem = rectItem 0.0 0.0 vw vh (Just paperWhite) Nothing
      frameItem = rectItem (prX0 rect) (prY0 rect) (prW rect) (prH rect) Nothing (Just (strokeOf axisGray 0.7))
      xTicks = niceTicks (pbXMin bounds, pbXMax bounds) 6
      yTicks = niceTicks (pbYMin bounds, pbYMax bounds) 5
      gridItems = if p2ShowGrid p then buildGridItems bounds rect xTicks yTicks else []
      axisItems = if p2ShowAxes p then buildAxisItems bounds rect else []
      shadeItems = concatMap (buildShadeItems bounds rect) (p2Shades p)
      asymItems = buildAsymptoteItems bounds rect (p2Asymptotes p)
      curveItems = concatMap (buildCurveItems bounds rect) (p2Curves p)
      markerItems = map (buildMarkerItem bounds rect) (p2Markers p)
      (legendItems, legendEntries, legendRect) = buildLegendItems p rect
  (annItems, annStamps) <- buildMathAnnotations bounds rect legendRect (p2MathLabels p)
  stamps <- buildTextStamps p bounds rect vh xTicks yTicks legendEntries
  let allItems = [bgItem] ++ gridItems ++ shadeItems ++ axisItems ++ asymItems
                 ++ curveItems ++ markerItems ++ [frameItem] ++ legendItems ++ annItems
      layer = C.Overlay2DLayer Nothing C.FillNonZero 1.0 (map C.OverlayPath allItems ++ map C.OverlayStamp (stamps ++ annStamps))
  C.renderOverlay vp layer

validateAndBuildBounds :: HasCallStack => Plot2D -> C.Draw PlotBounds
validateAndBuildBounds p
  | null (p2Curves p) =
      failDiag (LabDiagnostic "LAB_INVALID_PLOT2D" "plot.curves" "plot requires at least one curve"
        "start with plot f (a, b)" (captureOrigin "render2d"))
  | vw <= 20.0 || vh <= 20.0 =
      failDiag (LabDiagnostic "LAB_INVALID_PLOT2D" "plot.viewport" "viewport dimensions must be > 20 pt"
        "use withViewport w h with w, h > 20" (captureOrigin "render2d"))
  | otherwise = do
      (x0, x1) <- case p2XRange p of
        Just r  -> validateRange "x-range" r
        Nothing -> validateRange "curve domain" (csDomain (head (p2Curves p)))
      mapM_ (validateRange "curve domain" . csDomain) (p2Curves p)
      (y0, y1) <- case p2YRange p of
        Just r  -> validateRange "y-range" r
        Nothing ->
          let segs = concatMap (\c -> sampleFunctionSegments defaultSampleConfig (csFunc c) (csDomain c) (csBreaks c) Nothing) (p2Curves p)
          in pure (inferYRange segs)
      pure (PlotBounds x0 x1 y0 y1)
  where
    C.Viewport vw vh = p2Viewport p

validateRange :: HasCallStack => String -> (Double, Double) -> C.Draw (Double, Double)
validateRange name (a, b)
  | not (isFiniteDouble a && isFiniteDouble b) =
      failDiag (LabDiagnostic "LAB_INVALID_PLOT2D" name (name ++ " must be finite")
        "use finite Double endpoints" (captureOrigin "validateRange"))
  | a >= b =
      failDiag (LabDiagnostic "LAB_INVALID_PLOT2D" name (name ++ " requires min < max")
        "ensure the first tuple element is strictly less than the second" (captureOrigin "validateRange"))
  | otherwise = pure (a, b)

-- Bottom-up pt layout: prY0 is the bottom padding (X ticks + X label), topPad reserves space for Title.
computePlotRect :: C.Viewport -> Maybe String -> Maybe String -> Maybe String -> PlotRect
computePlotRect (C.Viewport vw vh) mTitle mXLabel mYLabel =
  let leftPad   = maybe 34.0 (const 44.0) mYLabel
      rightPad  = 14.0
      topPad    = maybe 14.0 (const 26.0) mTitle
      bottomPad = maybe 24.0 (const 36.0) mXLabel
  in PlotRect leftPad bottomPad (max 20.0 (vw - leftPad - rightPad)) (max 20.0 (vh - topPad - bottomPad))

rectItem :: Double -> Double -> Double -> Double -> Maybe C.Color -> Maybe C.StrokeStyle -> C.Path2DItem
rectItem x y w h fillCol st =
  C.Path2DItem
    [ C.MoveTo (x, y)
    , C.LineTo (x + w, y)
    , C.LineTo (x + w, y + h)
    , C.LineTo (x, y + h)
    , C.ClosePath
    ]
    fillCol
    C.FillNonZero
    st

lineItem :: C.Pt2 -> C.Pt2 -> C.StrokeStyle -> C.Path2DItem
lineItem p0 p1 st = C.Path2DItem [C.MoveTo p0, C.LineTo p1] Nothing C.FillNonZero (Just st)

buildGridItems :: PlotBounds -> PlotRect -> [Double] -> [Double] -> [C.Path2DItem]
buildGridItems b r xTicks yTicks =
  let st = strokeOf gridGray 0.45
      vLines = [lineItem (dataToScreen b r (x, pbYMin b)) (dataToScreen b r (x, pbYMax b)) st | x <- xTicks]
      hLines = [lineItem (dataToScreen b r (pbXMin b, y)) (dataToScreen b r (pbXMax b, y)) st | y <- yTicks]
  in vLines ++ hLines

buildAxisItems :: PlotBounds -> PlotRect -> [C.Path2DItem]
buildAxisItems b r =
  let st = strokeOf axisGray 0.85
      xAxis = [lineItem (dataToScreen b r (pbXMin b, 0.0)) (dataToScreen b r (pbXMax b, 0.0)) st
              | pbYMin b <= 0.0 && pbYMax b >= 0.0]
      yAxis = [lineItem (dataToScreen b r (0.0, pbYMin b)) (dataToScreen b r (0.0, pbYMax b)) st
              | pbXMin b <= 0.0 && pbXMax b >= 0.0]
  in xAxis ++ yAxis

buildShadeItems :: PlotBounds -> PlotRect -> ShadeSpec -> [C.Path2DItem]
buildShadeItems b r sh
  | a >= bEnd = []
  | otherwise =
      let segs = sampleFunctionSegments defaultSampleConfig (shFunc sh) (a, bEnd) (shBreaks sh) (Just (pbYMin b, pbYMax b))
          clampY y = min (pbYMax b) (max (pbYMin b) y)
          yBase = clampY 0.0
          mkPoly pts =
            let clippedPts = [(min (pbXMax b) (max (pbXMin b) x), clampY y) | (x, y) <- pts]
            in case clippedPts of
                 [] -> []
                 (pFirst : _) ->
                   let xFirst = fst pFirst
                       xLast = fst (last clippedPts)
                       screenPts = map (dataToScreen b r) ([(xFirst, yBase)] ++ clippedPts ++ [(xLast, yBase)])
                       cmds = polylineToPathCmds screenPts ++ [C.ClosePath]
                   in [C.Path2DItem cmds (Just (shColor sh)) C.FillNonZero Nothing]
      in concatMap mkPoly segs
  where
    (a, bEnd) = shDomain sh

buildAsymptoteItems :: PlotBounds -> PlotRect -> [Double] -> [C.Path2DItem]
buildAsymptoteItems b r xs =
  let st = dashedStroke crimsonRed 0.75 [3.5, 2.5]
      inside x = x > pbXMin b && x < pbXMax b
  in [lineItem (dataToScreen b r (x, pbYMin b)) (dataToScreen b r (x, pbYMax b)) st | x <- xs, inside x]

buildCurveItems :: PlotBounds -> PlotRect -> CurveSpec -> [C.Path2DItem]
buildCurveItems b r c =
  let segs = sampleFunctionSegments defaultSampleConfig (csFunc c) (csDomain c) (csBreaks c) (Just (pbYMin b, pbYMax b))
      clipped = concatMap (clipPolylineToRect b) segs
      toScreenPath pts = C.Path2DItem (polylineToPathCmds (map (dataToScreen b r) pts)) Nothing C.FillNonZero (Just (csStroke c))
  in map toScreenPath clipped

buildMarkerItem :: PlotBounds -> PlotRect -> MarkerSpec2D -> C.Path2DItem
buildMarkerItem b r m =
  let (cx, cy) = dataToScreen b r (mkPoint m)
      rad = mkRadius m
      pts = [let ang = 2.0 * pi * fromIntegral i / 16.0
             in (cx + rad * cos ang, cy + rad * sin ang)
            | i <- [0 :: Int .. 15]]
      cmds = polylineToPathCmds pts ++ [C.ClosePath]
  in C.Path2DItem cmds (Just (mkColor m)) C.FillNonZero (Just (strokeOf paperWhite 0.7))

-- Place legend box in top-right corner of the plot frame (Y-up).
buildLegendItems :: Plot2D -> PlotRect -> ([C.Path2DItem], [(Double, Double, String)], [Rect2D])
buildLegendItems p r
  | not (p2ShowLegend p) = ([], [], [])
  | null labeled = ([], [], [])
  | otherwise =
      let rowH = 12.0
          boxW = 92.0
          boxH = 8.0 + rowH * fromIntegral (length labeled)
          bx = prX0 r + prW r - boxW - 6.0
          by = prY0 r + prH r - boxH - 6.0
          bg = rectItem bx by boxW boxH (Just (rgba 1.0 1.0 1.0 0.92)) (Just (strokeOf gridGray 0.6))
          rowY i = by + boxH - 6.0 - rowH * fromIntegral i - 4.0
          swatches = [lineItem (bx + 6.0, rowY i + 3.0)
                               (bx + 20.0, rowY i + 3.0)
                               (csStroke c)
                     | (i, (c, _)) <- zip ([0 :: Int ..]) labeled]
          entries = [(bx + 24.0, rowY i - 1.0, lbl)
                    | (i, (_, lbl)) <- zip ([0 :: Int ..]) labeled]
      in (bg : swatches, entries, [Rect2D bx by boxW boxH])
  where
    labeled = [(c, lbl) | c <- p2Curves p, Just lbl <- [csLabel c]]

buildMathAnnotations
  :: PlotBounds
  -> PlotRect
  -> [Rect2D]
  -> [MathLabelSpec]
  -> C.Draw ([C.Path2DItem], [C.StampedAsset2D])
buildMathAnnotations _ _ _ [] = pure ([], [])
buildMathAnnotations b r obstacles specs = do
  measured <- mapM (\s -> measureFormula (mlCol s) (mlLatex s)) specs
  let bounds = Rect2D (prX0 r + 2.0) (prY0 r + 2.0) (prW r - 4.0) (prH r - 4.0)
      toSpec (s, m) = LabelSpec (dataToScreen b r (mlDataPt s)) m 10.0 (mlLeader s)
      placed = placeLabels bounds obstacles (map toSpec (zip specs measured))
  pure (renderPlacedLabels placed)

defaultTextSpec :: C.TextSpec
defaultTextSpec = C.TextSpec (C.FontSpec C.BundledFont 0 []) (C.ShapingSpec [] Nothing Nothing Nothing) 10

stampTextAt :: Double -> Double -> Double -> C.Color -> String -> C.Draw C.StampedAsset2D
stampTextAt x y ptSize col str = do
  asset <- C.shapeText (defaultTextSpec { C.textSizePt = ptSize }) str >>= C.assetGlyphRun col
  let (w, h) = C.assetSizePt asset
  pure (C.StampedAsset2D x y w h asset (Just col))

stampCenteredX :: Double -> Double -> Double -> C.Color -> String -> C.Draw C.StampedAsset2D
stampCenteredX cx y ptSize col str = do
  asset <- C.shapeText (defaultTextSpec { C.textSizePt = ptSize }) str >>= C.assetGlyphRun col
  let (w, h) = C.assetSizePt asset
  pure (C.StampedAsset2D (cx - 0.5 * w) y w h asset (Just col))

stampRightAligned :: Double -> Double -> Double -> C.Color -> String -> C.Draw C.StampedAsset2D
stampRightAligned rx cy ptSize col str = do
  asset <- C.shapeText (defaultTextSpec { C.textSizePt = ptSize }) str >>= C.assetGlyphRun col
  let (w, h) = C.assetSizePt asset
  pure (C.StampedAsset2D (rx - w) (cy - 0.5 * h) w h asset (Just col))

buildTextStamps
  :: Plot2D
  -> PlotBounds
  -> PlotRect
  -> Double
  -> [Double]
  -> [Double]
  -> [(Double, Double, String)]
  -> C.Draw [C.StampedAsset2D]
buildTextStamps p b r vh xTicks yTicks legendEntries = do
  titleStamps <- case p2Title p of
    Nothing -> pure []
    Just t  -> (: []) <$> stampCenteredX (prX0 r + 0.5 * prW r) (vh - 17.0) 10.0 inkBlack t
  xTickStamps <- mapM (\x ->
    let (sx, _) = dataToScreen b r (x, pbYMin b)
    in stampCenteredX sx (prY0 r - 12.0) 7.5 slateGray (formatTick x)) xTicks
  yTickStamps <- mapM (\y ->
    let (_, sy) = dataToScreen b r (pbXMin b, y)
    in stampRightAligned (prX0 r - 5.0) sy 7.5 slateGray (formatTick y)) yTicks
  xLblStamps <- case p2XLabel p of
    Nothing -> pure []
    Just xl -> (: []) <$> stampCenteredX (prX0 r + 0.5 * prW r) (prY0 r - 25.0) 8.5 inkBlack xl
  yLblStamps <- case p2YLabel p of
    Nothing -> pure []
    Just yl -> (: []) <$> stampTextAt 4.0 (prY0 r + 0.5 * prH r - 4.0) 8.5 inkBlack yl
  legStamps <- mapM (\(lx, ly, lbl) -> stampTextAt lx ly 7.5 inkBlack lbl) legendEntries
  pure (titleStamps ++ xTickStamps ++ yTickStamps ++ xLblStamps ++ yLblStamps ++ legStamps)
