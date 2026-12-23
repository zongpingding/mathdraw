-- Sandbox B: Minimal local AST for shared 3D split evaluation (Experiment A).
-- Scoped strictly to Works 04-05 nodes: Cylinder, Sphere, Sweep, Split, NegHalf, PosHalf, Placement.
-- Zero unsafePerformIO, zero global IORef, zero Show/call-site cache keys.
module RecipeAst
  ( NodeId (..)
  , AstNode (..)
  , SceneRef (..)
  , AstError (..)
  , RecipeGraph (..)
  , RecipeBuild
  , runRecipeBuild
  , astCylinder
  , astSphere
  , astSweep
  , astSplit
  , astNegHalf
  , astPosHalf
  , validateGraph
  , evalGraphDry
  , evalGraphDraw
  ) where

import qualified MathDraw.Core as C
import MathDraw.Lab.Base (Figure, panelScope)

newtype NodeId = NodeId Int deriving (Show, Eq, Ord)

data AstNode
  = NCylinder C.CylinderSpec
  | NSphere C.SphereSpec
  | NSweep C.SweepSpec C.Profile2D C.Curve3D
  | NSplit C.SplitSpec C.Cutter NodeId
  | NNegHalf NodeId
  | NPosHalf NodeId
  deriving (Show, Eq)

data SceneRef = SceneRef
  { srNode       :: NodeId
  , srTransform  :: C.Mat4
  , srMaterial   :: C.MaterialSpec
  , srSilhouette :: C.SilhouetteSpec
  } deriving (Show, Eq)

data AstError
  = DanglingRef NodeId NodeId
  | TypeMismatch NodeId String
  | CycleDetected NodeId
  deriving (Show, Eq)

newtype RecipeGraph = RecipeGraph [(NodeId, AstNode)] deriving (Show, Eq)

-- Pure state builder assigning sequential local NodeIds (never persisted across runs).
newtype RecipeBuild a = RecipeBuild (Int -> [(NodeId, AstNode)] -> (a, Int, [(NodeId, AstNode)]))

instance Functor RecipeBuild where
  fmap f (RecipeBuild g) = RecipeBuild $ \n acc ->
    let (a, n', acc') = g n acc
    in (f a, n', acc')

instance Applicative RecipeBuild where
  pure x = RecipeBuild $ \n acc -> (x, n, acc)
  RecipeBuild gf <*> RecipeBuild gx = RecipeBuild $ \n acc ->
    let (f, n1, acc1) = gf n acc
        (x, n2, acc2) = gx n1 acc1
    in (f x, n2, acc2)

instance Monad RecipeBuild where
  RecipeBuild gx >>= k = RecipeBuild $ \n acc ->
    let (x, n1, acc1) = gx n acc
        RecipeBuild gy = k x
    in gy n1 acc1

emitNode :: AstNode -> RecipeBuild NodeId
emitNode node = RecipeBuild $ \n acc ->
  let nid = NodeId n
  in (nid, n + 1, acc ++ [(nid, node)])

runRecipeBuild :: RecipeBuild a -> (a, RecipeGraph)
runRecipeBuild (RecipeBuild g) =
  let (res, _, nodes) = g 0 []
  in (res, RecipeGraph nodes)

astCylinder :: C.CylinderSpec -> RecipeBuild NodeId
astCylinder = emitNode . NCylinder

astSphere :: C.SphereSpec -> RecipeBuild NodeId
astSphere = emitNode . NSphere

astSweep :: C.SweepSpec -> C.Profile2D -> C.Curve3D -> RecipeBuild NodeId
astSweep sp pr cr = emitNode (NSweep sp pr cr)

astSplit :: C.SplitSpec -> C.Cutter -> NodeId -> RecipeBuild NodeId
astSplit sp ct target = emitNode (NSplit sp ct target)

astNegHalf :: NodeId -> RecipeBuild NodeId
astNegHalf = emitNode . NNegHalf

astPosHalf :: NodeId -> RecipeBuild NodeId
astPosHalf = emitNode . NPosHalf

