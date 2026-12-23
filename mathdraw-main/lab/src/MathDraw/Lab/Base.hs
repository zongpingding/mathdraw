-- Core Lab primitives, pipeline combinators, colors, and lightweight diagnostics.
module MathDraw.Lab.Base
  ( Figure
  , (|>)
  , (>>>)
  , panelScope
  , rgb
  , rgba
  , strokeOf
  , dashedStroke
  , inkBlack
  , slateGray
  , gridGray
  , axisGray
  , steelBlue
  , crimsonRed
  , forestGreen
  , warmAmber
  , paperWhite
  , callerLocation
  , labError
  ) where

import Control.Arrow ((>>>))
import GHC.Stack (HasCallStack, SrcLoc (..), callStack, getCallStack)
import qualified MathDraw.Core as C

-- A renderable 2D figure action producing an opaque Core Box2D.
type Figure = C.Draw C.Box2D

infixl 1 |>

-- Forward application operator matching left-to-right geometric pipelines.
(|>) :: a -> (a -> b) -> b
x |> f = f x

-- Run a sub-figure in a lexical scope and transfer its box resources to the parent.
panelScope :: Figure -> Figure
panelScope = C.withScope (C.TransferToParent C.boxResources)

-- Construct an opaque sRGB color.
rgb :: Double -> Double -> Double -> C.Color
rgb r g b = C.Color r g b 1.0

-- Construct an sRGB color with explicit alpha.
rgba :: Double -> Double -> Double -> Double -> C.Color
rgba = C.Color

-- Solid stroke helper.
strokeOf :: C.Color -> Double -> C.StrokeStyle
strokeOf col w = C.StrokeStyle col w [] C.JoinRound C.CapRound 4

-- Dashed stroke helper.
dashedStroke :: C.Color -> Double -> [Double] -> C.StrokeStyle
dashedStroke col w ds = (strokeOf col w) { C.strokeDash = ds }

inkBlack :: C.Color
inkBlack = rgb 0.12 0.14 0.18

slateGray :: C.Color
slateGray = rgb 0.38 0.43 0.50

gridGray :: C.Color
gridGray = rgb 0.86 0.88 0.91

axisGray :: C.Color
axisGray = rgb 0.25 0.28 0.34

steelBlue :: C.Color
steelBlue = rgb 0.16 0.42 0.68

crimsonRed :: C.Color
crimsonRed = rgb 0.76 0.18 0.22

forestGreen :: C.Color
forestGreen = rgb 0.16 0.52 0.34

warmAmber :: C.Color
warmAmber = rgb 0.82 0.48 0.12

paperWhite :: C.Color
paperWhite = rgb 0.99 0.99 0.99

-- Extract a concise source location string from GHC's HasCallStack.
callerLocation :: HasCallStack => String
callerLocation =
  case getCallStack callStack of
    [] -> "<unknown>"
    frames ->
      let (_, loc) = last frames
      in srcLocFile loc ++ ":" ++ show (srcLocStartLine loc) ++ ":" ++ show (srcLocStartCol loc)

-- Emit a structured Core DrawError annotated with caller location.
labError :: HasCallStack => String -> String -> C.Draw a
labError code msg =
  C.drawError (C.DrawError code (msg ++ " [at " ++ callerLocation ++ "]"))
