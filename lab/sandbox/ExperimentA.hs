-- Experiment A runner: compares (1) repeated negative control, (2) shared Draw (withSplit),
-- and (3) minimal local AST (RecipeAst) on Works 04 and 05 with identical inputs.
module Main (main) where

import qualified MathDraw.Core as C
import MathDraw.Lab
import MathDraw.Lab.Runner (daemonSocketFromEnv, exportFigureBoth)
import RecipeAst
import System.Environment (getArgs)
import System.Exit (exitFailure)
import System.IO (hPutStrLn, stderr)

-- Shared Work 04 geometry parameters.
helixCurve :: C.Curve3D
helixCurve =
  let f t = (cos t, sin t, 0.35 * t)
      df t = (-sin t, cos t, 0.35)
  in curve3dWithTangents f df (0.0, 4.0 * pi) 160

helixProf :: C.Profile2D
helixProf = circleProfile 0.15 20

cylSpec :: C.CylinderSpec
cylSpec = C.CylinderSpec (0.0, 0.0, 0.0) 0.8 0.0 4.0 48 12 True

cut04 :: C.Cutter
cut04 = planeCutter (planeZ 1.5)

view04 :: C.ViewSpec
view04 = defaultView (6.2, -7.8, 4.4) (0.0, 0.0, 2.0)

vp04 :: C.Viewport
vp04 = C.Viewport 240.0 260.0

pipeMat, lowerMat, upperMat :: C.MaterialSpec
pipeMat = glossyMaterial steelBlue
lowerMat = matteMaterial (rgb 0.72 0.76 0.82)
upperMat = matteMaterial (rgb 0.84 0.72 0.56)

sil04 :: C.SilhouetteSpec
sil04 = silhouetteOutline 0.55

-- Path 1 (Negative Control): repeated evaluation via cutBy / lowerHalf / upperHalf.
work04Repeated :: Figure
work04Repeated =
  let pipe = sweep helixProf helixCurve
      section = cutBy defaultSplitSpec cut04 (cylinder 0.8 (0.0, 4.0))
      mkView liftZ =
        scene3d
          [ solid pipeMat sil04 pipe
          , solid lowerMat sil04 (lowerHalf section)
          , solidAt (translate3d (0.0, 0.0, liftZ)) upperMat sil04 (upperHalf section)
          ]
          |> render3d view04 vp04
  in hstackSepM 12.0 [mkView 0.0, mkView 0.5]

-- Path 2 (Mainline Benchmark): explicit shared Draw via withShape + withSplit.
work04SharedDraw :: Figure
work04SharedDraw =
  withShape (sweep helixProf helixCurve) $ \pipe ->
    withSplit defaultSplitSpec cut04 (cylinder 0.8 (0.0, 4.0)) $ \lower upper ->
      let mkView liftZ =
            scene3d
              [ solid pipeMat sil04 pipe
              , solid lowerMat sil04 lower
              , solidAt (translate3d (0.0, 0.0, liftZ)) upperMat sil04 upper
              ]
              |> render3d view04 vp04
      in hstackSepM 12.0 [mkView 0.0, mkView 0.5]

-- Path 3 (Sandbox B): minimal local AST with topological pure-table evaluation.
work04LocalAst :: Figure
work04LocalAst =
  let ((pId, loId, hiId), graph) = runRecipeBuild $ do
        p  <- astSweep (C.SweepSpec True Nothing 1.0e-4) helixProf helixCurve
        c  <- astCylinder cylSpec
        sp <- astSplit defaultSplitSpec cut04 c
        lo <- astNegHalf sp
        hi <- astPosHalf sp
        pure (p, lo, hi)
  in evalGraphDraw graph $ \tbl ->
       case (lookup pId tbl, lookup loId tbl, lookup hiId tbl) of
         (Just pM, Just loM, Just hiM) ->
           let mkView liftZ =
                 let sc = mempty
                       { C.sceneMeshes =
                           [ C.MeshNode pM (transformMatrix identity3d) pipeMat sil04
                           , C.MeshNode loM (transformMatrix identity3d) lowerMat sil04
                           , C.MeshNode hiM (transformMatrix (translate3d (0.0, 0.0, liftZ))) upperMat sil04
                           ]
                       }
                 in C.renderScene view04 vp04 sc
           in hstackSepM 12.0 [mkView 0.0, mkView 0.5]
         _ -> C.drawError (C.DrawError "LAB_AST_MISSING" "missing evaluated meshes")

