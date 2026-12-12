module Main (main, renderPreview) where

import Control.Arrow ((>>>))
import MathDraw.Core
import MathDraw.Core.Dual (constD)
import System.Environment (getArgs, lookupEnv)
import System.Exit (exitFailure)

-- Normalizes formula glyph contours from physical pt into [0, 1]^2 UV box.
normalizeFormulaPaths :: FormulaLayout2D -> [[Pt2]]
normalizeFormulaPaths layout =
  let w = max 1e-4 (formulaWidthPt layout)
      h = max 1e-4 (formulaHeightPt layout)
      normPt (x, y) = (x / w, y / h)
  in [ map normPt contour | contour <- formulaPaths layout, length contour >= 3 ]

buildTexWrapPanel :: Draw Diagram2D
buildTexWrapPanel = do
  let cyl = cylinder defaultCyl
              { cylCenter = (0.0, 0.0, 0.0)
              , cylRadius = 1.25
              , cylZMin   = -1.85
              , cylZMax   = 1.85
              , cylUSegs  = 48
              , cylVSegs  = 12
              }

  -- Vectorize LaTeX formula on-demand via DvisvgmProvider (cached in DaemonCache).
  formula <- texLayout "$\\mathcal{M} = S^2 \\setminus C$"
  let normContours = normalizeFormulaPaths formula
      rect = uvRect (-1.40, 0.40) (-0.28, 0.28)
      visCol = Color 0.80 0.12 0.18 0.96
      hidCol = Just (Color 0.80 0.12 0.18 0.25)

  wrappedGlyphs <- mapM (wrapOnto cyl rect defaultWrap visCol hidCol) normContours

  -- Foreground swept bar crossing in front of the cylinder to trigger i_overlay 2D clipping.
  let barSpine = curve3d
        (\u -> (constD 1.65, constD (-1.55) + constD 3.10 * u, constD (-0.65) + constD 1.30 * u))
        (0.0, 1.0)
        28
  fgBar <- barSpine |> sweep (circle2d 0.20 20) defaultSweep { sweepCap = True }

  let cylStyle =
        material defaultMat { matBaseColor = Color 0.78 0.84 0.90 0.72, matSpecular = 0.24 }
          >>> transparency PerSheetGroup
          >>> shading Gouraud
          >>> silhouetteBoth
                (stroke (Color 0.14 0.22 0.32 0.92) |> strokeWidthPt 0.80)
                (stroke (Color 0.98 0.88 0.36 0.90) |> strokeWidthPt 0.68 |> dashed 1.15)
      barStyle =
        material defaultMat { matBaseColor = withAlpha 0.95 coral, matSpecular = 0.28 }
          >>> transparency PerSheetGroup
          >>> shading Gouraud
          >>> silhouette (stroke (rgb 0.45 0.16 0.14) |> strokeWidthPt 0.75)
      cam = defaultCamera
              { camEye    = (5.4, -4.4, 2.2)
              , camTarget = (0.1, 0.0, 0.0)
              , camFovDeg = 34.0
              }

  ( meshNode cyl |> cylStyle
    <> mconcat (map wrappedNode wrappedGlyphs)
    <> meshNode fgBar |> barStyle
    )
    |> lighting defaultLight
    |> camera cam
    |> renderViewport (viewport 245.0 215.0)

buildTiltedPlaneProjPanel :: Draw Diagram2D
buildTiltedPlaneProjPanel = do
  let knotSpine = curve3d
        (\u ->
          let a = constD (2.0 * pi) * u
          in ( cos a + constD 0.45 * cos (constD 2.0 * a)
             , sin a - constD 0.45 * sin (constD 2.0 * a)
             , constD 0.55 * sin (constD 3.0 * a) + constD 0.65
             )
        )
        (0.0, 1.0)
        96
  knotMesh <- knotSpine |> sweep (circle2d 0.16 18) defaultSweep { sweepCap = False }

  -- Arbitrary tilted plane constructed from 3 non-collinear points.
  let tiltedPlane = planeFromPoints (-2.0, -2.0, -1.35) (2.0, -2.0, -1.85) (-2.0, 2.0, -1.55)
  projMesh  <- knotMesh |> projectMeshOntoPlane tiltedPlane
  projCurve <- knotSpine |> projectCurveAlong tiltedPlane (0.35, 0.25, -1.0)

  let knotStyle =
        material defaultMat { matBaseColor = withAlpha 0.94 cobalt, matSpecular = 0.30 }
          >>> transparency PerSheetGroup
          >>> shading Gouraud
          >>> silhouette (stroke (Color 0.08 0.18 0.34 0.90) |> strokeWidthPt 0.75)
      shadowStyle =
        material defaultMat { matBaseColor = Color 0.48 0.54 0.64 0.42, matSpecular = 0.0 }
          >>> transparency PerSheetGroup
          >>> shading Faceted
      obliqueStroke = stroke crimson |> strokeWidthPt 1.15
      cam = defaultCamera
              { camEye    = (6.0, -5.5, 3.6)
              , camTarget = (0.0, 0.0, -0.35)
              , camFovDeg = 34.0
              }

  ( meshNode projMesh |> shadowStyle
    <> projCurve |> stroke3d obliqueStroke Nothing
    <> meshNode knotMesh |> knotStyle
    )
    |> lighting defaultLight
    |> camera cam
    |> renderViewport (viewport 245.0 215.0)

buildTexWrapDemo :: FilePath -> FilePath -> Draw ()
buildTexWrapDemo outPdf outSvg = do
  leftPanel  <- buildTexWrapPanel
  rightPanel <- buildTiltedPlaneProjPanel
  let page = leftPanel ||| strutX 14.0 ||| rightPanel
  outputPdf outPdf page
  outputSvg outSvg page

renderPreview :: IO ()
renderPreview = do
  res <- runMathDrawDefault $
    buildTexWrapDemo "../review/phase3_tex_wrap_demo.pdf" "../review/phase3_tex_wrap_demo.svg"
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () -> putStrLn "Rendered ../review/phase3_tex_wrap_demo.{pdf,svg} via mathdraw-daemon"

main :: IO ()
main = do
  args <- getArgs
  defaultSocket <- maybe "/tmp/mathdraw-daemon.sock" id <$> lookupEnv "MATHDRAW_SOCKET"
  let (sockPath, outPdf, outSvg) = case args of
        [s, p, g] -> (s, p, g)
        [s, p]    -> (s, p, "../review/phase3_tex_wrap_demo.svg")
        _         -> (defaultSocket, "../review/phase3_tex_wrap_demo.pdf", "../review/phase3_tex_wrap_demo.svg")
  res <- runMathDraw sockPath (buildTexWrapDemo outPdf outSvg)
  case res of
    Left err -> do
      putStrLn ("MathDraw error: " ++ show err)
      exitFailure
    Right () ->
      putStrLn ("Generated Phase 3 TeX-wrap & projection deliverables: " ++ outPdf ++ ", " ++ outSvg)
