-- Composable Record-based style values with Setting a (Inherit | Clear | Set a).
-- Merge order: Theme <> Group <> Object <> Local override.
-- Opacity uses final override (never double-multiplied across layers).
module MathDraw.Lab.Style
  ( Setting (..)
  , StyleSpec (..)
  , ResolvedStyle (..)
  , emptyStyle
  , fill
  , noFill
  , stroke
  , noStroke
  , strokeWidth
  , opacity
  , dashed
  , solidLine
  , defaultTheme2D
  , validateStyle
  , resolveStyle
  , resolveMaterial3D
  ) where

import GHC.Stack (HasCallStack)
import qualified MathDraw.Core as C
import MathDraw.Lab.Base (inkBlack, dashedStroke)
import MathDraw.Lab.Internal.Diagnostic

-- Three-state style setting:
--   Inherit: keep left/theme value
--   Clear:   explicitly disable (blocks fallback to theme)
--   Set a:   explicitly assign value a
data Setting a
  = Inherit
  | Clear
  | Set a
  deriving (Show, Eq)

instance Semigroup (Setting a) where
  left <> Inherit = left
  _    <> right   = right

instance Monoid (Setting a) where
  mempty = Inherit
  mappend = (<>)

data StyleSpec = StyleSpec
  { stFill        :: Setting C.Color
  , stStroke      :: Setting C.Color
  , stStrokeWidth :: Setting Double
  , stOpacity     :: Setting Double
  , stDash        :: Setting [Double]
  , stLineJoin    :: Setting C.LineJoin
  , stLineCap     :: Setting C.LineCap
  , stMiterLimit  :: Setting Double
  } deriving (Show, Eq)

instance Semigroup StyleSpec where
  a <> b = StyleSpec
    { stFill        = stFill a <> stFill b
    , stStroke      = stStroke a <> stStroke b
    , stStrokeWidth = stStrokeWidth a <> stStrokeWidth b
    , stOpacity     = stOpacity a <> stOpacity b
    , stDash        = stDash a <> stDash b
    , stLineJoin    = stLineJoin a <> stLineJoin b
    , stLineCap     = stLineCap a <> stLineCap b
    , stMiterLimit  = stMiterLimit a <> stMiterLimit b
    }

instance Monoid StyleSpec where
  mempty = emptyStyle
  mappend = (<>)

emptyStyle :: StyleSpec
emptyStyle = StyleSpec Inherit Inherit Inherit Inherit Inherit Inherit Inherit Inherit

fill :: C.Color -> StyleSpec
fill col = emptyStyle { stFill = Set col }

noFill :: StyleSpec
noFill = emptyStyle { stFill = Clear }

stroke :: C.Color -> StyleSpec
stroke col = emptyStyle { stStroke = Set col }

noStroke :: StyleSpec
noStroke = emptyStyle { stStroke = Clear }

strokeWidth :: Double -> StyleSpec
strokeWidth w = emptyStyle { stStrokeWidth = Set w }

opacity :: Double -> StyleSpec
opacity a = emptyStyle { stOpacity = Set a }

dashed :: [Double] -> StyleSpec
dashed pat = emptyStyle { stDash = Set pat }

solidLine :: StyleSpec
solidLine = emptyStyle { stDash = Clear }

defaultTheme2D :: StyleSpec
defaultTheme2D =
  noFill <> stroke inkBlack <> strokeWidth 1.2 <> opacity 1.0 <> solidLine

data ResolvedStyle = ResolvedStyle
  { rsFill   :: Maybe C.Color
  , rsStroke :: Maybe C.StrokeStyle
  } deriving (Show, Eq)

checkColor :: HasCallStack => String -> C.Color -> Either LabDiagnostic ()
checkColor field (C.Color r g b a) = do
  _ <- validateUnitRange (field ++ ".r") r
  _ <- validateUnitRange (field ++ ".g") g
  _ <- validateUnitRange (field ++ ".b") b
  _ <- validateUnitRange (field ++ ".a") a
  Right ()

-- Reject non-finite values, out-of-range colors/opacity, or non-positive stroke widths.
validateStyle :: HasCallStack => StyleSpec -> Either LabDiagnostic ()
validateStyle s = do
  case stFill s of
    Set c -> checkColor "style.fill" c
    _     -> Right ()
  case stStroke s of
    Set c -> checkColor "style.stroke" c
    _     -> Right ()
  case stStrokeWidth s of
    Set w -> validatePositive "style.strokeWidth" w >> Right ()
    _     -> Right ()
  case stOpacity s of
    Set a -> validateUnitRange "style.opacity" a >> Right ()
    _     -> Right ()
  case stMiterLimit s of
    Set m -> do
      _ <- validateFinite "style.miterLimit" m
      if m >= 1 then Right () else
        Left (LabDiagnostic "LAB_INVALID_RANGE" "style.miterLimit" "miter limit below one"
                "provide a value >= 1" (captureOrigin "validateStyle"))
    _ -> Right ()
  case stDash s of
    Set ds -> mapM_ (validatePositive "style.dash") ds
    _      -> Right ()

applyOpacityOverride :: Maybe Double -> C.Color -> C.Color
applyOpacityOverride Nothing c = c
applyOpacityOverride (Just a) (C.Color r g b _) = C.Color r g b a

-- Resolve (theme <> local). Clear explicitly disables even if theme had Set.
resolveStyle :: StyleSpec -> StyleSpec -> ResolvedStyle
resolveStyle theme local =
  let merged = theme <> local
      mOp = case stOpacity merged of
        Set a -> Just a
        _     -> Nothing
      rFill = case stFill merged of
        Set c -> Just (applyOpacityOverride mOp c)
        _     -> Nothing
      rWidth = case stStrokeWidth merged of
        Set w -> w
        _     -> 1.0
      rDash = case stDash merged of
        Set ds -> ds
        _      -> []
      rStroke = case stStroke merged of
        Set c ->
          let base = dashedStroke (applyOpacityOverride mOp c) rWidth rDash
              pick (Set x) _ = x
              pick _ x = x
          in Just base
               { C.strokeLineJoin = pick (stLineJoin merged) (C.strokeLineJoin base)
               , C.strokeLineCap = pick (stLineCap merged) (C.strokeLineCap base)
               , C.strokeMiterLimit = pick (stMiterLimit merged) (C.strokeMiterLimit base)
               }
        _     -> Nothing
  in ResolvedStyle rFill rStroke

-- Apply StyleSpec onto a required 3D MaterialSpec.
-- Refuses Clear on stFill rather than silently turning noFill into a transparent material.
resolveMaterial3D :: HasCallStack => C.MaterialSpec -> StyleSpec -> C.Draw C.MaterialSpec
resolveMaterial3D baseMat st =
  case validateStyle st of
    Left diag -> failDiag diag
    Right () ->
      case stFill st of
        Clear ->
          failDiag (LabDiagnostic "LAB_INVALID_STYLE" "style.fill"
            "noFill (Clear) is not valid for a required 3D solid material"
            "use opacity 0.35 for translucent 3D solids or omit noFill"
            (captureOrigin "resolveMaterial3D"))
        _ ->
          let mOp = case stOpacity st of
                Set a -> Just a
                _     -> Nothing
              baseCol = case stFill st of
                Set c -> applyOpacityOverride mOp c
                _     -> applyOpacityOverride mOp (C.matBaseColor baseMat)
          in pure (baseMat { C.matBaseColor = baseCol })
