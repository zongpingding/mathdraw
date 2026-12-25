-- Planar ODE vector fields, bidirectional RK4 streamlines, scalar contours, and colorbars.
module MathDraw.Lab.VectorFields
  ( StopReason (..)
  , IntegrateSpec (..)
  , defaultIntegrateSpec
  , Streamline (..)
  , integrateRK4Dir
  , integrateStreamline
  , ArrowSample (..)
  , sampleVectorGrid
  , ContourSegment (..)
  , marchingSquares
  , finiteDiffGrad
  , colorRamp
  , FieldPlot2D
  , fieldPlot2d
  , withFieldArrows
  , withStreamlines
  , withContours
  , withColorbar
  , withFieldTitle
  , withFieldLabels
  , withFieldViewport
  , withFieldPoints
  , renderField2d
  ) where

import GHC.Stack (HasCallStack)
import qualified MathDraw.Core as C
import MathDraw.Lab.Base
import MathDraw.Lab.Internal.Diagnostic
import MathDraw.Lab.Internal.Plot2D

data StopReason
  = StopMaxSteps
  | StopOutOfBounds
  | StopNearZero
  | StopNonFinite
  deriving (Show, Eq)

data IntegrateSpec = IntegrateSpec
  { intStep     :: Double
  , intMaxSteps :: Int
  , intBounds   :: ((Double, Double), (Double, Double))
  , intSpeedEps :: Double
  } deriving (Show, Eq)

defaultIntegrateSpec :: ((Double, Double), (Double, Double)) -> IntegrateSpec
defaultIntegrateSpec bnds = IntegrateSpec
  { intStep     = 0.04
  , intMaxSteps = 400
  , intBounds   = bnds
  , intSpeedEps = 1.0e-4
  }

data Streamline = Streamline
  { streamPoints       :: [C.Pt2]
  , streamStopForward  :: StopReason
  , streamStopBackward :: StopReason
  } deriving (Show, Eq)

inBounds :: ((Double, Double), (Double, Double)) -> C.Pt2 -> Bool
inBounds ((x0, x1), (y0, y1)) (x, y) =
  x >= x0 && x <= x1 && y >= y0 && y <= y1

finitePt :: C.Pt2 -> Bool
finitePt (x, y) = isFiniteDouble x && isFiniteDouble y

vecNorm2 :: (Double, Double) -> Double
vecNorm2 (vx, vy) = sqrt (vx * vx + vy * vy)

rk4Step :: (Double -> Double -> (Double, Double)) -> Double -> C.Pt2 -> Maybe C.Pt2
rk4Step f h (x, y) =
  let (k1x, k1y) = f x y
      (k2x, k2y) = f (x + 0.5 * h * k1x) (y + 0.5 * h * k1y)
      (k3x, k3y) = f (x + 0.5 * h * k2x) (y + 0.5 * h * k2y)
      (k4x, k4y) = f (x + h * k3x) (y + h * k3y)
      nx = x + (h / 6.0) * (k1x + 2.0 * k2x + 2.0 * k3x + k4x)
      ny = y + (h / 6.0) * (k1y + 2.0 * k2y + 2.0 * k3y + k4y)
  in if finitePt (nx, ny) then Just (nx, ny) else Nothing

-- Integrate one direction (dir = 1.0 forward, -1.0 backward) with explicit stop reasons.
integrateRK4Dir
  :: IntegrateSpec
  -> (Double -> Double -> (Double, Double))
  -> Double
  -> C.Pt2
  -> ([C.Pt2], StopReason)
integrateRK4Dir spec f dir seed = go 0 seed [seed]
  where
    h = dir * abs (intStep spec)
    go k pt acc
      | not (finitePt pt) = (reverse acc, StopNonFinite)
      | not (inBounds (intBounds spec) pt) = (reverse acc, StopOutOfBounds)
      | k >= intMaxSteps spec = (reverse acc, StopMaxSteps)
      | otherwise =
          let v = f (fst pt) (snd pt)
          in if not (finitePt v)
               then (reverse acc, StopNonFinite)
               else if vecNorm2 v < intSpeedEps spec
                      then (reverse acc, StopNearZero)
                      else case rk4Step f h pt of
                             Nothing  -> (reverse acc, StopNonFinite)
                             Just nxt -> go (k + 1) nxt (nxt : acc)

