-- Pure validation and dry-run op-sequence tests for Sandbox B RecipeAst.
module Main (main) where

import qualified MathDraw.Core as C
import RecipeAst
import System.Exit (exitFailure)
import System.IO (hPutStrLn, stderr)

assertEq :: (Eq a, Show a) => String -> a -> a -> IO ()
assertEq name expected actual =
  if expected == actual
    then putStrLn ("  [PASS] " ++ name)
    else do
      hPutStrLn stderr ("  [FAIL] " ++ name ++ ": expected " ++ show expected ++ ", got " ++ show actual)
      exitFailure

main :: IO ()
main = do
  putStrLn "Running Sandbox B RecipeAst validation tests..."
  let cyl = C.CylinderSpec (0, 0, 0) 0.8 0 4 48 12 True
      cut = C.PlaneCutter (0, 0, 1, -1.5) (C.PlaneCutSpec True 1.0e-8)
      spSpec = C.SplitSpec C.SolverAuto 32.0

  -- 1. Valid split graph emits 1 cylinder and 1 split, zero extra ops for two halves.
  let (_, gValid) = runRecipeBuild $ do
        c  <- astCylinder cyl
        sp <- astSplit spSpec cut c
        _  <- astNegHalf sp
        _  <- astPosHalf sp
        pure ()
  assertEq "valid split dry-run ops" (Right ["MeshCylinder", "MeshSplit"]) (evalGraphDry gValid)

  -- 2. Dangling reference rejected.
  let gDangling = RecipeGraph [(NodeId 0, NSplit spSpec cut (NodeId 99))]
  assertEq "dangling reference rejected" (Left (DanglingRef (NodeId 0) (NodeId 99))) (validateGraph gDangling)

  -- 3. Type mismatch (splitting a SplitResult instead of a Mesh) rejected.
  let gMismatch = RecipeGraph
        [ (NodeId 0, NCylinder cyl)
        , (NodeId 1, NSplit spSpec cut (NodeId 0))
        , (NodeId 2, NSplit spSpec cut (NodeId 1))
        ]
  case validateGraph gMismatch of
    Left (TypeMismatch (NodeId 2) _) -> putStrLn "  [PASS] type mismatch rejected"
    other -> do
      hPutStrLn stderr ("  [FAIL] expected TypeMismatch, got " ++ show other)
      exitFailure

  -- 4. Self-cycle / forward reference rejected.
  let gCycle = RecipeGraph
        [ (NodeId 0, NSplit spSpec cut (NodeId 1))
        , (NodeId 1, NNegHalf (NodeId 0))
        ]
  assertEq "cycle rejected" (Left (CycleDetected (NodeId 0))) (validateGraph gCycle)
  putStrLn "ALL ASTSPEC TESTS PASSED."
