-- Two-layer publication theme architecture for MathDraw.Lab:
--   1. FigureTheme: global visual grammar (TikZ stroke scale, palette, typography, arrow tips)
--      shared across 2D plots, Euclidean geometry, 3D diagrams, and layouts.
--   2. PlotChrome: composable 2D coordinate-shell settings (axes layout, arrows, ticks, grid,
--      tick background, legend) merged via Setting a (<> / mempty).
module MathDraw.Lab.Theme
  ( -- * Layer 1: Global Figure Visual Grammar
    StrokeScale (..)
  , FigurePalette (..)
  , TypographyMode (..)
  , ArrowTip (..)
  , FigureTheme (..)
  , tikzStrokeScale
  , monographStrokeScale
  , scientificStrokeScale
  , figureAccent
  , figureMonographDash
    -- * Layer 2: Composable 2D Plot Chrome
  , AxisLayout (..)
  , ArrowPlacement (..)
  , TickPlacement (..)
  , GridStyle (..)
  , TickBackground (..)
  , LegendMode (..)
  , PlotChrome (..)
  , ResolvedPlotChrome (..)
  , emptyChrome
  , resolvePlotChrome
  , axesOrigin
  , axesBoxed
  , axesHalfOpen
  , arrowsNone
  , arrowsPositive
  , arrowsBoth
  , ticksStraddle
  , ticksOutside
  , gridOff
  , gridMajor
  , tickBgTransparent
  , tickBgHalo
  , legendOff
  , legendBox
  , axisOvershoot
  , tickHalfLength
    -- * Layer 3: Bundled Plot Themes & Presets
  , PlotTheme (..)
  , themeTextbook
  , themeMonograph
  , themeScientific
  ) where

import qualified MathDraw.Core as C
import MathDraw.Lab.Base
  ( crimsonRed
  , forestGreen
  , gridGray
  , inkBlack
  , paperWhite
  , rgba
  , slateGray
  , steelBlue
  , warmAmber
  )
import MathDraw.Lab.Style (Setting (..))

-- ============================================================================
-- Layer 1: Global Visual Grammar (FigureTheme)
-- ============================================================================

-- Physical line-width ladder modeled on TikZ (anchored at thin = 0.4pt–0.48pt).
data StrokeScale = StrokeScale
  { ssUltraThin :: Double  -- ~0.15pt hairline
  , ssVeryThin  :: Double  -- ~0.25pt subtle grid / construction lines
  , ssThin      :: Double  -- ~0.45pt axes, ticks, asymptotes, frames
  , ssSemiThick :: Double  -- ~0.60pt secondary curves / envelopes
  , ssThick     :: Double  -- ~0.85pt primary mathematical curves
  , ssVeryThick :: Double  -- ~1.20pt emphasized curves / vectors
  } deriving (Show, Eq)

tikzStrokeScale :: StrokeScale
tikzStrokeScale = StrokeScale
  { ssUltraThin = 0.15
  , ssVeryThin  = 0.25
  , ssThin      = 0.48
  , ssSemiThick = 0.60
  , ssThick     = 0.85
  , ssVeryThick = 1.20
  }

monographStrokeScale :: StrokeScale
monographStrokeScale = StrokeScale
  { ssUltraThin = 0.15
  , ssVeryThin  = 0.22
  , ssThin      = 0.42
  , ssSemiThick = 0.58
  , ssThick     = 0.80
  , ssVeryThick = 1.15
  }

scientificStrokeScale :: StrokeScale
scientificStrokeScale = StrokeScale
  { ssUltraThin = 0.25
  , ssVeryThin  = 0.45
  , ssThin      = 0.75
  , ssSemiThick = 1.05
  , ssThick     = 1.45
  , ssVeryThick = 1.85
  }