-- Bidirectional RK4 streamline from a seed point.
integrateStreamline
  :: IntegrateSpec
  -> (Double -> Double -> (Double, Double))
  -> C.Pt2
  -> Streamline
integrateStreamline spec f seed =
  let (bwd, stopB) = integrateRK4Dir spec f (-1.0) seed
      (fwd, stopF) = integrateRK4Dir spec f 1.0 seed
      pts = reverse (drop 1 bwd) ++ fwd
  in Streamline pts stopF stopB

data ArrowSample = ArrowSample
  { arrowBase :: C.Pt2
  , arrowTip  :: C.Pt2
  , arrowMag  :: Double
  } deriving (Show, Eq)

-- Sample a normalized vector field on a uniform grid without altering the underlying ODE.
-- Near-zero and non-finite vectors are skipped cleanly (zero NaN output).
sampleVectorGrid
  :: ((Double, Double), (Double, Double))
  -> (Int, Int)
  -> Double
  -> (Double -> Double -> (Double, Double))
  -> [ArrowSample]
sampleVectorGrid ((x0, x1), (y0, y1)) (nx, ny) arrowLen f
  | nx < 1 || ny < 1 = []
  | otherwise =
      let xs = gridCoords x0 x1 nx
          ys = gridCoords y0 y1 ny
          mk x y =
            let (vx, vy) = f x y
                mag = vecNorm2 (vx, vy)
            in if finitePt (vx, vy) && isFiniteDouble mag && mag > 1.0e-9
                 then
                   let ux = vx / mag
                       uy = vy / mag
                       half = 0.5 * arrowLen
                   in [ArrowSample (x - half * ux, y - half * uy) (x + half * ux, y + half * uy) mag]
                 else []
      in [a | y <- ys, x <- xs, a <- mk x y]

gridCoords :: Double -> Double -> Int -> [Double]
gridCoords a b n
  | n <= 1    = [0.5 * (a + b)]
  | otherwise = [a + (b - a) * (fromIntegral i + 0.5) / fromIntegral n | i <- [0 .. n - 1]]

data ContourSegment = ContourSegment
  { segLevel :: Double
  , segStart :: C.Pt2
  , segEnd   :: C.Pt2
  } deriving (Show, Eq)

interpEdge :: Double -> C.Pt2 -> Double -> C.Pt2 -> Double -> C.Pt2
interpEdge lvl (x0, y0) v0 (x1, y1) v1 =
  let dv = v1 - v0
      t = if abs dv < 1.0e-12 then 0.5 else max 0.0 (min 1.0 ((lvl - v0) / dv))
  in (x0 + t * (x1 - x0), y0 + t * (y1 - y0))

cellContour :: Double -> C.Pt2 -> C.Pt2 -> C.Pt2 -> C.Pt2 -> Double -> Double -> Double -> Double -> [ContourSegment]
cellContour lvl p00 p10 p11 p01 v00 v10 v11 v01 =
  let b0 = if v00 >= lvl then 1 else 0 :: Int
      b1 = if v10 >= lvl then 2 else 0
      b2 = if v11 >= lvl then 4 else 0
      b3 = if v01 >= lvl then 8 else 0
      idx = b0 + b1 + b2 + b3
      e0 = interpEdge lvl p00 v00 p10 v10
      e1 = interpEdge lvl p10 v10 p11 v11
      e2 = interpEdge lvl p01 v01 p11 v11
      e3 = interpEdge lvl p00 v00 p01 v01
      mk a b = ContourSegment lvl a b
  in case idx of
       1  -> [mk e3 e0]
       2  -> [mk e0 e1]
       3  -> [mk e3 e1]
       4  -> [mk e1 e2]
       5  -> [mk e3 e2, mk e0 e1]
       6  -> [mk e0 e2]
       7  -> [mk e3 e2]
       8  -> [mk e2 e3]
       9  -> [mk e0 e2]
       10 -> [mk e0 e3, mk e1 e2]
       11 -> [mk e1 e2]
       12 -> [mk e1 e3]
       13 -> [mk e0 e1]
       14 -> [mk e0 e3]
       _  -> []