-- Shared Work 05 parameters.
obliqueCut :: C.Cutter
obliqueCut = planeCutter (planeFromNormalPoint (0.72, 0.42, 0.90) (0.0, 0.0, 0.20))

view05 :: C.ViewSpec
view05 = defaultView (4.6, -5.2, 2.8) (0.0, 0.0, 0.05)

vp05 :: C.Viewport
vp05 = C.Viewport 245.0 245.0

work05Repeated :: Figure
work05Repeated =
  let sec = cutBy defaultSplitSpec obliqueCut (sphere 1.25)
  in scene3d
       [ solidAt (translate3d (-0.11, -0.06, -0.13)) (glossyMaterial steelBlue) sil04 (negativeHalf sec)
       , solidAt (translate3d ( 0.13,  0.07,  0.16)) (glossyMaterial warmAmber) sil04 (positiveHalf sec)
       ]
       |> render3d view05 vp05

work05SharedDraw :: Figure
work05SharedDraw =
  withSplit defaultSplitSpec obliqueCut (sphere 1.25) $ \negH posH ->
    scene3d
      [ solidAt (translate3d (-0.11, -0.06, -0.13)) (glossyMaterial steelBlue) sil04 negH
      , solidAt (translate3d ( 0.13,  0.07,  0.16)) (glossyMaterial warmAmber) sil04 posH
      ]
      |> render3d view05 vp05

work05LocalAst :: Figure
work05LocalAst =
  let ((loId, hiId), graph) = runRecipeBuild $ do
        s  <- astSphere (C.SphereSpec (0.0, 0.0, 0.0) 1.25 48 24)
        sp <- astSplit defaultSplitSpec obliqueCut s
        lo <- astNegHalf sp
        hi <- astPosHalf sp
        pure (lo, hi)
  in evalGraphDraw graph $ \tbl ->
       case (lookup loId tbl, lookup hiId tbl) of
         (Just loM, Just hiM) ->
           let sc = mempty
                 { C.sceneMeshes =
                     [ C.MeshNode loM (transformMatrix (translate3d (-0.11, -0.06, -0.13))) (glossyMaterial steelBlue) sil04
                     , C.MeshNode hiM (transformMatrix (translate3d ( 0.13,  0.07,  0.16))) (glossyMaterial warmAmber) sil04
                     ]
                 }
           in C.renderScene view05 vp05 sc
         _ -> C.drawError (C.DrawError "LAB_AST_MISSING" "missing evaluated meshes")

selectFigure :: String -> String -> Maybe Figure
selectFigure "04" "repeated"    = Just work04Repeated
selectFigure "04" "shared-draw" = Just work04SharedDraw
selectFigure "04" "local-ast"   = Just work04LocalAst
selectFigure "05" "repeated"    = Just work05Repeated
selectFigure "05" "shared-draw" = Just work05SharedDraw
selectFigure "05" "local-ast"   = Just work05LocalAst
selectFigure _ _                = Nothing

main :: IO ()
main = do
  args <- getArgs
  case args of
    [work, mode, pdfPath, svgPath] ->
      case selectFigure work mode of
        Nothing -> do
          hPutStrLn stderr ("Unknown work/mode: " ++ work ++ " " ++ mode)
          exitFailure
        Just fig -> do
          sock <- daemonSocketFromEnv
          res <- exportFigureBoth sock pdfPath svgPath fig
          case res of
            Right () -> pure ()
            Left (C.DrawError code msg) -> do
              hPutStrLn stderr ("ExperimentA error [" ++ code ++ "]: " ++ msg)
              exitFailure
    _ -> do
      hPutStrLn stderr "Usage: ExperimentA <04|05> <repeated|shared-draw|local-ast> <out.pdf> <out.svg>"
      exitFailure
