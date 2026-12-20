-- Experiment B Candidate B (Function Style): left-to-right StyleSpec endomorphisms via (>>>).
-- Intentionally does NOT define (<>) on plain functions to avoid operator confusion.
module StyleFunc
  ( StyleMod
  , fill
  , noFill
  , stroke
  , noStroke
  , strokeWidth
  , opacity
  , dashed
  , solidLine
  , applyMod
  ) where

import qualified MathDraw.Core as C
import MathDraw.Lab.Style (Setting (..), StyleSpec (..), ResolvedStyle, resolveStyle)

type StyleMod = StyleSpec -> StyleSpec

fill :: C.Color -> StyleMod
fill c s = s { stFill = Set c }

noFill :: StyleMod
noFill s = s { stFill = Clear }

stroke :: C.Color -> StyleMod
stroke c s = s { stStroke = Set c }

noStroke :: StyleMod
noStroke s = s { stStroke = Clear }

strokeWidth :: Double -> StyleMod
strokeWidth w s = s { stStrokeWidth = Set w }

opacity :: Double -> StyleMod
opacity a s = s { stOpacity = Set a }

dashed :: [Double] -> StyleMod
dashed pat s = s { stDash = Set pat }

solidLine :: StyleMod
solidLine s = s { stDash = Clear }

-- Apply a composed function pipeline (f >>> g) onto a theme StyleSpec and resolve.
applyMod :: StyleSpec -> StyleMod -> ResolvedStyle
applyMod theme modifier = resolveStyle theme (modifier mempty)