-- Extract scalar contour segments via marching squares over a regular grid.
marchingSquares
  :: ((Double, Double), (Double, Double))
  -> (Int, Int)
  -> [Double]
  -> (Double -> Double -> Double)
  -> [ContourSegment]
marchingSquares ((x0, x1), (y0, y1)) (nx, ny) levels scalarFn
  | nx < 1 || ny < 1 = []
  | otherwise =
      let dx = (x1 - x0) / fromIntegral nx
          dy = (y1 - y0) / fromIntegral ny
          val i j =
            let x = x0 + fromIntegral i * dx
                y = y0 + fromIntegral j * dy
            in ((x, y), scalarFn x y)
          cell i j lvl =
            let (p00, v00) = val i j
                (p10, v10) = val (i + 1) j
                (p11, v11) = val (i + 1) (j + 1)
                (p01, v01) = val i (j + 1)
            in if all isFiniteDouble [v00, v10, v11, v01]
                 then cellContour lvl p00 p10 p11 p01 v00 v10 v11 v01
                 else []
      in [s | lvl <- levels, j <- [0 .. ny - 1], i <- [0 .. nx - 1], s <- cell i j lvl]

-- Central finite-difference gradient of a smooth 2D scalar field.
finiteDiffGrad :: Double -> (Double -> Double -> Double) -> Double -> Double -> (Double, Double)
finiteDiffGrad eps f x y =
  let h = abs eps
      dfdx = (f (x + h) y - f (x - h) y) / (2.0 * h)
      dfdy = (f x (y + h) - f x (y - h)) / (2.0 * h)
  in (dfdx, dfdy)

-- Continuous perceptual ramp in [0, 1]: deep blue -> teal -> gold -> crimson.
colorRamp :: Double -> C.Color
colorRamp t0 =
  let t = max 0.0 (min 1.0 t0)
      lerp a b u = a + (b - a) * u
      mix (C.Color r1 g1 b1 _) (C.Color r2 g2 b2 _) u =
        C.Color (lerp r1 r2 u) (lerp g1 g2 u) (lerp b1 b2 u) 1.0
      c0 = rgb 0.14 0.30 0.62
      c1 = rgb 0.16 0.62 0.62
      c2 = rgb 0.90 0.68 0.18
      c3 = rgb 0.78 0.22 0.22
  in if t < 0.333
       then mix c0 c1 (t / 0.333)
       else if t < 0.666
              then mix c1 c2 ((t - 0.333) / 0.333)
              else mix c2 c3 ((t - 0.666) / 0.334)

data FieldPlot2D = FieldPlot2D
  { fpBounds      :: ((Double, Double), (Double, Double))
  , fpArrows      :: [ArrowSample]
  , fpArrowColor  :: C.Color
  , fpStreams     :: [Streamline]
  , fpStreamStyle :: C.StrokeStyle
  , fpContours    :: [ContourSegment]
  , fpContourRange :: Maybe (Double, Double)
  , fpShowBar     :: Bool
  , fpBarLabel    :: Maybe String
  , fpPoints      :: [(C.Pt2, C.Color, Double)]
  , fpTitle       :: Maybe String
  , fpXLabel      :: Maybe String
  , fpYLabel      :: Maybe String
  , fpViewport    :: C.Viewport
  }

fieldPlot2d :: ((Double, Double), (Double, Double)) -> FieldPlot2D
fieldPlot2d bnds = FieldPlot2D
  { fpBounds       = bnds
  , fpArrows       = []
  , fpArrowColor   = rgb 0.42 0.48 0.56
  , fpStreams      = []
  , fpStreamStyle  = strokeOf steelBlue 1.15
  , fpContours     = []
  , fpContourRange = Nothing
  , fpShowBar      = False
  , fpBarLabel     = Nothing
  , fpPoints       = []
  , fpTitle        = Nothing
  , fpXLabel       = Nothing
  , fpYLabel       = Nothing
  , fpViewport     = C.Viewport 340.0 250.0
  }