data FigurePalette = FigurePalette
  { fpBackground :: C.Color
  , fpInk        :: C.Color
  , fpMutedInk   :: C.Color
  , fpGrid       :: C.Color
  , fpAsymptote  :: C.Color
  , fpAccents    :: [C.Color]
  } deriving (Show, Eq)

data TypographyMode
  = TypoTeXMath  -- Authentic LaTeX math rendering (Computer Modern, true Unicode/TeX minus)
  | TypoSans     -- Bundled sans-serif text (scientific data-plot convention)
  deriving (Show, Eq)

data ArrowTip
  = TipStealth   -- Crisp TikZ stealth barbed arrow
  | TipLatex     -- Classic tapered LaTeX triangle arrow
  | TipNone
  deriving (Show, Eq)

data FigureTheme = FigureTheme
  { ftStrokeScale :: StrokeScale
  , ftPalette     :: FigurePalette
  , ftTypography  :: TypographyMode
  , ftArrowTip    :: ArrowTip
  , ftTickScale   :: Double  -- Scale multiplier for TypoTeXMath (or pt size for TypoSans)
  , ftLabelScale  :: Double  -- Scale multiplier for axis tips / direct labels
  , ftTitlePt     :: Double
  } deriving (Show, Eq)

-- Select the i-th accent color from the figure palette (cycles safely).
figureAccent :: FigureTheme -> Int -> C.Color
figureAccent th i =
  case fpAccents (ftPalette th) of
    [] -> fpInk (ftPalette th)
    cs -> cs !! (abs i `mod` length cs)

-- Dash sequence for distinguishing curves in monochrome monograph figures.
figureMonographDash :: Int -> [Double]
figureMonographDash i =
  case abs i `mod` 4 of
    0 -> []
    1 -> [3.2, 2.0]
    2 -> [1.1, 1.6]
    _ -> [4.0, 1.8, 1.0, 1.8]

-- ============================================================================
-- Layer 2: Composable 2D Plot Chrome (PlotChrome)
-- ============================================================================

data AxisLayout
  = AxesOriginCross  -- Open axes passing through (0, 0), zero outer box
  | AxesBoxed        -- Four-sided closed frame
  | AxesHalfOpen     -- Bottom + left L-frame (no top/right border)
  deriving (Show, Eq)

data ArrowPlacement
  = ArrowsNone
  | ArrowsPositive
  | ArrowsBoth
  deriving (Show, Eq)

data TickPlacement
  = TicksStraddle    -- Straddling the axis line (tkz-fn / TikZ convention)
  | TicksOutside     -- Outside the plot frame
  deriving (Show, Eq)

data GridStyle
  = GridNone
  | GridMajor
  deriving (Show, Eq)

data TickBackground
  = TickBgTransparent  -- Default: pure ink, zero background fill
  | TickBgHalo         -- Opt-in subtle white pill behind tick numerals
  deriving (Show, Eq)

data LegendMode
  = LegendOff
  | LegendBox
  deriving (Show, Eq)

data PlotChrome = PlotChrome
  { pcAxisLayout     :: Setting AxisLayout
  , pcArrows         :: Setting ArrowPlacement
  , pcTicks          :: Setting TickPlacement
  , pcGrid           :: Setting GridStyle
  , pcTickBackground :: Setting TickBackground
  , pcLegend         :: Setting LegendMode
  , pcOvershootPt    :: Setting Double
  , pcTickHalfPt     :: Setting Double
  } deriving (Show, Eq)

instance Semigroup PlotChrome where
  a <> b = PlotChrome
    { pcAxisLayout     = pcAxisLayout a <> pcAxisLayout b
    , pcArrows         = pcArrows a <> pcArrows b
    , pcTicks          = pcTicks a <> pcTicks b
    , pcGrid           = pcGrid a <> pcGrid b
    , pcTickBackground = pcTickBackground a <> pcTickBackground b
    , pcLegend         = pcLegend a <> pcLegend b
    , pcOvershootPt    = pcOvershootPt a <> pcOvershootPt b
    , pcTickHalfPt     = pcTickHalfPt a <> pcTickHalfPt b
    }

