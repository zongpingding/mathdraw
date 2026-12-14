module Main where

import Data.List (foldl')
import MathDraw.Core

-- =========================================================================
-- Doubly Ruled Hyperbolic Paraboloid Rod Model (z = 0.85 * u * v)
-- White ruling rods pierce directly through the center axis of the 3 dark
-- guide rods (dz = 0), using pure MathDraw.Core primitives (SolverManifold
-- boolDiff for clean rod-rod piercing, Gouraud shading on white/dark rods).
-- =========================================================================

hpPt :: Double -> Double -> Pt3
hpPt u v = (u, v, 0.85 * u * v)

buildRod :: Double -> Int -> Pt3 -> Pt3 -> Draw Geometry3D
buildRod radius sides (ax, ay, az) (bx, by, bz) =
  let spine = curve3dNum (\t -> (ax + t*(bx-ax), ay + t*(by-ay), az + t*(bz-az))) (0.0, 1.0) 24
  in sweep (circle2d radius sides) defaultSweep { sweepCap = True } spine

buildScene :: Draw ()
buildScene = do
  let rDark  = 0.038
      rWhite = 0.022

      -- 3 dark guide rods along v = -1, 0, +1 (u in [-1.14, 1.14])
      vRails = [-1.0, 0.0, 1.0]
      darkEndpoints = [(hpPt (-1.14) v, hpPt 1.14 v) | v <- vRails]

      -- 9 white ruling rods along u = -1 + 2i/8 (v in [-1.18, 1.18]),
      -- piercing straight through the center axis of all 3 dark rods (dz = 0)
      nWhite = 9 :: Int
      uRulings = [-1.0 + 2.0 * fromIntegral i / fromIntegral (nWhite - 1) | i <- [0 .. nWhite - 1]]
      whiteEndpoints = [(hpPt u (-1.18), hpPt u 1.18) | u <- uRulings]

  darkRods  <- mapM (\(a, b) -> buildRod rDark 12 a b) darkEndpoints
  whiteRaw  <- mapM (\(a, b) -> buildRod rWhite 8 a b) whiteEndpoints

  -- Exact CSG subtraction (white rod minus the 3 dark rails) via SolverManifold
  -- so the white rods pierce cleanly through the center axis of the dark rods
  -- without manual segment splitting!
  let subtractRails w =
        foldl' (\acc rail -> acc >>= \cur -> boolDiff (withSolver SolverManifold cur) (withSolver SolverManifold rail))
               (pure w)
               darkRods
  whiteRods <- mapM subtractRails whiteRaw

  let darkEdge  = strokeSolid (rgb 0.04 0.04 0.05) 0.55
      whiteEdge = strokeSolid (rgb 0.10 0.10 0.12) 0.50

      darkMat = defaultMat
        { matBaseColor      = rgb 0.24 0.25 0.27
        , matSpecular       = 0.10
        , matShininess      = 20.0
        , matShading        = Gouraud
        , matCreaseAngleDeg = 22.0
        }
      whiteMat = defaultMat
        { matBaseColor      = rgb 0.97 0.97 0.98
        , matSpecular       = 0.0
        , matShading        = Gouraud
        , matCreaseAngleDeg = 35.0
        }

      darkNodes = foldl' (<>) mempty
        [ meshNode r |> material darkMat |> silhouette darkEdge
        | r <- darkRods
        ]
      whiteNodes = foldl' (<>) mempty
        [ meshNode r |> material whiteMat |> silhouette whiteEdge
        | r <- whiteRods
        ]

      -- Oblique front-right-above camera matching reference spatial perspective
      cam = defaultCamera
        { camEye    = (1.92, -4.55, 2.82)
        , camTarget = (0.06, -0.18, -0.24)
        , camFovDeg = 34.0
        }

      scene =
        (darkNodes <> whiteNodes)
        |> camera cam
        |> lighting (LightingSpec (0.4, -0.5, 1.0) 0.72 0.28)

  diag <- renderWith defaultRenderOptions (viewport (mm 180) (mm 135)) scene
  outputPdf "/tmp/ruled_rods_v3.pdf" diag

main :: IO ()
main = do
  res <- runMathDrawDefault buildScene
  case res of
    Left err -> putStrLn ("ERROR: " ++ show err)
    Right () -> putStrLn "Rendered /tmp/ruled_rods_v3.pdf"