withFieldArrows :: C.Color -> [ArrowSample] -> FieldPlot2D -> FieldPlot2D
withFieldArrows col xs fp = fp { fpArrows = xs, fpArrowColor = col }

withStreamlines :: C.StrokeStyle -> [Streamline] -> FieldPlot2D -> FieldPlot2D
withStreamlines st xs fp = fp { fpStreams = xs, fpStreamStyle = st }

withContours :: (Double, Double) -> [ContourSegment] -> FieldPlot2D -> FieldPlot2D
withContours rng xs fp = fp { fpContours = xs, fpContourRange = Just rng }

withColorbar :: String -> FieldPlot2D -> FieldPlot2D
withColorbar lbl fp = fp { fpShowBar = True, fpBarLabel = Just lbl }

withFieldTitle :: String -> FieldPlot2D -> FieldPlot2D
withFieldTitle t fp = fp { fpTitle = Just t }

withFieldLabels :: String -> String -> FieldPlot2D -> FieldPlot2D
withFieldLabels xl yl fp = fp { fpXLabel = Just xl, fpYLabel = Just yl }

withFieldViewport :: Double -> Double -> FieldPlot2D -> FieldPlot2D
withFieldViewport w h fp = fp { fpViewport = C.Viewport w h }

withFieldPoints :: [(C.Pt2, C.Color, Double)] -> FieldPlot2D -> FieldPlot2D
withFieldPoints pts fp = fp { fpPoints = fpPoints fp ++ pts }

arrowHeadItems :: C.Color -> Double -> C.Pt2 -> C.Pt2 -> [C.Path2DItem]
arrowHeadItems col w (x0, y0) (x1, y1) =
  let dx = x1 - x0
      dy = y1 - y0
      len = sqrt (dx * dx + dy * dy)
  in if len < 1.5
       then []
       else
         let ux = dx / len
             uy = dy / len
             hl = min 4.2 (0.38 * len)
             hw = 0.48 * hl
             pL = (x1 - hl * ux - hw * uy, y1 - hl * uy + hw * ux)
             pR = (x1 - hl * ux + hw * uy, y1 - hl * uy - hw * ux)
             st = strokeOf col w
         in [ C.Path2DItem [C.MoveTo (x0, y0), C.LineTo (x1, y1)] Nothing C.FillNonZero (Just st)
            , C.Path2DItem [C.MoveTo pL, C.LineTo (x1, y1), C.LineTo pR] Nothing C.FillNonZero (Just st)
            ]

rectPath :: Double -> Double -> Double -> Double -> Maybe C.Color -> Maybe C.StrokeStyle -> C.Path2DItem
rectPath x y w h mFill mStroke =
  C.Path2DItem
    [ C.MoveTo (x, y)
    , C.LineTo (x + w, y)
    , C.LineTo (x + w, y + h)
    , C.LineTo (x, y + h)
    , C.ClosePath
    ]
    mFill
    C.FillNonZero
    mStroke

circlePath2D :: C.Pt2 -> Double -> [C.PathCmd]
circlePath2D (cx, cy) r =
  let k = 0.5522847498307936 * r
  in [ C.MoveTo (cx + r, cy)
     , C.CubicTo (cx + r, cy + k) (cx + k, cy + r) (cx, cy + r)
     , C.CubicTo (cx - k, cy + r) (cx - r, cy + k) (cx - r, cy)
     , C.CubicTo (cx - r, cy - k) (cx - k, cy - r) (cx, cy - r)
     , C.CubicTo (cx + k, cy - r) (cx + r, cy - k) (cx + r, cy)
     , C.ClosePath
     ]

colorbarItems :: PlotRect -> (Double, Double) -> [C.Path2DItem]
colorbarItems rect _ =
  let bx = prX0 rect + prW rect + 14.0
      bw = 11.0
      by = prY0 rect
      bh = prH rect
      nBands = 32 :: Int
      band i =
        let t = (fromIntegral i + 0.5) / fromIntegral nBands
            y0 = by + bh * fromIntegral i / fromIntegral nBands
            y1 = by + bh * fromIntegral (i + 1) / fromIntegral nBands
        in rectPath bx y0 bw (y1 - y0) (Just (colorRamp t)) Nothing
      frame = rectPath bx by bw bh Nothing (Just (strokeOf inkBlack 0.6))
  in map band [0 .. nBands - 1] ++ [frame]

