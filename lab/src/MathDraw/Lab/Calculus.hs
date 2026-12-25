-- High-level 2D calculus plotting over MathDraw.Core overlays (bottom-up pt coordinates).
-- Supports two-layer publication themes (FigureTheme + composable PlotChrome).
module MathDraw.Lab.Calculus
  ( CurveSpec (..)
  , Plot2D
  , plot
  , plotWith
  , addCurve
  , addCurveAuto
  , addCurveStyled
  , addShadedIntegral
  , addPointMarker
  , addMathLabel
  , labelAt
  , labelOnCurve
  , withTheme
  , withPlotTheme
  , withChrome
  , withXRange
  , withYRange
  , withXTicks
  , withYTicks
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

import Data.Maybe (fromMaybe)
import GHC.Stack (HasCallStack)
import qualified MathDraw.Core as C
import MathDraw.Lab.Annotation
import MathDraw.Lab.Base
import MathDraw.Lab.Internal.Diagnostic
import MathDraw.Lab.Internal.Plot2D
import MathDraw.Lab.Style
import MathDraw.Lab.Theme

data CurveSpec = CurveSpec
  { csFunc   :: Double -> Double
  , csDomain :: (Double, Double)
  , csStroke :: Maybe C.StrokeStyle  -- Nothing => derive from PlotTheme at render time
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

data DirectLabelSpec = DirectLabelSpec
  { dlDataPt :: C.Pt2
  , dlOffset :: (Double, Double)
  , dlColor  :: Maybe C.Color
  , dlLatex  :: String
  }

data Plot2D = Plot2D
  { p2Curves         :: [CurveSpec]
  , p2Shades         :: [ShadeSpec]
  , p2Markers        :: [MarkerSpec2D]
  , p2MathLabels     :: [MathLabelSpec]
  , p2DirectLabels   :: [DirectLabelSpec]
  , p2Theme          :: StyleSpec
  , p2PlotTheme      :: PlotTheme
  , p2ChromeOverride :: PlotChrome
  , p2XRange         :: Maybe (Double, Double)
  , p2YRange         :: Maybe (Double, Double)
  , p2XTicks         :: Maybe [Double]
  , p2YTicks         :: Maybe [Double]
  , p2ShowAxes       :: Bool
  , p2ShowGrid       :: Bool
  , p2Title          :: Maybe String
  , p2XLabel         :: Maybe String
  , p2YLabel         :: Maybe String
  , p2Asymptotes     :: [Double]
  , p2Viewport       :: C.Viewport
  , p2ShowLegend     :: Bool
  }

defaultPlot :: CurveSpec -> Plot2D
defaultPlot c = Plot2D
  { p2Curves         = [c]
  , p2Shades         = []
  , p2Markers        = []
  , p2MathLabels     = []
  , p2DirectLabels   = []
  , p2Theme          = defaultTheme2D
  , p2PlotTheme      = themeScientific
  , p2ChromeOverride = emptyChrome
  , p2XRange         = Just (csDomain c)
  , p2YRange         = Nothing
  , p2XTicks         = Nothing
  , p2YTicks         = Nothing
  , p2ShowAxes       = False
  , p2ShowGrid       = False
  , p2Title          = Nothing
  , p2XLabel         = Nothing
  , p2YLabel         = Nothing
  , p2Asymptotes     = []
  , p2Viewport       = C.Viewport 280.0 200.0
  , p2ShowLegend     = False
  }

plot :: (Double -> Double) -> (Double, Double) -> Plot2D
plot f dom = defaultPlot (CurveSpec f dom Nothing Nothing [])

plotWith :: C.StrokeStyle -> Maybe String -> (Double -> Double) -> (Double, Double) -> Plot2D
plotWith st lbl f dom = defaultPlot (CurveSpec f dom (Just st) lbl [])

addCurve :: C.StrokeStyle -> Maybe String -> (Double -> Double) -> (Double, Double) -> Plot2D -> Plot2D
addCurve st lbl f dom p = p { p2Curves = p2Curves p ++ [CurveSpec f dom (Just st) lbl []] }

-- Add a curve styled automatically from the active PlotTheme palette and stroke scale.
addCurveAuto :: Maybe String -> (Double -> Double) -> (Double, Double) -> Plot2D -> Plot2D
addCurveAuto lbl f dom p = p { p2Curves = p2Curves p ++ [CurveSpec f dom Nothing lbl []] }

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

-- Direct inline LaTeX math label at data coordinates (tkz-fn \tkzFnText equivalent).
labelAt :: C.Pt2 -> (Double, Double) -> Maybe C.Color -> String -> Plot2D -> Plot2D
labelAt pt offset mCol tex p =
  p { p2DirectLabels = p2DirectLabels p ++ [DirectLabelSpec pt offset mCol tex] }

-- Direct inline LaTeX math label anchored on the primary curve at x.
labelOnCurve :: Double -> (Double, Double) -> Maybe C.Color -> String -> Plot2D -> Plot2D
labelOnCurve x offset mCol tex p =
  case p2Curves p of
    []      -> p
    (c : _) -> labelAt (x, csFunc c x) offset mCol tex p

withTheme :: StyleSpec -> Plot2D -> Plot2D
withTheme th p = p { p2Theme = th }

withPlotTheme :: PlotTheme -> Plot2D -> Plot2D
withPlotTheme pt p = p { p2PlotTheme = pt }

withChrome :: PlotChrome -> Plot2D -> Plot2D
withChrome ch p = p { p2ChromeOverride = p2ChromeOverride p <> ch }

withXRange :: (Double, Double) -> Plot2D -> Plot2D
withXRange r p = p { p2XRange = Just r }

withYRange :: (Double, Double) -> Plot2D -> Plot2D
withYRange r p = p { p2YRange = Just r }

withXTicks :: [Double] -> Plot2D -> Plot2D
withXTicks ts p = p { p2XTicks = Just ts }

withYTicks :: [Double] -> Plot2D -> Plot2D
withYTicks ts p = p { p2YTicks = Just ts }

withAxes :: Plot2D -> Plot2D
withAxes p = p { p2ShowAxes = True }

withGrid :: Plot2D -> Plot2D
withGrid p = p { p2ShowGrid = True, p2ChromeOverride = p2ChromeOverride p <> gridMajor }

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
withLegend p = p { p2ShowLegend = True, p2ChromeOverride = p2ChromeOverride p <> legendBox }

resolveCurveStroke :: PlotTheme -> Int -> CurveSpec -> C.StrokeStyle
resolveCurveStroke pt idx c =
  case csStroke c of
    Just st -> st
    Nothing ->
      let fig = ptFigure pt
          ss  = ftStrokeScale fig
          col = figureAccent fig idx
          w   = if idx == 0 then ssThick ss else ssSemiThick ss
          dash = if pt == themeMonograph then figureMonographDash idx else []
      in if null dash
         then strokeOf col w
         else dashedStroke col w dash

render2d :: HasCallStack => Plot2D -> Figure
render2d p = do
  bounds <- validateAndBuildBounds p
  let pt     = p2PlotTheme p
      fig    = ptFigure pt
      chrome = resolvePlotChrome (ptChrome pt) (p2ChromeOverride p)
      resolvedCurves = [c { csStroke = Just (resolveCurveStroke pt i c) } | (i, c) <- zip [0 ..] (p2Curves p)]
      p' = p { p2Curves = resolvedCurves }
  case rpcAxisLayout chrome of
    AxesBoxed       -> renderBoxed2D p' fig chrome bounds
    AxesOriginCross -> renderOriginCross2D p' fig chrome bounds
    AxesHalfOpen    -> renderHalfOpen2D p' fig chrome bounds

-- ============================================================================
-- Boxed Scientific Layout (preserves classic Lab / Matplotlib-like rendering)
-- ============================================================================

renderBoxed2D :: Plot2D -> FigureTheme -> ResolvedPlotChrome -> PlotBounds -> Figure
renderBoxed2D p fig chrome bounds = do
  let vp@(C.Viewport vw vh) = p2Viewport p
      pal = ftPalette fig
      ss  = ftStrokeScale fig
      rect = computeBoxedPlotRect vp (p2Title p) (p2XLabel p) (p2YLabel p)
      bgItem = rectItem 0.0 0.0 vw vh (Just (fpBackground pal)) Nothing
      frameItem = rectItem (prX0 rect) (prY0 rect) (prW rect) (prH rect) Nothing (Just (strokeOf axisGray (ssThin ss)))
      xTicks = fromMaybe (niceTicks (pbXMin bounds, pbXMax bounds) 6) (p2XTicks p)
      yTicks = fromMaybe (niceTicks (pbYMin bounds, pbYMax bounds) 5) (p2YTicks p)
      showGrid = rpcGrid chrome == GridMajor || p2ShowGrid p
      gridItems = if showGrid then buildGridItems fig bounds rect xTicks yTicks False else []
      axisItems = if p2ShowAxes p then buildOriginLines bounds rect (strokeOf axisGray 0.85) else []
      shadeItems = concatMap (buildShadeItems bounds rect) (p2Shades p)
      asymItems = buildAsymptoteItems fig bounds rect (p2Asymptotes p)
      curveItems = concatMap (buildCurveItems bounds rect) (p2Curves p)
      markerItems = map (buildMarkerItem bounds rect) (p2Markers p)
      showLeg = rpcLegend chrome == LegendBox
      (legendItems, legendEntries, legendRect) = if showLeg then buildLegendItems p rect else ([], [], [])
  (annItems, annStamps) <- buildMathAnnotations bounds rect legendRect (p2MathLabels p)
  directStamps <- buildDirectLabelStamps fig bounds rect (p2DirectLabels p)
  stamps <- buildBoxedTextStamps p fig bounds rect vh xTicks yTicks legendEntries
  let allItems = [bgItem] ++ gridItems ++ shadeItems ++ axisItems ++ asymItems
                 ++ curveItems ++ markerItems ++ [frameItem] ++ legendItems ++ annItems
      layer = C.Overlay2DLayer Nothing C.FillNonZero 1.0
                (map C.OverlayPath allItems ++ map C.OverlayStamp (stamps ++ annStamps ++ directStamps))
  C.renderOverlay vp layer

-- ============================================================================
-- Open Origin-Cross Layout (TeX / tkz-fn / PGFPlots textbook & monograph style)
-- ============================================================================

renderOriginCross2D :: Plot2D -> FigureTheme -> ResolvedPlotChrome -> PlotBounds -> Figure
renderOriginCross2D p fig chrome bounds = do
  let vp@(C.Viewport vw vh) = p2Viewport p
      pal = ftPalette fig
      ss  = ftStrokeScale fig
      ov  = rpcOvershootPt chrome
      padL = 18.0
      padR = 16.0 + ov
      padB = 18.0
      padT = maybe (14.0 + ov) (const (24.0 + ov)) (p2Title p)
      rect = PlotRect padL padB (max 20.0 (vw - padL - padR)) (max 20.0 (vh - padB - padT))
      bgItem = rectItem 0.0 0.0 vw vh (Just (fpBackground pal)) Nothing
      xTicks = fromMaybe (niceTicks (pbXMin bounds, pbXMax bounds) 7) (p2XTicks p)
      yTicks = fromMaybe (niceTicks (pbYMin bounds, pbYMax bounds) 6) (p2YTicks p)
      showGrid = rpcGrid chrome == GridMajor
      gridItems = if showGrid then buildGridItems fig bounds rect xTicks yTicks True else []

      -- Clamp axis crossing to plot bounds if 0 lies outside [min, max].
      xAxisY = min (pbYMax bounds) (max (pbYMin bounds) 0.0)
      yAxisX = min (pbXMax bounds) (max (pbXMin bounds) 0.0)
      (ox, oy) = dataToScreen bounds rect (yAxisX, xAxisY)
      negOv = if rpcArrows chrome == ArrowsBoth then ov else 4.0
      xStart = prX0 rect - negOv
      xEnd   = prX0 rect + prW rect + ov
      yStart = prY0 rect - negOv
      yEnd   = prY0 rect + prH rect + ov
      axisSt = strokeOf (fpInk pal) (ssThin ss)
      trimEnd = case rpcArrows chrome of
        ArrowsNone -> 0.0
        _          -> 2.0
      trimStart = case rpcArrows chrome of
        ArrowsBoth -> 2.0
        _          -> 0.0
      axisLines =
        [ lineItem (xStart + trimStart, oy) (xEnd - trimEnd, oy) axisSt
        , lineItem (ox, yStart + trimStart) (ox, yEnd - trimEnd) axisSt
        ]
      arrowItems = buildArrowTips fig chrome (xStart, xEnd, oy) (yStart, yEnd, ox)

      thHalf = rpcTickHalfPt chrome
      tickSt = strokeOf (fpInk pal) (ssThin ss * 0.85)
      xTickVals = [x | x <- xTicks, abs (x - yAxisX) > 1.0e-9]
      yTickVals = [y | y <- yTicks, abs (y - xAxisY) > 1.0e-9]
      xTickLines =
        [ let (sx, _) = dataToScreen bounds rect (x, xAxisY)
          in lineItem (sx, oy - thHalf) (sx, oy + thHalf) tickSt
        | x <- xTickVals ]
      yTickLines =
        [ let (_, sy) = dataToScreen bounds rect (yAxisX, y)
          in lineItem (ox - thHalf, sy) (ox + thHalf, sy) tickSt
        | y <- yTickVals ]

      shadeItems = concatMap (buildShadeItems bounds rect) (p2Shades p)
      asymItems = buildAsymptoteItems fig bounds rect (p2Asymptotes p)
      curveItems = concatMap (buildCurveItems bounds rect) (p2Curves p)
      markerItems = map (buildMarkerItem bounds rect) (p2Markers p)
      showLeg = rpcLegend chrome == LegendBox
      (legendItems, legendEntries, legendRect) = if showLeg then buildLegendItems p rect else ([], [], [])

  (annItems, annStamps) <- buildMathAnnotations bounds rect legendRect (p2MathLabels p)
  directStamps <- buildDirectLabelStamps fig bounds rect (p2DirectLabels p)
  (tickPills, tickStamps) <- buildOpenTickStamps fig chrome bounds rect (ox, oy) xAxisY yAxisX xTickVals yTickVals
  tipStamps <- buildAxisTipStamps p fig (xEnd, oy) (ox, yEnd)
  titleStamps <- buildTitleStamp p fig rect vh
  legStamps <- mapM (\(lx, ly, lbl) -> stampTextAt lx ly 7.5 (fpInk pal) lbl) legendEntries

  let allPaths = [bgItem] ++ gridItems ++ shadeItems ++ axisLines ++ arrowItems
                 ++ xTickLines ++ yTickLines ++ asymItems ++ curveItems ++ markerItems
                 ++ tickPills ++ legendItems ++ annItems
      allStamps = tickStamps ++ tipStamps ++ titleStamps ++ legStamps ++ annStamps ++ directStamps
      layer = C.Overlay2DLayer Nothing C.FillNonZero 1.0
                (map C.OverlayPath allPaths ++ map C.OverlayStamp allStamps)
  C.renderOverlay vp layer

-- ============================================================================
-- Half-Open L-Frame Layout (bottom + left spines only, Tufte / journal style)
-- ============================================================================

renderHalfOpen2D :: Plot2D -> FigureTheme -> ResolvedPlotChrome -> PlotBounds -> Figure
renderHalfOpen2D p fig chrome bounds = do
  let vp@(C.Viewport vw vh) = p2Viewport p
      pal = ftPalette fig
      ss  = ftStrokeScale fig
      ov  = rpcOvershootPt chrome
      rect = computeBoxedPlotRect vp (p2Title p) (p2XLabel p) (p2YLabel p)
      bgItem = rectItem 0.0 0.0 vw vh (Just (fpBackground pal)) Nothing
      xTicks = fromMaybe (niceTicks (pbXMin bounds, pbXMax bounds) 6) (p2XTicks p)
      yTicks = fromMaybe (niceTicks (pbYMin bounds, pbYMax bounds) 5) (p2YTicks p)
      showGrid = rpcGrid chrome == GridMajor
      gridItems = if showGrid then buildGridItems fig bounds rect xTicks yTicks False else []
      x0 = prX0 rect
      y0 = prY0 rect
      xEnd = x0 + prW rect + ov
      yEnd = y0 + prH rect + ov
      axisSt = strokeOf (fpInk pal) (ssThin ss)
      spines =
        [ lineItem (x0, y0) (xEnd, y0) axisSt
        , lineItem (x0, y0) (x0, yEnd) axisSt
        ]
      thHalf = max 2.0 (rpcTickHalfPt chrome)
      tickSt = strokeOf (fpInk pal) (ssThin ss * 0.85)
      xTickLines =
        [ let (sx, _) = dataToScreen bounds rect (x, pbYMin bounds)
          in lineItem (sx, y0) (sx, y0 - thHalf) tickSt
        | x <- xTicks ]
      yTickLines =
        [ let (_, sy) = dataToScreen bounds rect (pbXMin bounds, y)
          in lineItem (x0, sy) (x0 - thHalf, sy) tickSt
        | y <- yTicks ]
      shadeItems = concatMap (buildShadeItems bounds rect) (p2Shades p)
      asymItems = buildAsymptoteItems fig bounds rect (p2Asymptotes p)
      curveItems = concatMap (buildCurveItems bounds rect) (p2Curves p)
      markerItems = map (buildMarkerItem bounds rect) (p2Markers p)
      showLeg = rpcLegend chrome == LegendBox
      (legendItems, legendEntries, legendRect) = if showLeg then buildLegendItems p rect else ([], [], [])
  (annItems, annStamps) <- buildMathAnnotations bounds rect legendRect (p2MathLabels p)
  directStamps <- buildDirectLabelStamps fig bounds rect (p2DirectLabels p)
  stamps <- buildBoxedTextStamps p fig bounds rect vh xTicks yTicks legendEntries
  let allItems = [bgItem] ++ gridItems ++ shadeItems ++ spines ++ xTickLines ++ yTickLines
                 ++ asymItems ++ curveItems ++ markerItems ++ legendItems ++ annItems
      layer = C.Overlay2DLayer Nothing C.FillNonZero 1.0
                (map C.OverlayPath allItems ++ map C.OverlayStamp (stamps ++ annStamps ++ directStamps))
  C.renderOverlay vp layer

-- ============================================================================
-- Shared Helpers
-- ============================================================================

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

computeBoxedPlotRect :: C.Viewport -> Maybe String -> Maybe String -> Maybe String -> PlotRect
computeBoxedPlotRect (C.Viewport vw vh) mTitle mXLabel mYLabel =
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

arrowHeadPath :: ArrowTip -> C.Pt2 -> (Double, Double) -> C.Color -> [C.Path2DItem]
arrowHeadPath TipNone _ _ _ = []
arrowHeadPath tip (tx, ty) (ux, uy) col =
  let nx = -uy
      ny = ux
      (len, halfW, notchFrac) = case tip of
        TipStealth -> (5.5, 2.0, 0.72)
        TipLatex   -> (5.2, 1.7, 1.0)
      bx = tx - len * ux
      by = ty - len * uy
      pLeft  = (bx + halfW * nx, by + halfW * ny)
      pRight = (bx - halfW * nx, by - halfW * ny)
      cmds =
        if notchFrac < 0.99
          then
            let pNotch = (tx - notchFrac * len * ux, ty - notchFrac * len * uy)
            in [C.MoveTo (tx, ty), C.LineTo pLeft, C.LineTo pNotch, C.LineTo pRight, C.ClosePath]
          else [C.MoveTo (tx, ty), C.LineTo pLeft, C.LineTo pRight, C.ClosePath]
  in [C.Path2DItem cmds (Just col) C.FillNonZero Nothing]

buildArrowTips :: FigureTheme -> ResolvedPlotChrome -> (Double, Double, Double) -> (Double, Double, Double) -> [C.Path2DItem]
buildArrowTips fig chrome (xStart, xEnd, oy) (yStart, yEnd, ox) =
  let tip = ftArrowTip fig
      col = fpInk (ftPalette fig)
  in case rpcArrows chrome of
       ArrowsNone -> []
       ArrowsPositive ->
         arrowHeadPath tip (xEnd, oy) (1.0, 0.0) col
         ++ arrowHeadPath tip (ox, yEnd) (0.0, 1.0) col
       ArrowsBoth ->
         arrowHeadPath tip (xEnd, oy) (1.0, 0.0) col
         ++ arrowHeadPath tip (xStart, oy) (-1.0, 0.0) col
         ++ arrowHeadPath tip (ox, yEnd) (0.0, 1.0) col
         ++ arrowHeadPath tip (ox, yStart) (0.0, -1.0) col

buildGridItems :: FigureTheme -> PlotBounds -> PlotRect -> [Double] -> [Double] -> Bool -> [C.Path2DItem]
buildGridItems fig b r xTicks yTicks skipZero =
  let st = strokeOf (fpGrid (ftPalette fig)) (ssVeryThin (ftStrokeScale fig))
      vLines = [lineItem (dataToScreen b r (x, pbYMin b)) (dataToScreen b r (x, pbYMax b)) st
               | x <- xTicks, not skipZero || abs x > 1.0e-9]
      hLines = [lineItem (dataToScreen b r (pbXMin b, y)) (dataToScreen b r (pbXMax b, y)) st
               | y <- yTicks, not skipZero || abs y > 1.0e-9]
  in vLines ++ hLines

buildOriginLines :: PlotBounds -> PlotRect -> C.StrokeStyle -> [C.Path2DItem]
buildOriginLines b r st =
  let xAxis = [lineItem (dataToScreen b r (pbXMin b, 0.0)) (dataToScreen b r (pbXMax b, 0.0)) st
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

buildAsymptoteItems :: FigureTheme -> PlotBounds -> PlotRect -> [Double] -> [C.Path2DItem]
buildAsymptoteItems fig b r xs =
  let st = dashedStroke (fpAsymptote (ftPalette fig)) (ssThin (ftStrokeScale fig)) [2.8, 2.0]
      inside x = x > pbXMin b && x < pbXMax b
  in [lineItem (dataToScreen b r (x, pbYMin b)) (dataToScreen b r (x, pbYMax b)) st | x <- xs, inside x]

buildCurveItems :: PlotBounds -> PlotRect -> CurveSpec -> [C.Path2DItem]
buildCurveItems b r c =
  let st = fromMaybe (strokeOf steelBlue 1.4) (csStroke c)
      segs = sampleFunctionSegments defaultSampleConfig (csFunc c) (csDomain c) (csBreaks c) (Just (pbYMin b, pbYMax b))
      clipped = concatMap (clipPolylineToRect b) segs
      toScreenPath pts = C.Path2DItem (polylineToPathCmds (map (dataToScreen b r) pts)) Nothing C.FillNonZero (Just st)
  in map toScreenPath clipped

buildMarkerItem :: PlotBounds -> PlotRect -> MarkerSpec2D -> C.Path2DItem
buildMarkerItem b r m =
  let (cx, cy) = dataToScreen b r (mkPoint m)
      rad = mkRadius m
      k = 0.5522847498307936 * rad
      cmds =
        [ C.MoveTo (cx + rad, cy)
        , C.CubicTo (cx + rad, cy + k) (cx + k, cy + rad) (cx, cy + rad)
        , C.CubicTo (cx - k, cy + rad) (cx - rad, cy + k) (cx - rad, cy)
        , C.CubicTo (cx - rad, cy - k) (cx - k, cy - rad) (cx, cy - rad)
        , C.CubicTo (cx + k, cy - rad) (cx + rad, cy - k) (cx + rad, cy)
        , C.ClosePath
        ]
  in C.Path2DItem cmds (Just (mkColor m)) C.FillNonZero (Just (strokeOf paperWhite 0.7))

buildLegendItems :: Plot2D -> PlotRect -> ([C.Path2DItem], [(Double, Double, String)], [Rect2D])
buildLegendItems p r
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
                               (fromMaybe (strokeOf steelBlue 1.4) (csStroke c))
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

-- Ensure a formula string is wrapped in inline math delimiters if not already.
ensureMathMode :: String -> String
ensureMathMode s =
  case s of
    ('$' : _) -> s
    _         -> "$" ++ s ++ "$"

buildDirectLabelStamps :: FigureTheme -> PlotBounds -> PlotRect -> [DirectLabelSpec] -> C.Draw [C.StampedAsset2D]
buildDirectLabelStamps fig b r = mapM $ \d -> do
  let (sx, sy) = dataToScreen b r (dlDataPt d)
      (dx, dy) = dlOffset d
      col = fromMaybe (fpInk (ftPalette fig)) (dlColor d)
      sc  = if ftTypography fig == TypoTeXMath then ftLabelScale fig else 0.85
  a <- C.assetFormula C.FormulaLaTeX (ensureMathMode (dlLatex d))
  let (w0, h0) = C.assetSizePt a
      (w, h) = (w0 * sc, h0 * sc)
  pure (C.StampedAsset2D (sx + dx) (sy + dy) w h a (Just col))

formatTexTick :: Double -> String
formatTexTick v
  | abs v < 1.0e-9 = "$0$"
  | v < 0.0        = "$-" ++ formatTick (abs v) ++ "$"
  | otherwise      = "$" ++ formatTick v ++ "$"

mkTickPill :: TickBackground -> Double -> Double -> Double -> Double -> [C.Path2DItem]
mkTickPill TickBgTransparent _ _ _ _ = []
mkTickPill TickBgHalo x y w h =
  let pad = 1.4
  in [rectItem (x - pad) (y - pad) (w + 2.0 * pad) (h + 2.0 * pad) (Just (rgba 1.0 1.0 1.0 0.88)) Nothing]

stampTickAsset :: FigureTheme -> C.Color -> Double -> C.Draw (C.Asset2D, Double, Double)
stampTickAsset fig col v =
  case ftTypography fig of
    TypoTeXMath -> do
      a <- C.assetFormula C.FormulaLaTeX (formatTexTick v)
      let (w0, h0) = C.assetSizePt a
          sc = ftTickScale fig
      pure (a, w0 * sc, h0 * sc)
    TypoSans -> do
      a <- C.shapeText (defaultTextSpec { C.textSizePt = ftTickScale fig }) (formatTick v) >>= C.assetGlyphRun col
      let (w, h) = C.assetSizePt a
      pure (a, w, h)

buildOpenTickStamps
  :: FigureTheme
  -> ResolvedPlotChrome
  -> PlotBounds
  -> PlotRect
  -> C.Pt2
  -> Double
  -> Double
  -> [Double]
  -> [Double]
  -> C.Draw ([C.Path2DItem], [C.StampedAsset2D])
buildOpenTickStamps fig chrome b r (ox, oy) xAxisY yAxisX xTickVals yTickVals = do
  let col    = fpInk (ftPalette fig)
      thHalf = rpcTickHalfPt chrome
      bgMode = rpcTickBackground chrome
  xPairs <- mapM (\x -> do
    let (sx, _) = dataToScreen b r (x, xAxisY)
    (a, w, h) <- stampTickAsset fig col x
    let lx = sx - 0.5 * w
        ly = oy - thHalf - h - 2.8
    pure (mkTickPill bgMode lx ly w h, C.StampedAsset2D lx ly w h a (Just col))
    ) xTickVals
  yPairs <- mapM (\y -> do
    let (_, sy) = dataToScreen b r (yAxisX, y)
    (a, w, h) <- stampTickAsset fig col y
    let lx = ox - thHalf - w - 3.2
        ly = sy - 0.5 * h
    pure (mkTickPill bgMode lx ly w h, C.StampedAsset2D lx ly w h a (Just col))
    ) yTickVals
  -- Tucked origin '0' when (0, 0) lies inside the plot domain.
  originPair <-
    if abs xAxisY < 1.0e-9 && abs yAxisX < 1.0e-9
      then do
        (a0, w0, h0) <- stampTickAsset fig col 0.0
        let ox0 = ox - w0 - 3.5
            oy0 = oy - h0 - 3.2
        pure (mkTickPill bgMode ox0 oy0 w0 h0, [C.StampedAsset2D ox0 oy0 w0 h0 a0 (Just col)])
      else pure ([], [])
  let pills  = concatMap fst xPairs ++ concatMap fst yPairs ++ fst originPair
      stamps = map snd xPairs ++ map snd yPairs ++ snd originPair
  pure (pills, stamps)

buildAxisTipStamps :: Plot2D -> FigureTheme -> C.Pt2 -> C.Pt2 -> C.Draw [C.StampedAsset2D]
buildAxisTipStamps p fig (xEnd, oy) (ox, yEnd) = do
  let col = fpInk (ftPalette fig)
      xLbl = fromMaybe "x" (p2XLabel p)
      yLbl = fromMaybe "y" (p2YLabel p)
  xStamp <- case ftTypography fig of
    TypoTeXMath -> do
      a <- C.assetFormula C.FormulaLaTeX (ensureMathMode xLbl)
      let (w0, h0) = C.assetSizePt a
          sc = ftLabelScale fig
          (w, h) = (w0 * sc, h0 * sc)
      pure (C.StampedAsset2D (xEnd + 3.0) (oy - 0.5 * h) w h a (Just col))
    TypoSans -> stampTextAt (xEnd + 3.0) (oy - 4.0) (ftLabelScale fig) col xLbl
  yStamp <- case ftTypography fig of
    TypoTeXMath -> do
      a <- C.assetFormula C.FormulaLaTeX (ensureMathMode yLbl)
      let (w0, h0) = C.assetSizePt a
          sc = ftLabelScale fig
          (w, h) = (w0 * sc, h0 * sc)
      pure (C.StampedAsset2D (ox - 0.5 * w) (yEnd + 3.0) w h a (Just col))
    TypoSans -> stampCenteredX ox (yEnd + 3.0) (ftLabelScale fig) col yLbl
  pure [xStamp, yStamp]

buildTitleStamp :: Plot2D -> FigureTheme -> PlotRect -> Double -> C.Draw [C.StampedAsset2D]
buildTitleStamp p fig r vh =
  case p2Title p of
    Nothing -> pure []
    Just t  -> (: []) <$> stampCenteredX (prX0 r + 0.5 * prW r) (vh - 15.0) (ftTitlePt fig) (fpInk (ftPalette fig)) t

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

buildBoxedTextStamps
  :: Plot2D
  -> FigureTheme
  -> PlotBounds
  -> PlotRect
  -> Double
  -> [Double]
  -> [Double]
  -> [(Double, Double, String)]
  -> C.Draw [C.StampedAsset2D]
buildBoxedTextStamps p fig b r vh xTicks yTicks legendEntries = do
  let pal = ftPalette fig
  titleStamps <- case p2Title p of
    Nothing -> pure []
    Just t  -> (: []) <$> stampCenteredX (prX0 r + 0.5 * prW r) (vh - 17.0) (ftTitlePt fig) (fpInk pal) t
  xTickStamps <- mapM (\x -> do
    let (sx, _) = dataToScreen b r (x, pbYMin b)
    (a, w, h) <- stampTickAsset fig (fpMutedInk pal) x
    pure (C.StampedAsset2D (sx - 0.5 * w) (prY0 r - h - 4.5) w h a (Just (fpMutedInk pal)))
    ) xTicks
  yTickStamps <- mapM (\y -> do
    let (_, sy) = dataToScreen b r (pbXMin b, y)
    (a, w, h) <- stampTickAsset fig (fpMutedInk pal) y
    pure (C.StampedAsset2D (prX0 r - w - 5.0) (sy - 0.5 * h) w h a (Just (fpMutedInk pal)))
    ) yTicks
  xLblStamps <- case p2XLabel p of
    Nothing -> pure []
    Just xl -> (: []) <$> stampCenteredX (prX0 r + 0.5 * prW r) (prY0 r - 25.0) 8.5 (fpInk pal) xl
  yLblStamps <- case p2YLabel p of
    Nothing -> pure []
    Just yl -> (: []) <$> stampTextAt 4.0 (prY0 r + 0.5 * prH r - 4.0) 8.5 (fpInk pal) yl
  legStamps <- mapM (\(lx, ly, lbl) -> stampTextAt lx ly 7.5 (fpInk pal) lbl) legendEntries
  pure (titleStamps ++ xTickStamps ++ yTickStamps ++ xLblStamps ++ yLblStamps ++ legStamps)