instance Monoid PlotChrome where
  mempty = emptyChrome
  mappend = (<>)

emptyChrome :: PlotChrome
emptyChrome = PlotChrome Inherit Inherit Inherit Inherit Inherit Inherit Inherit Inherit

data ResolvedPlotChrome = ResolvedPlotChrome
  { rpcAxisLayout     :: AxisLayout
  , rpcArrows         :: ArrowPlacement
  , rpcTicks          :: TickPlacement
  , rpcGrid           :: GridStyle
  , rpcTickBackground :: TickBackground
  , rpcLegend         :: LegendMode
  , rpcOvershootPt    :: Double
  , rpcTickHalfPt     :: Double
  } deriving (Show, Eq)

fromSetting :: a -> Setting a -> a
fromSetting def Inherit = def
fromSetting def Clear   = def
fromSetting _   (Set x) = x

resolvePlotChrome :: PlotChrome -> PlotChrome -> ResolvedPlotChrome
resolvePlotChrome base override =
  let merged = base <> override
  in ResolvedPlotChrome
       { rpcAxisLayout     = fromSetting AxesOriginCross (pcAxisLayout merged)
       , rpcArrows         = fromSetting ArrowsPositive (pcArrows merged)
       , rpcTicks          = fromSetting TicksStraddle (pcTicks merged)
       , rpcGrid           = fromSetting GridNone (pcGrid merged)
       , rpcTickBackground = fromSetting TickBgTransparent (pcTickBackground merged)
       , rpcLegend         = fromSetting LegendOff (pcLegend merged)
       , rpcOvershootPt    = fromSetting 10.0 (pcOvershootPt merged)
       , rpcTickHalfPt     = fromSetting 2.2 (pcTickHalfPt merged)
       }

-- Ergonomic single-property chrome combinators (composable with <>).
axesOrigin, axesBoxed, axesHalfOpen :: PlotChrome
axesOrigin   = emptyChrome { pcAxisLayout = Set AxesOriginCross }
axesBoxed    = emptyChrome { pcAxisLayout = Set AxesBoxed }
axesHalfOpen = emptyChrome { pcAxisLayout = Set AxesHalfOpen }

arrowsNone, arrowsPositive, arrowsBoth :: PlotChrome
arrowsNone     = emptyChrome { pcArrows = Set ArrowsNone }
arrowsPositive = emptyChrome { pcArrows = Set ArrowsPositive }
arrowsBoth     = emptyChrome { pcArrows = Set ArrowsBoth }

ticksStraddle, ticksOutside :: PlotChrome
ticksStraddle = emptyChrome { pcTicks = Set TicksStraddle }
ticksOutside  = emptyChrome { pcTicks = Set TicksOutside }

gridOff, gridMajor :: PlotChrome
gridOff   = emptyChrome { pcGrid = Set GridNone }
gridMajor = emptyChrome { pcGrid = Set GridMajor }

tickBgTransparent, tickBgHalo :: PlotChrome
tickBgTransparent = emptyChrome { pcTickBackground = Set TickBgTransparent }
tickBgHalo        = emptyChrome { pcTickBackground = Set TickBgHalo }

legendOff, legendBox :: PlotChrome
legendOff = emptyChrome { pcLegend = Set LegendOff }
legendBox = emptyChrome { pcLegend = Set LegendBox }

axisOvershoot :: Double -> PlotChrome
axisOvershoot d = emptyChrome { pcOvershootPt = Set d }

tickHalfLength :: Double -> PlotChrome
tickHalfLength d = emptyChrome { pcTickHalfPt = Set d }

-- ============================================================================
-- Layer 3: Bundled PlotTheme & 3 Orthogonal Presets
-- ============================================================================