renderField2d :: HasCallStack => FieldPlot2D -> Figure
renderField2d fp = panelScope $ do
  let ((x0, x1), (y0, y1)) = fpBounds fp
  if not (all isFiniteDouble [x0, x1, y0, y1]) || x0 >= x1 || y0 >= y1
    then failDiag (LabDiagnostic "LAB_INVALID_BOUNDS" "fieldPlot2d.bounds"
           "Vector field domain must have finite xMin < xMax and yMin < yMax"
           "pass ((xMin, xMax), (yMin, yMax)) with strictly increasing finite bounds"
           (captureOrigin "renderField2d"))
    else renderFieldValid fp

renderFieldValid :: FieldPlot2D -> Figure
renderFieldValid fp = do
  let vp@(C.Viewport vw vh) = fpViewport fp
      ((x0, x1), (y0, y1)) = fpBounds fp
      bnds = PlotBounds x0 x1 y0 y1
      rightPad = if fpShowBar fp then 66.0 else 18.0
      topPad = maybe 16.0 (const 26.0) (fpTitle fp)
      rect = PlotRect 44.0 34.0 (max 40.0 (vw - 44.0 - rightPad)) (max 40.0 (vh - 34.0 - topPad))
      bg = [rectPath 0 0 vw vh (Just paperWhite) Nothing]
      frame = [rectPath (prX0 rect) (prY0 rect) (prW rect) (prH rect) Nothing (Just (strokeOf inkBlack 0.75))]
      toS = dataToScreen bnds rect
      contourItems =
        let (cMin, cMax) = maybe (0.0, 1.0) id (fpContourRange fp)
            spanV = max 1.0e-12 (cMax - cMin)
            mkSeg s =
              let pA = toS (segStart s)
                  pB = toS (segEnd s)
                  t = (segLevel s - cMin) / spanV
              in C.Path2DItem [C.MoveTo pA, C.LineTo pB] Nothing C.FillNonZero (Just (strokeOf (colorRamp t) 0.95))
        in map mkSeg (fpContours fp)
      arrowItems = concatMap (\a -> arrowHeadItems (fpArrowColor fp) 0.65 (toS (arrowBase a)) (toS (arrowTip a))) (fpArrows fp)
      streamItems = concatMap (drawStream bnds rect (fpStreamStyle fp)) (fpStreams fp)
      ptItems = [C.Path2DItem (circlePath2D (toS pt) r) (Just col) C.FillNonZero (Just (strokeOf paperWhite 0.6)) | (pt, col, r) <- fpPoints fp]
      barItems = case (fpShowBar fp, fpContourRange fp) of
        (True, Just rng) -> colorbarItems rect rng
        _                -> []
      xTicks = niceTicks (x0, x1) 5
      yTicks = niceTicks (y0, y1) 5
      tickItems = buildFieldTicks bnds rect xTicks yTicks
  stamps <- buildFieldStamps fp bnds rect xTicks yTicks
  let layer = C.Overlay2DLayer Nothing C.FillNonZero 1.0 (map C.OverlayPath (bg ++ contourItems ++ arrowItems ++ streamItems ++ ptItems ++ frame ++ tickItems ++ barItems) ++ map C.OverlayStamp stamps)
  C.renderOverlay vp layer

drawStream :: PlotBounds -> PlotRect -> C.StrokeStyle -> Streamline -> [C.Path2DItem]
drawStream bnds rect st sl =
  let clipped = clipPolylineToRect bnds (streamPoints sl)
      segs = map (map (dataToScreen bnds rect)) clipped
      paths = [C.Path2DItem (polylineToPathCmds seg) Nothing C.FillNonZero (Just st) | seg <- segs, length seg >= 2]
      midArrow = case segs of
        (seg : _) | length seg >= 4 ->
          let k = length seg `div` 2
          in arrowHeadItems (C.strokeColor st) (C.strokeWidth st) (seg !! (k - 1)) (seg !! k)
        _ -> []
  in paths ++ midArrow

