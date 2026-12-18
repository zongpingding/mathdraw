module Main (main) where

import MathDraw.Core
import System.Environment (getEnv)

sceneFor :: Mesh3D -> Scene3D
sceneFor mesh =
  let identity = [1,0,0,0, 0,1,0,0, 0,0,1,0, 0,0,0,1]
      fill = MaterialSpec (Color 0.23 0.53 0.74 1) Nothing 0.2 28 32 Nothing Nothing PerFacet Gouraud
      edge = SilhouetteSpec (Just (StrokeStyle (Color 0.03 0.10 0.21 1) 0.65 [])) Nothing
  in mempty {sceneMeshes = [MeshNode mesh identity fill edge]}

panel :: CameraSpec -> Mesh3D -> Draw Box2D
panel cam = renderScene view (Viewport 200 200) . sceneFor
  where
    view = ViewSpec cam (LightingSpec (1,1,2) 0.4 0.6)
             (RenderSpec HiddenLine OpaqueOnly Nothing Nothing) Nothing

review :: Draw ()
review = do
  -- Keep the disconnected near-plane crossing outside the panel at every depth.
  square <- meshPolyhedron
    [(-1,-1,0),(1,-1,0),(1,1,0),(-1,1,0), (1.65,0,0),(1.85,0,0),(1.75,0.5,2.5)]
    [[0,1,2],[0,2,3],[4,5,6]]
  let front = CameraSpec (0,0,3) (0,0,0) 52 Nothing (Just 1) (Just 10)
      oblique = CameraSpec (1,-3,5) (0,0,0) 31 Nothing Nothing Nothing
      bore x = meshCylinder (CylinderSpec (x,0,0) 0.29 (-2) 2 36 6 True)
      subtractMesh = meshBool (BoolSpec SolverManifold 32) BoolDifference
      section cap = meshSplit (SplitSpec SolverLightCut 32)
        (PlaneCutter (0,0,1,-0.16) (PlaneCutSpec cap 1.0e-8))
  body <- meshCylinder (CylinderSpec (0,0,0) 1.2 (-0.8) 0.8 72 8 True)
  first <- bore (-0.5) >>= subtractMesh body
  drilled <- bore 0.5 >>= subtractMesh first
  open <- splitNegative <$> section False drilled
  capped <- splitNegative <$> section True drilled
  images <- sequence [panel front square, panel oblique open, panel oblique capped]
  shipoutPdf "review/boundary_review.pdf" Nothing (hcat images)
  shipoutSvg "review/boundary_review.svg" (hcat images)
  shipoutGlb "review/two_holes.glb" (sceneFor capped)
  shipoutGlb "review/uncapped.glb" (sceneFor open)

main :: IO ()
main = do
  sock <- getEnv "MATHDRAW_SOCKET"
  result <- runMathDraw sock review
  either (fail . show) pure result