data ValKind = KMesh | KSplit deriving (Show, Eq)

-- Static validation: checks dangling refs, expected input types, and topological acyclicity.
validateGraph :: RecipeGraph -> Either AstError ()
validateGraph (RecipeGraph entries) = foldl step (Right []) entries >> Right ()
  where
    step (Left err) _ = Left err
    step (Right env) (nid, node) =
      case checkNode env nid node of
        Left err -> Left err
        Right k  -> Right ((nid, k) : env)

    checkNode env nid node = case node of
      NCylinder _ -> Right KMesh
      NSphere _   -> Right KMesh
      NSweep {}   -> Right KMesh
      NSplit _ _ target -> requireKind env nid target KMesh >> Right KSplit
      NNegHalf spId     -> requireKind env nid spId KSplit >> Right KMesh
      NPosHalf spId     -> requireKind env nid spId KSplit >> Right KMesh

    requireKind env nid ref expected =
      case lookup ref env of
        Nothing
          | ref == nid -> Left (CycleDetected nid)
          | any (\(k, _) -> k == ref) entries -> Left (CycleDetected nid)
          | otherwise -> Left (DanglingRef nid ref)
        Just actual
          | actual /= expected -> Left (TypeMismatch nid ("expected " ++ show expected ++ ", got " ++ show actual))
          | otherwise -> Right ()

-- Pure dry-run interpreter returning the exact sequence of Core ops that would execute.
evalGraphDry :: RecipeGraph -> Either AstError [String]
evalGraphDry g@(RecipeGraph entries) = do
  validateGraph g
  Right (concatMap opName entries)
  where
    opName (_, NCylinder _) = ["MeshCylinder"]
    opName (_, NSphere _)   = ["MeshSphere"]
    opName (_, NSweep {})   = ["MeshSweep"]
    opName (_, NSplit {})   = ["MeshSplit"]
    opName (_, NNegHalf _)  = []
    opName (_, NPosHalf _)  = []

data EvalVal = VMesh C.Mesh3D | VSplit C.SplitResult

-- Evaluate the graph once in topological order inside a single Draw scope,
-- then render one or more views reusing the pure value table.
evalGraphDraw
  :: RecipeGraph
  -> ([(NodeId, C.Mesh3D)] -> Figure)
  -> Figure
evalGraphDraw g@(RecipeGraph entries) renderWithTable = panelScope $
  case validateGraph g of
    Left err -> C.drawError (C.DrawError "LAB_AST_INVALID" (show err))
    Right () -> do
      table <- evalEntries [] entries
      let meshes = [(nid, m) | (nid, VMesh m) <- table]
      renderWithTable meshes

evalEntries :: [(NodeId, EvalVal)] -> [(NodeId, AstNode)] -> C.Draw [(NodeId, EvalVal)]
evalEntries env [] = pure env
evalEntries env ((nid, node) : rest) = do
  val <- evalOne env node
  evalEntries ((nid, val) : env) rest

evalOne :: [(NodeId, EvalVal)] -> AstNode -> C.Draw EvalVal
evalOne _ (NCylinder spec) = VMesh <$> C.meshCylinder spec
evalOne _ (NSphere spec)   = VMesh <$> C.meshSphere spec
evalOne _ (NSweep sp pr cr) = VMesh <$> C.meshSweep sp pr cr
evalOne env (NSplit sp ct target) =
  case lookup target env of
    Just (VMesh m) -> VSplit <$> C.meshSplit sp ct m
    _ -> C.drawError (C.DrawError "LAB_AST_RUNTIME" "missing mesh input for split")
evalOne env (NNegHalf spId) =
  case lookup spId env of
    Just (VSplit sr) -> pure (VMesh (C.splitNegative sr))
    _ -> C.drawError (C.DrawError "LAB_AST_RUNTIME" "missing split result for negative half")
evalOne env (NPosHalf spId) =
  case lookup spId env of
    Just (VSplit sr) -> pure (VMesh (C.splitPositive sr))
    _ -> C.drawError (C.DrawError "LAB_AST_RUNTIME" "missing split result for positive half")