buildFieldTicks :: PlotBounds -> PlotRect -> [Double] -> [Double] -> [C.Path2DItem]
buildFieldTicks bnds rect xs ys =
  let st = strokeOf inkBlack 0.65
      xt = [ let (sx, _) = dataToScreen bnds rect (x, pbYMin bnds)
             in C.Path2DItem [C.MoveTo (sx, prY0 rect), C.LineTo (sx, prY0 rect - 3.5)] Nothing C.FillNonZero (Just st)
           | x <- xs ]
      yt = [ let (_, sy) = dataToScreen bnds rect (pbXMin bnds, y)
             in C.Path2DItem [C.MoveTo (prX0 rect, sy), C.LineTo (prX0 rect - 3.5, sy)] Nothing C.FillNonZero (Just st)
           | y <- ys ]
  in xt ++ yt

buildFieldStamps :: FieldPlot2D -> PlotBounds -> PlotRect -> [Double] -> [Double] -> C.Draw [C.StampedAsset2D]
buildFieldStamps fp bnds rect xs ys = do
  let spec = C.TextSpec (C.FontSpec C.BundledFont 0 []) (C.ShapingSpec [] Nothing Nothing Nothing) 10
      mkTxt sz col txt x y = do
        a <- C.shapeText (spec { C.textSizePt = sz }) txt >>= C.assetGlyphRun col
        let (w, h) = C.assetSizePt a
        pure (C.StampedAsset2D (x - 0.5 * w) (y - 0.5 * h) w h a (Just col))
  xSt <- mapM (\x -> mkTxt 7.5 inkBlack (formatTick x) (fst (dataToScreen bnds rect (x, pbYMin bnds))) (prY0 rect - 10.5)) xs
  ySt <- mapM (\y -> do
        a <- C.shapeText (spec { C.textSizePt = 7.5 }) (formatTick y) >>= C.assetGlyphRun inkBlack
        let (w, h) = C.assetSizePt a
            sy = snd (dataToScreen bnds rect (pbXMin bnds, y))
        pure (C.StampedAsset2D (prX0 rect - w - 6.0) (sy - 0.5 * h) w h a (Just inkBlack))) ys
  tSt <- case fpTitle fp of
    Nothing -> pure []
    Just t  -> (: []) <$> mkTxt 10.0 inkBlack t (prX0 rect + 0.5 * prW rect) (prY0 rect + prH rect + 13.0)
  xlSt <- case fpXLabel fp of
    Nothing -> pure []
    Just xl -> (: []) <$> mkTxt 8.5 inkBlack xl (prX0 rect + 0.5 * prW rect) 10.0
  ylSt <- case fpYLabel fp of
    Nothing -> pure []
    Just yl -> (: []) <$> mkTxt 8.5 inkBlack yl 10.0 (prY0 rect + 0.5 * prH rect)
  barSt <- case (fpShowBar fp, fpContourRange fp) of
    (True, Just (vMin, vMax)) -> do
      let bx = prX0 rect + prW rect + 30.0
          vMid = 0.5 * (vMin + vMax)
          mkLeft txt y = do
            a <- C.shapeText (spec { C.textSizePt = 7.0 }) txt >>= C.assetGlyphRun inkBlack
            let (w, h) = C.assetSizePt a
            pure (C.StampedAsset2D bx (y - 0.5 * h) w h a (Just inkBlack))
      s0 <- mkLeft (formatTick vMin) (prY0 rect + 3.0)
      s1 <- mkLeft (formatTick vMid) (prY0 rect + 0.5 * prH rect)
      s2 <- mkLeft (formatTick vMax) (prY0 rect + prH rect - 3.0)
      lbl <- case fpBarLabel fp of
        Nothing -> pure []
        Just bl -> (: []) <$> mkTxt 7.5 inkBlack bl (prX0 rect + prW rect + 20.0) (prY0 rect + prH rect + 11.0)
      pure ([s0, s1, s2] ++ lbl)
    _ -> pure []
  pure (xSt ++ ySt ++ tSt ++ xlSt ++ ylSt ++ barSt)
