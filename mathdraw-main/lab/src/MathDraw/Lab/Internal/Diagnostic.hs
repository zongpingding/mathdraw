-- Internal lightweight source diagnostics via HasCallStack.
-- Captures only compact file/line/col/op metadata; never retains full call stacks
-- and never participates in geometry cache keys.
module MathDraw.Lab.Internal.Diagnostic
  ( SourceOrigin (..)
  , LabDiagnostic (..)
  , captureOrigin
  , formatOrigin
  , failDiag
  , validateFinite
  , validatePositive
  , validateUnitRange
  ) where

import Data.List (intercalate)
import GHC.Stack (HasCallStack, SrcLoc (..), callStack, getCallStack)
import qualified MathDraw.Core as C

data SourceOrigin = SourceOrigin
  { soFile  :: FilePath
  , soLine  :: Int
  , soCol   :: Int
  , soOp    :: String
  , soChain :: [String]
  } deriving (Show, Eq)

data LabDiagnostic = LabDiagnostic
  { ldCode    :: String
  , ldField   :: String
  , ldMessage :: String
  , ldHint    :: String
  , ldOrigin  :: SourceOrigin
  } deriving (Show, Eq)

-- Extract a compact source origin from HasCallStack (capped to 3 parent ops).
captureOrigin :: HasCallStack => String -> SourceOrigin
captureOrigin opName =
  case getCallStack callStack of
    [] -> SourceOrigin "<unknown>" 0 0 opName []
    frames ->
      let (_, loc) = last frames
          parents = take 3 (map fst frames)
      in SourceOrigin
           { soFile  = srcLocFile loc
           , soLine  = srcLocStartLine loc
           , soCol   = srcLocStartCol loc
           , soOp    = opName
           , soChain = parents
           }

formatOrigin :: SourceOrigin -> String
formatOrigin o =
  let base = soFile o ++ ":" ++ show (soLine o) ++ ":" ++ show (soCol o)
      chain = if null (soChain o) then "" else " via " ++ intercalate " -> " (soChain o)
  in soOp o ++ " at " ++ base ++ chain

failDiag :: LabDiagnostic -> C.Draw a
failDiag d =
  let msg =
        ldField d ++ ": " ++ ldMessage d
        ++ " | hint: " ++ ldHint d
        ++ " | source: " ++ formatOrigin (ldOrigin d)
  in C.drawError (C.DrawError (ldCode d) msg)

validateFinite :: HasCallStack => String -> Double -> Either LabDiagnostic Double
validateFinite field x
  | isNaN x || isInfinite x =
      Left (LabDiagnostic "LAB_NON_FINITE" field "value must be finite"
              "replace NaN/Infinity with a finite Double" (captureOrigin "validateFinite"))
  | otherwise = Right x

validatePositive :: HasCallStack => String -> Double -> Either LabDiagnostic Double
validatePositive field x = do
  v <- validateFinite field x
  if v <= 0.0
    then Left (LabDiagnostic "LAB_INVALID_RANGE" field "value must be strictly positive"
                 "provide a value > 0" (captureOrigin "validatePositive"))
    else Right v

validateUnitRange :: HasCallStack => String -> Double -> Either LabDiagnostic Double
validateUnitRange field x = do
  v <- validateFinite field x
  if v < 0.0 || v > 1.0
    then Left (LabDiagnostic "LAB_INVALID_RANGE" field "value must be in [0, 1]"
                 "clamp color channel or alpha into [0.0, 1.0]" (captureOrigin "validateUnitRange"))
    else Right v
