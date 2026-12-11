#!/usr/bin/env cabal
{- cabal:
build-depends:
    base
  , diagrams-lib
  , diagrams-svg
-}

{-# LANGUAGE FlexibleContexts #-}
{-# LANGUAGE TypeFamilies     #-}

module Main where

import Diagrams.Prelude
import Diagrams.Backend.SVG.CmdLine

paramPlot :: Int -> (Double, Double) -> (Double -> (Double, Double)) -> Diagram B
paramPlot n (a, b) f =
  fromVertices
    [ p2 (f t)
    | i <- [0 .. n]
    , let t = a + (b - a) * fromIntegral i / fromIntegral n
    ]

plotFn :: Int -> (Double, Double) -> (Double -> Double) -> Diagram B
plotFn n dom f = paramPlot n dom (\x -> (x, f x))

polarPlot :: Int -> (Double, Double) -> (Double -> Double) -> Diagram B
polarPlot n dom r = paramPlot n dom (\t -> (r t * cos t, r t * sin t))

gridAndAxes :: Diagram B
gridAndAxes = mconcat [axes, xTicks, yTicks, gridLines]
  where
    gridLines =
      mconcat
        ( [ fromVertices [p2 (x, -8), p2 (x, 8)] | x <- [-8 .. 8] ]
       ++ [ fromVertices [p2 (-8, y), p2 (8, y)] | y <- [-8 .. 8] ]
        )
        # lc lightgray # lw veryThin

    axes = arrowBetween (p2 (-8, 0)) (p2 (8, 0))
        <> arrowBetween (p2 (0, -8)) (p2 (0, 8))

    ticks  = [-6, -4, -2, 2, 4, 6 :: Int]
    xTicks = mconcat [ text (show k) # fontSizeL 0.45 # moveTo (p2 (fromIntegral k, -0.55)) | k <- ticks ]
    yTicks = mconcat [ text (show k) # fontSizeL 0.45 # moveTo (p2 (-0.6, fromIntegral k)) | k <- ticks ]

leftFig :: Diagram B
leftFig =
  mconcat
    [ plotFn 200 (-1, 7.6) (\x -> -0.9 * x + 7) # lc cyan
    , circle (sqrt 10)
        # clipBy (rect (pi + 3) (exp 1 + 3) # alignBL # moveTo (p2 (-3, -3)))
        # lc red # lw thick
    , plotFn 750 (-7, -0.015) (\x -> 3 * sin (1 / x))
    , plotFn 750 (0.015, 7.8) (\x -> 3 * sin (1 / x))
    , plotFn 400 (-1.5, 7.5) (\x -> x * exp (-x)) # lc blue
    , paramPlot 300 (0, 2 * pi) (\t -> (7 * sin t, 4 * cos t)) # lc red
    , gridAndAxes
    ]
    # scale 0.4

rightFig :: Diagram B
rightFig =
  mconcat
    [ polarPlot 600 (0, 10 * pi) (\t -> 0.1 * t) # lc orange # translate (r2 (4, -5))
    , polarPlot 300 (0, 2 * pi) (\t -> 2 * (1 - sin t)) # translate (r2 (-4, 5))
    , gridAndAxes
    ]
    # scale 0.4

finalDiagram :: Diagram B
finalDiagram = (leftFig ||| strutX 0.5 ||| rightFig) # frame 0.5 # bg white

main :: IO ()
main = mainWith finalDiagram