data PlotTheme = PlotTheme
  { ptFigure :: FigureTheme
  , ptChrome :: PlotChrome
  } deriving (Show, Eq)

-- TeX / tkz-fn / PGFPlots mathematics textbook preset.
themeTextbook :: PlotTheme
themeTextbook = PlotTheme
  { ptFigure = FigureTheme
      { ftStrokeScale = tikzStrokeScale
      , ftPalette     = FigurePalette
          { fpBackground = rgba 1.0 1.0 1.0 1.0
          , fpInk        = rgba 0.10 0.10 0.11 1.0
          , fpMutedInk   = rgba 0.28 0.28 0.32 1.0
          , fpGrid       = rgba 0.90 0.90 0.92 1.0
          , fpAsymptote  = rgba 0.72 0.14 0.18 1.0
          , fpAccents    =
              [ rgba 0.11 0.29 0.58 1.0  -- deep textbook cobalt
              , rgba 0.72 0.14 0.18 1.0  -- muted carmine
              , rgba 0.11 0.45 0.26 1.0  -- muted pine
              , rgba 0.72 0.40 0.08 1.0  -- muted ochre
              ]
          }
      , ftTypography  = TypoTeXMath
      , ftArrowTip    = TipStealth
      , ftTickScale   = 0.72
      , ftLabelScale  = 0.84
      , ftTitlePt     = 9.5
      }
  , ptChrome =
      axesOrigin <> arrowsPositive <> ticksStraddle <> gridOff
      <> tickBgTransparent <> legendOff <> axisOvershoot 10.0 <> tickHalfLength 2.2
  }

-- Print-first scholarly monograph preset (monochrome ink + dash hierarchy).
themeMonograph :: PlotTheme
themeMonograph = PlotTheme
  { ptFigure = FigureTheme
      { ftStrokeScale = monographStrokeScale
      , ftPalette     = FigurePalette
          { fpBackground = rgba 1.0 1.0 1.0 1.0
          , fpInk        = rgba 0.07 0.07 0.08 1.0
          , fpMutedInk   = rgba 0.35 0.35 0.38 1.0
          , fpGrid       = rgba 0.91 0.91 0.91 1.0
          , fpAsymptote  = rgba 0.32 0.32 0.35 1.0
          , fpAccents    =
              [ rgba 0.07 0.07 0.08 1.0  -- pure ink black
              , rgba 0.25 0.25 0.28 1.0  -- dark graphite
              , rgba 0.42 0.42 0.46 1.0  -- medium graphite
              ]
          }
      , ftTypography  = TypoTeXMath
      , ftArrowTip    = TipLatex
      , ftTickScale   = 0.70
      , ftLabelScale  = 0.82
      , ftTitlePt     = 9.0
      }
  , ptChrome =
      axesOrigin <> arrowsPositive <> ticksStraddle <> gridOff
      <> tickBgTransparent <> legendOff <> axisOvershoot 9.0 <> tickHalfLength 2.0
  }

-- Scientific / data-analysis preset (boxed frame, sans-serif, grid, legend).
themeScientific :: PlotTheme
themeScientific = PlotTheme
  { ptFigure = FigureTheme
      { ftStrokeScale = scientificStrokeScale
      , ftPalette     = FigurePalette
          { fpBackground = paperWhite
          , fpInk        = inkBlack
          , fpMutedInk   = slateGray
          , fpGrid       = gridGray
          , fpAsymptote  = crimsonRed
          , fpAccents    = [steelBlue, crimsonRed, forestGreen, warmAmber]
          }
      , ftTypography  = TypoSans
      , ftArrowTip    = TipNone
      , ftTickScale   = 7.5
      , ftLabelScale  = 8.5
      , ftTitlePt     = 10.0
      }
  , ptChrome =
      axesBoxed <> arrowsNone <> ticksOutside <> gridOff
      <> tickBgTransparent <> legendOff <> axisOvershoot 0.0 <> tickHalfLength 0.0
  }
