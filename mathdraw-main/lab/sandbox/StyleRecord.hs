-- Experiment B Candidate A (Record Style): qualified wrapper over StyleSpec + (<>).
module StyleRecord
  ( Setting (..)
  , StyleSpec (..)
  , ResolvedStyle (..)
  , fill
  , noFill
  , stroke
  , noStroke
  , strokeWidth
  , opacity
  , dashed
  , solidLine
  , style
  , resolveStyle
  ) where

import MathDraw.Lab.Style

-- Apply a composable Record StyleSpec onto a base/theme StyleSpec.
style :: StyleSpec -> StyleSpec -> StyleSpec
style override base = base <> override
