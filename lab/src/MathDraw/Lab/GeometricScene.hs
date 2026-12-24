-- Declarative 2D geometric constraint solver and conjecture finder
-- (inspired by Wolfram GeometricScene, RandomInstance, GeometricSolveValues,
-- GeometricTest, and FindGeometricConjectures).
module MathDraw.Lab.GeometricScene
  ( -- * Scene Variables, Steps & Specification
    PtVar
  , CircVar
  , ScalarVar
  , GeoExpr (..)
  , Constraint (..)
  , GeometricStep (..)
  , SceneSpec
  , GeometricScene
  , emptyScene
  , addFreePoint
  , addFreePointNamed
  , addFixedPoint
  , addFixedPointNamed
  , addUnconstrainedPoint
  , addFreeCircle
  , addFreeCircleNamed
  , addFixedCircle
  , addFreeScalar
  , addUnconstrainedScalar
  , addConstraint
  , addConstraints
  , addStep
  , sceneSteps
  , scenePointNames
  , sceneCircleNames
    -- * Solving & RandomInstance Sampling
  , SolveConfig (..)
  , defaultSolveConfig
  , SolvedScene (..)
  , solveScene
  , randomInstance
  , randomInstances
  , solvedPoint
  , solvedCircle
  , solvedScalar
    -- * GeometricSolveValues
  , geometricSolveValue
  , geometricSolveValues
    -- * GeometricTest
  , GeoPredicate (..)
  , TestOutcome (..)
  , geometricTest
    -- * FindGeometricConjectures
  , ConjectureKind (..)
  , Conjecture (..)
  , findGeometricConjectures
  , formatConjecture
    -- * Wu's Method Algebraic Prover (Discover -> Prove Closed Loop)
  , ProofResult (..)
  , ProvedConjecture (..)
  , isProved
  , provePredicate
  , proveConjecture
  , findAndProveConjectures
    -- * Famous Theorem Scene Entities
  , sceneMalfatti
  , sceneVarignon
  , sceneEulerLine
  , sceneSimsonLine
  ) where

import Data.List (minimumBy, nub, sortOn)
import Data.Ord (comparing)
import Data.Ratio (approxRational, denominator, numerator)
import qualified MathDraw.Core as C
import MathDraw.Lab.Internal.GeoSolver
import MathDraw.Lab.Internal.WuProver

-- ============================================================================
-- Scene Variables, Symbolic Expressions & Declarative Constraints
-- ============================================================================

newtype PtVar     = PtVar Int     deriving (Show, Eq, Ord)
newtype CircVar   = CircVar Int   deriving (Show, Eq, Ord)
newtype ScalarVar = ScalarVar Int deriving (Show, Eq, Ord)

data GeoExpr
  = ExprConst Double
  | ExprScalar ScalarVar
  | ExprDist PtVar PtVar
  | ExprAngle PtVar PtVar PtVar
  | ExprArea PtVar PtVar PtVar
  | ExprRadius CircVar
  | ExprAdd GeoExpr GeoExpr
  | ExprSub GeoExpr GeoExpr
  | ExprMul GeoExpr GeoExpr
  | ExprDiv GeoExpr GeoExpr
  deriving (Show, Eq)

data Constraint
  = CFixPoint PtVar C.Pt2
  | CFixCircle CircVar C.Pt2 Double
  | CFixCircleCenter CircVar C.Pt2
  | CFixScalar ScalarVar Double
  | CDistEq PtVar PtVar Double
  | CEqualDist PtVar PtVar PtVar PtVar
  | CRatioEq PtVar PtVar PtVar PtVar Double
  | CMidpoint PtVar PtVar PtVar
  | CCollinear PtVar PtVar PtVar
  | CParallel PtVar PtVar PtVar PtVar
  | CPerpendicular PtVar PtVar PtVar PtVar
  | CConcyclic PtVar PtVar PtVar PtVar
  | CAngleEq PtVar PtVar PtVar PtVar PtVar PtVar
  | CAngleVal PtVar PtVar PtVar Double
  | CConvex [PtVar] Double
  | CCongruentTri (PtVar, PtVar, PtVar) (PtVar, PtVar, PtVar)
  | CSimilarTri (PtVar, PtVar, PtVar) (PtVar, PtVar, PtVar)
  | COnCircle PtVar CircVar
  | CTangentLineSigned CircVar PtVar PtVar Double
  | CTangentExt CircVar CircVar
  | CTangentInt CircVar CircVar
  | CInDisk PtVar CircVar Double
  | CInTriangle PtVar PtVar PtVar PtVar Double
  | COnSegment PtVar PtVar PtVar Double
  | CEqualExpr GeoExpr GeoExpr
  | CPositiveRadius CircVar Double
  | CPositiveArea PtVar PtVar PtVar Double
  | CDistMin PtVar PtVar Double
  deriving (Show, Eq)

data GeometricStep = GeometricStep
  { gsName        :: String
  , gsConstraints :: [Constraint]
  } deriving (Show, Eq)

data UnconstrainedParam
  = UncPoint PtVar (Double, Double, Double, Double)
  | UncScalar ScalarVar (Double, Double)
  deriving (Show, Eq)

data SceneSpec = SceneSpec
  { ssNumScalars    :: Int
  , ssInitHints     :: [(Int, Double)]
  , ssConstraints   :: [Constraint]
  , ssSteps         :: [GeometricStep]
  , ssPointNames    :: [(String, PtVar)]
  , ssCircleNames   :: [(String, CircVar)]
  , ssUnconstrained :: [UnconstrainedParam]
  } deriving (Show, Eq)

type GeometricScene = SceneSpec

emptyScene :: SceneSpec
emptyScene = SceneSpec 0 [] [] [] [] [] []

addFreePoint :: C.Pt2 -> SceneSpec -> (PtVar, SceneSpec)
addFreePoint (x0, y0) sc =
  let idx = ssNumScalars sc
      sc' = sc { ssNumScalars = idx + 2
               , ssInitHints  = ssInitHints sc ++ [(idx, x0), (idx + 1, y0)]
               }
  in (PtVar idx, sc')

addFreePointNamed :: String -> C.Pt2 -> SceneSpec -> (PtVar, SceneSpec)
addFreePointNamed nm pt sc =
  let (pv, sc1) = addFreePoint pt sc
  in (pv, sc1 { ssPointNames = ssPointNames sc1 ++ [(nm, pv)] })

addFixedPoint :: C.Pt2 -> SceneSpec -> (PtVar, SceneSpec)
addFixedPoint pt sc =
  let (pv, sc1) = addFreePoint pt sc
  in (pv, addConstraint (CFixPoint pv pt) sc1)

addFixedPointNamed :: String -> C.Pt2 -> SceneSpec -> (PtVar, SceneSpec)
addFixedPointNamed nm pt sc =
  let (pv, sc1) = addFreePointNamed nm pt sc
  in (pv, addConstraint (CFixPoint pv pt) sc1)

-- Declare an unconstrained point sampled inside (xmin, xmax, ymin, ymax) per RandomInstance.
addUnconstrainedPoint :: String -> (Double, Double, Double, Double) -> SceneSpec -> (PtVar, SceneSpec)
addUnconstrainedPoint nm box@(x0, x1, y0, y1) sc =
  let midPt = (0.5 * (x0 + x1), 0.5 * (y0 + y1))
      (pv, sc1) = addFreePointNamed nm midPt sc
  in (pv, sc1 { ssUnconstrained = ssUnconstrained sc1 ++ [UncPoint pv box] })

addFreeCircle :: C.Pt2 -> Double -> SceneSpec -> (CircVar, SceneSpec)
addFreeCircle (cx0, cy0) r0 sc =
  let idx = ssNumScalars sc
      sc' = sc { ssNumScalars = idx + 3
               , ssInitHints  = ssInitHints sc ++ [(idx, cx0), (idx + 1, cy0), (idx + 2, r0)]
               }
  in (CircVar idx, sc')

addFreeCircleNamed :: String -> C.Pt2 -> Double -> SceneSpec -> (CircVar, SceneSpec)
addFreeCircleNamed nm center r0 sc =
  let (cv, sc1) = addFreeCircle center r0 sc
  in (cv, sc1 { ssCircleNames = ssCircleNames sc1 ++ [(nm, cv)] })

addFixedCircle :: C.Pt2 -> Double -> SceneSpec -> (CircVar, SceneSpec)
addFixedCircle center rad sc =
  let (cv, sc1) = addFreeCircle center rad sc
  in (cv, addConstraint (CFixCircle cv center rad) sc1)

addFreeScalar :: Double -> SceneSpec -> (ScalarVar, SceneSpec)
addFreeScalar v0 sc =
  let idx = ssNumScalars sc
      sc' = sc { ssNumScalars = idx + 1
               , ssInitHints  = ssInitHints sc ++ [(idx, v0)]
               }
  in (ScalarVar idx, sc')

addUnconstrainedScalar :: String -> (Double, Double) -> SceneSpec -> (ScalarVar, SceneSpec)
addUnconstrainedScalar _ rng@(lo, hi) sc =
  let (sv, sc1) = addFreeScalar (0.5 * (lo + hi)) sc
  in (sv, sc1 { ssUnconstrained = ssUnconstrained sc1 ++ [UncScalar sv rng] })

addConstraint :: Constraint -> SceneSpec -> SceneSpec
addConstraint c sc = sc { ssConstraints = ssConstraints sc ++ [c] }

addConstraints :: [Constraint] -> SceneSpec -> SceneSpec
addConstraints cs sc = sc { ssConstraints = ssConstraints sc ++ cs }

addStep :: String -> [Constraint] -> SceneSpec -> SceneSpec
addStep nm cs sc =
  sc { ssConstraints = ssConstraints sc ++ cs
     , ssSteps       = ssSteps sc ++ [GeometricStep nm cs]
     }

sceneSteps :: SceneSpec -> [GeometricStep]
sceneSteps = ssSteps

scenePointNames :: SceneSpec -> [(String, PtVar)]
scenePointNames = ssPointNames

sceneCircleNames :: SceneSpec -> [(String, CircVar)]
sceneCircleNames = ssCircleNames

-- ============================================================================
-- Dual-Number Expression & Constraint Evaluation
-- ============================================================================

getPt :: [Dual] -> PtVar -> (Dual, Dual)
getPt xs (PtVar i) = (xs !! i, xs !! (i + 1))

getCirc :: [Dual] -> CircVar -> (Dual, Dual, Dual)
getCirc xs (CircVar i) = (xs !! i, xs !! (i + 1), xs !! (i + 2))

getScalar :: [Dual] -> ScalarVar -> Dual
getScalar xs (ScalarVar i) = xs !! i

distDual :: [Dual] -> PtVar -> PtVar -> Dual
distDual xs p1 p2 =
  let (x1, y1) = getPt xs p1
      (x2, y2) = getPt xs p2
  in dHypot (x2 - x1) (y2 - y1)

cosAngleDual :: [Dual] -> PtVar -> PtVar -> PtVar -> Dual
cosAngleDual xs pA pV pB =
  let (xa, ya) = getPt xs pA
      (xv, yv) = getPt xs pV
      (xb, yb) = getPt xs pB
      ux = xa - xv; uy = ya - yv
      vx = xb - xv; vy = yb - yv
  in (ux * vx + uy * vy) / (dHypot ux uy * dHypot vx vy)

dAcos :: Dual -> Dual
dAcos (Dual a da) =
  let c = max (-0.999999999) (min 0.999999999 a)
  in Dual (acos c) (-da / sqrt (1.0 - c * c))

evalExprDual :: [Dual] -> GeoExpr -> Dual
evalExprDual xs expr = case expr of
  ExprConst v       -> dConst v
  ExprScalar sv     -> getScalar xs sv
  ExprDist a b      -> distDual xs a b
  ExprAngle a v b   -> dAcos (cosAngleDual xs a v b)
  ExprArea a b c    ->
    let (x1, y1) = getPt xs a; (x2, y2) = getPt xs b; (x3, y3) = getPt xs c
    in dConst 0.5 * abs ((x2 - x1) * (y3 - y1) - (y2 - y1) * (x3 - x1))
  ExprRadius cv     -> let (_, _, r) = getCirc xs cv in r
  ExprAdd e1 e2     -> evalExprDual xs e1 + evalExprDual xs e2
  ExprSub e1 e2     -> evalExprDual xs e1 - evalExprDual xs e2
  ExprMul e1 e2     -> evalExprDual xs e1 * evalExprDual xs e2
  ExprDiv e1 e2     -> evalExprDual xs e1 / evalExprDual xs e2

concyclicResidual :: [Dual] -> PtVar -> PtVar -> PtVar -> PtVar -> Dual
concyclicResidual xs p1 p2 p3 p4 =
  let (x1, y1) = getPt xs p1; (x2, y2) = getPt xs p2
      (x3, y3) = getPt xs p3; (x4, y4) = getPt xs p4
      ax = x2 - x1; ay = y2 - y1; asq = ax * ax + ay * ay
      bx = x3 - x1; by = y3 - y1; bsq = bx * bx + by * by
      cx = x4 - x1; cy = y4 - y1; csq = cx * cx + cy * cy
      det = ax * (by * csq - bsq * cy)
          - ay * (bx * csq - bsq * cx)
          + asq * (bx * cy - by * cx)
      scale = (asq + bsq + csq) / dConst 3.0 + dConst 1.0e-6
  in det / (scale * scale)

evalConstraint :: [Dual] -> Constraint -> [Dual]
evalConstraint xs con = case con of
  CFixPoint pv (tx, ty)         -> let (x, y) = getPt xs pv in [x - dConst tx, y - dConst ty]
  CFixCircle cv (tx, ty) tr     -> let (cx, cy, r) = getCirc xs cv in [cx - dConst tx, cy - dConst ty, r - dConst tr]
  CFixCircleCenter cv (tx, ty)  -> let (cx, cy, _) = getCirc xs cv in [cx - dConst tx, cy - dConst ty]
  CFixScalar sv tv              -> [getScalar xs sv - dConst tv]
  CDistEq p1 p2 target          -> [distDual xs p1 p2 - dConst target]
  CEqualDist p1 p2 p3 p4        -> [distDual xs p1 p2 - distDual xs p3 p4]
  CRatioEq p1 p2 p3 p4 k        -> [distDual xs p1 p2 - dConst k * distDual xs p3 p4]
  CMidpoint m a b               ->
    let (xm, ym) = getPt xs m; (xa, ya) = getPt xs a; (xb, yb) = getPt xs b
    in [xm - dConst 0.5 * (xa + xb), ym - dConst 0.5 * (ya + yb)]
  CCollinear p1 p2 p3           ->
    let (x1, y1) = getPt xs p1; (x2, y2) = getPt xs p2; (x3, y3) = getPt xs p3
    in [(x2 - x1) * (y3 - y1) - (y2 - y1) * (x3 - x1)]
  CParallel p1 p2 p3 p4         ->
    let (x1, y1) = getPt xs p1; (x2, y2) = getPt xs p2
        (x3, y3) = getPt xs p3; (x4, y4) = getPt xs p4
    in [(x2 - x1) * (y4 - y3) - (y2 - y1) * (x4 - x3)]
  CPerpendicular p1 p2 p3 p4    ->
    let (x1, y1) = getPt xs p1; (x2, y2) = getPt xs p2
        (x3, y3) = getPt xs p3; (x4, y4) = getPt xs p4
    in [(x2 - x1) * (x4 - x3) + (y2 - y1) * (y4 - y3)]
  CConcyclic p1 p2 p3 p4        -> [concyclicResidual xs p1 p2 p3 p4]
  CAngleEq a1 v1 b1 a2 v2 b2    -> [cosAngleDual xs a1 v1 b1 - cosAngleDual xs a2 v2 b2]
  CAngleVal a v b theta         -> [cosAngleDual xs a v b - dConst (cos theta)]
  _                             -> evalGeomAndRegion xs con

evalGeomAndRegion :: [Dual] -> Constraint -> [Dual]
evalGeomAndRegion xs con = case con of
  CConvex pts margin ->
    let n = length pts
        triples = [(pts !! i, pts !! ((i + 1) `mod` n), pts !! ((i + 2) `mod` n)) | i <- [0 .. n - 1]]
        turn (a, b, c) =
          let (x1, y1) = getPt xs a; (x2, y2) = getPt xs b; (x3, y3) = getPt xs c
          in dHinge (dConst margin - ((x2 - x1) * (y3 - y2) - (y2 - y1) * (x3 - x2)))
    in if n < 3 then [] else map turn triples
  CCongruentTri (a1, b1, c1) (a2, b2, c2) ->
    [ distDual xs a1 b1 - distDual xs a2 b2
    , distDual xs b1 c1 - distDual xs b2 c2
    , distDual xs c1 a1 - distDual xs c2 a2 ]
  CSimilarTri (a1, b1, c1) (a2, b2, c2) ->
    [ distDual xs a1 b1 * distDual xs b2 c2 - distDual xs b1 c1 * distDual xs a2 b2
    , distDual xs b1 c1 * distDual xs c2 a2 - distDual xs c1 a1 * distDual xs b2 c2 ]
  COnCircle pv cv ->
    let (px, py) = getPt xs pv; (cx, cy, r) = getCirc xs cv
    in [dHypot (px - cx) (py - cy) - r]
  CTangentLineSigned cv p1 p2 sgn ->
    let (cx, cy, r) = getCirc xs cv
        (x1, y1) = getPt xs p1; (x2, y2) = getPt xs p2
        dx = x2 - x1; dy = y2 - y1
    in [(dx * (cy - y1) - dy * (cx - x1)) / dHypot dx dy - dConst sgn * r]
  CTangentExt c1 c2 ->
    let (x1, y1, r1) = getCirc xs c1; (x2, y2, r2) = getCirc xs c2
    in [dHypot (x2 - x1) (y2 - y1) - (r1 + r2)]
  CTangentInt c1 c2 ->
    let (x1, y1, r1) = getCirc xs c1; (x2, y2, r2) = getCirc xs c2
    in [dHypot (x2 - x1) (y2 - y1) - (r1 - r2)]
  CInDisk pv cv margin ->
    let (px, py) = getPt xs pv; (cx, cy, r) = getCirc xs cv
    in [dHinge (dHypot (px - cx) (py - cy) - (r - dConst margin))]
  CInTriangle pv a b c margin ->
    let sideDist p1 p2 =
          let (px, py) = getPt xs pv; (x1, y1) = getPt xs p1; (x2, y2) = getPt xs p2
              dx = x2 - x1; dy = y2 - y1
          in dHinge (dConst margin - (dx * (py - y1) - dy * (px - x1)) / dHypot dx dy)
    in [sideDist a b, sideDist b c, sideDist c a]
  COnSegment pv a b margin ->
    let (px, py) = getPt xs pv; (x1, y1) = getPt xs a; (x2, y2) = getPt xs b
        dx = x2 - x1; dy = y2 - y1
        len2 = dx * dx + dy * dy + dConst 1.0e-12
        t = ((px - x1) * dx + (py - y1) * dy) / len2
        col = (dx * (py - y1) - dy * (px - x1)) / dSqrt len2
    in [col, dHinge (dConst margin - t), dHinge (t - (dConst 1.0 - dConst margin))]
  CEqualExpr e1 e2              -> [evalExprDual xs e1 - evalExprDual xs e2]
  CPositiveRadius cv minR       -> let (_, _, r) = getCirc xs cv in [dHinge (dConst minR - r)]
  CPositiveArea p1 p2 p3 minA   ->
    let (x1, y1) = getPt xs p1; (x2, y2) = getPt xs p2; (x3, y3) = getPt xs p3
    in [dHinge (dConst minA - ((x2 - x1) * (y3 - y1) - (y2 - y1) * (x3 - x1)))]
  CDistMin p1 p2 minD           -> [dHinge (dConst minD - distDual xs p1 p2)]
  _                             -> []

evalResiduals :: [Constraint] -> [Double] -> [Double]
evalResiduals cs xs =
  let ds = map dConst xs
  in [val | Dual val _ <- concatMap (evalConstraint ds) cs]

evalResAndJacCols :: [Constraint] -> [Double] -> ([Double], [[Double]])
evalResAndJacCols cs xs =
  let n = length xs
      evalCol j =
        let ds = [Dual v (if i == j then 1.0 else 0.0) | (i, v) <- zip [0 :: Int ..] xs]
        in concatMap (evalConstraint ds) cs
      cols = [evalCol j | j <- [0 .. n - 1]]
      res  = case cols of
               []       -> []
               (c0 : _) -> [v | Dual v _ <- c0]
      jCols = [[dv | Dual _ dv <- col] | col <- cols]
  in (res, jCols)

-- ============================================================================
-- Multi-Start LM Solver & RandomInstance Sampling
-- ============================================================================

data SolveConfig = SolveConfig
  { scMaxIter  :: Int
  , scRestarts :: Int
  , scTol      :: Double
  , scJitter   :: Double
  } deriving (Show, Eq)

defaultSolveConfig :: SolveConfig
defaultSolveConfig = SolveConfig
  { scMaxIter  = 160
  , scRestarts = 8
  , scTol      = 1.0e-10
  , scJitter   = 0.35
  }

data SolvedScene = SolvedScene
  { srValues      :: [Double]
  , srMaxResidual :: Double
  , srIterations  :: Int
  , srRestartUsed :: Int
  } deriving (Show, Eq)

initialVector :: SceneSpec -> [Double]
initialVector sc =
  let lookupHint i = maybe 0.0 id (lookup i (ssInitHints sc))
  in [lookupHint i | i <- [0 .. ssNumScalars sc - 1]]

solveScene :: SolveConfig -> SceneSpec -> Either String SolvedScene
solveScene cfg sc =
  let x0 = initialVector sc
      cs = ssConstraints sc
      evR  = evalResiduals cs
      evRJ = evalResAndJacCols cs
      tryRestart k =
        let xStart = jitterVec k (scJitter cfg) x0
            (xSol, err, iters) = runLM evR evRJ (scMaxIter cfg) (scTol cfg) xStart
        in SolvedScene xSol err iters k
      attempts = [tryRestart k | k <- [0 .. max 0 (scRestarts cfg)]]
      best = minimumBy (comparing srMaxResidual) attempts
  in if srMaxResidual best <= max 1.0e-6 (scTol cfg * 100.0) && not (isNaN (srMaxResidual best))
       then Right best
       else Left ("GeometricScene solver did not converge (best residual = " ++ show (srMaxResidual best) ++ ")")

-- Sample all UnconstrainedParameters deterministically from a seed and pin them.
instantiateUnconstrained :: Int -> SceneSpec -> SceneSpec
instantiateUnconstrained seed sc =
  let unc = ssUnconstrained sc
      us  = lcgUniforms (seed * 313 + 71) (2 * length unc + 4)
      go [] _ acc = acc
      go (UncPoint pv (x0, x1, y0, y1) : rest) (u1 : u2 : rs) acc =
        let pt = (x0 + u1 * (x1 - x0), y0 + u2 * (y1 - y0))
        in go rest rs (CFixPoint pv pt : acc)
      go (UncScalar sv (lo, hi) : rest) (u1 : rs) acc =
        go rest rs (CFixScalar sv (lo + u1 * (hi - lo)) : acc)
      go _ _ acc = acc
      pins = go unc us []
  in sc { ssConstraints = ssConstraints sc ++ pins }

randomInstance :: Int -> SolveConfig -> SceneSpec -> Either String SolvedScene
randomInstance seed cfg sc =
  let scInst = instantiateUnconstrained seed sc
      xBase  = initialVector scInst
      x0     = jitterVec (seed + 1) (scJitter cfg * 0.5) xBase
      scSeed = scInst { ssInitHints = zip [0 :: Int ..] x0 }
  in solveScene cfg scSeed

randomInstances :: Int -> Int -> SolveConfig -> SceneSpec -> [SolvedScene]
randomInstances seed count cfg sc = take count (go seed (count * 8))
  where
    go _ budget | budget <= 0 = []
    go s budget =
      case randomInstance s cfg sc of
        Right sol -> sol : go (s + 17) (budget - 1)
        Left _    -> go (s + 17) (budget - 1)

solvedPoint :: SolvedScene -> PtVar -> C.Pt2
solvedPoint sol (PtVar i) = (srValues sol !! i, srValues sol !! (i + 1))

solvedCircle :: SolvedScene -> CircVar -> (C.Pt2, Double)
solvedCircle sol (CircVar i) =
  let vs = srValues sol
  in ((vs !! i, vs !! (i + 1)), vs !! (i + 2))

solvedScalar :: SolvedScene -> ScalarVar -> Double
solvedScalar sol (ScalarVar i) = srValues sol !! i

-- ============================================================================
-- GeometricSolveValues
-- ============================================================================

geometricSolveValue :: SolvedScene -> GeoExpr -> Double
geometricSolveValue sol expr =
  let Dual val _ = evalExprDual (map dConst (srValues sol)) expr
  in val

geometricSolveValues :: SolvedScene -> [GeoExpr] -> [Double]
geometricSolveValues sol = map (geometricSolveValue sol)

-- ============================================================================
-- GeometricTest
-- ============================================================================

data GeoPredicate
  = PredCollinear PtVar PtVar PtVar
  | PredConcyclic PtVar PtVar PtVar PtVar
  | PredParallel PtVar PtVar PtVar PtVar
  | PredPerpendicular PtVar PtVar PtVar PtVar
  | PredEqualDist PtVar PtVar PtVar PtVar
  | PredEqualAngle PtVar PtVar PtVar PtVar PtVar PtVar
  | PredMidpoint PtVar PtVar PtVar
  | PredOnCircle PtVar CircVar
  | PredTangentExt CircVar CircVar
  | PredTangentInt CircVar CircVar
  | PredConvex [PtVar]
  | PredInTriangle PtVar PtVar PtVar PtVar
  | PredInDisk PtVar CircVar
  deriving (Show, Eq)

data TestOutcome = TestOutcome
  { toPassed   :: Bool
  , toMaxError :: Double
  , toSummary  :: String
  } deriving (Show, Eq)

predicateToConstraint :: GeoPredicate -> Constraint
predicateToConstraint pr = case pr of
  PredCollinear a b c           -> CCollinear a b c
  PredConcyclic a b c d         -> CConcyclic a b c d
  PredParallel a b c d          -> CParallel a b c d
  PredPerpendicular a b c d     -> CPerpendicular a b c d
  PredEqualDist a b c d         -> CEqualDist a b c d
  PredEqualAngle a1 v1 b1 a2 v2 b2 -> CAngleEq a1 v1 b1 a2 v2 b2
  PredMidpoint m a b            -> CMidpoint m a b
  PredOnCircle p c              -> COnCircle p c
  PredTangentExt c1 c2          -> CTangentExt c1 c2
  PredTangentInt c1 c2          -> CTangentInt c1 c2
  PredConvex pts                -> CConvex pts 0.0
  PredInTriangle p a b c        -> CInTriangle p a b c 0.0
  PredInDisk p c                -> CInDisk p c 0.0

geometricTest :: Double -> [SolvedScene] -> GeoPredicate -> TestOutcome
geometricTest tol sols pr =
  let con = predicateToConstraint pr
      errs = [normInf (evalResiduals [con] (srValues s)) | s <- sols]
      maxE = if null errs then 1.0 / 0.0 else maximum errs
      ok   = not (null sols) && maxE <= tol
      msg  = (if ok then "PASS" else "FAIL") ++ " (maxErr=" ++ show maxE ++ ", n=" ++ show (length sols) ++ ")"
  in TestOutcome ok maxE msg

-- ============================================================================
-- FindGeometricConjectures (Multi-Instance Automated Theorem Discovery)
-- ============================================================================

data ConjectureKind
  = ConjCollinear String String String
  | ConjMidpoint String String String
  | ConjConcyclic String String String String
  | ConjParallel String String String String
  | ConjPerp String String String String
  | ConjEqualDist String String String String
  deriving (Show, Eq)

data Conjecture = Conjecture
  { conjKind     :: ConjectureKind
  , conjMaxError :: Double
  , conjLabel    :: String
  } deriving (Show, Eq)

formatConjecture :: Conjecture -> String
formatConjecture = conjLabel

-- Normalized collinearity residual (distance from b to line ac, scale-free).
collinearErr :: SolvedScene -> PtVar -> PtVar -> PtVar -> Double
collinearErr sol a b c =
  let (x1, y1) = solvedPoint sol a
      (x2, y2) = solvedPoint sol b
      (x3, y3) = solvedPoint sol c
      cross = abs ((x2 - x1) * (y3 - y1) - (y2 - y1) * (x3 - x1))
      d12 = hypot2 (x2 - x1) (y2 - y1)
      d23 = hypot2 (x3 - x2) (y3 - y2)
      d31 = hypot2 (x1 - x3) (y1 - y3)
      perim = max 1.0e-9 (d12 + d23 + d31)
  in cross / (perim * perim)

hypot2 :: Double -> Double -> Double
hypot2 dx dy = sqrt (dx * dx + dy * dy)

distinctPts :: [SolvedScene] -> [PtVar] -> Bool
distinctPts sols pts =
  all (\s -> all (\(p, q) ->
    let (x1, y1) = solvedPoint s p; (x2, y2) = solvedPoint s q
    in hypot2 (x2 - x1) (y2 - y1) > 1.0e-3) (pairs pts)) sols
  where
    pairs [] = []
    pairs (x : xs) = [(x, y) | y <- xs] ++ pairs xs

findGeometricConjectures :: Int -> Int -> SceneSpec -> [Conjecture]
findGeometricConjectures seed numInst sc =
  let cfg  = defaultSolveConfig { scRestarts = 4, scMaxIter = 140 }
      sols = if null (ssUnconstrained sc)
               then case solveScene cfg sc of { Right s -> [s]; Left _ -> [] }
               else randomInstances seed numInst cfg sc
      pts  = ssPointNames sc
      tol  = 1.0e-5
  in if null sols then []
     else sortOn conjMaxError $
            discoverTriples tol sols pts ++ discoverQuadruples tol sols pts

discoverTriples :: Double -> [SolvedScene] -> [(String, PtVar)] -> [Conjecture]
discoverTriples tol sols pts =
  let idxPts = zip [0 :: Int ..] pts
      triples = [ (a, b, c)
                | (i, a) <- idxPts, (j, b) <- idxPts, j > i
                , (k, c) <- idxPts, k > j ]
      checkCol ((na, pa), (nb, pb), (nc, pc)) =
        let err = maximum [collinearErr s pa pb pc | s <- sols]
        in [Conjecture (ConjCollinear na nb nc) err ("Collinear(" ++ na ++ ", " ++ nb ++ ", " ++ nc ++ ")")
           | distinctPts sols [pa, pb, pc] && err < tol]
      checkMid ((na, pa), (nb, pb), (nc, pc)) =
        let tryM (nm, pm) (n1, p1) (n2, p2) =
              let e = toMaxError (geometricTest tol sols (PredMidpoint pm p1 p2))
              in [Conjecture (ConjMidpoint nm n1 n2) e (nm ++ " = Midpoint(" ++ n1 ++ ", " ++ n2 ++ ")")
                 | distinctPts sols [pm, p1, p2] && e < tol]
        in tryM (na, pa) (nb, pb) (nc, pc)
           ++ tryM (nb, pb) (na, pa) (nc, pc)
           ++ tryM (nc, pc) (na, pa) (nb, pb)
  in concatMap checkCol triples ++ concatMap checkMid triples

discoverQuadruples :: Double -> [SolvedScene] -> [(String, PtVar)] -> [Conjecture]
discoverQuadruples tol sols pts =
  let idxPts = zip [0 :: Int ..] pts
      quads = [ (a, b, c, d)
              | (i, a) <- idxPts, (j, b) <- idxPts, j > i
              , (k, c) <- idxPts, k > j, (l, d) <- idxPts, l > k ]
      segs = [ ((i, a), (j, b)) | (i, a) <- idxPts, (j, b) <- idxPts, j > i ]
      segPairs = [ (s1, s2)
                 | (p, s1@((i1, _), (j1, _))) <- zip [0 :: Int ..] segs
                 , (q, s2@((i2, _), (j2, _))) <- zip [0 :: Int ..] segs
                 , q > p, i1 /= i2, i1 /= j2, j1 /= i2, j1 /= j2 ]
      checkConc ((na, pa), (nb, pb), (nc, pc), (nd, pd)) =
        let notCol = all (\(u, v, w) -> maximum [collinearErr s u v w | s <- sols] > 1.0e-3)
                       [(pa, pb, pc), (pa, pb, pd), (pa, pc, pd), (pb, pc, pd)]
            e = toMaxError (geometricTest tol sols (PredConcyclic pa pb pc pd))
        in [Conjecture (ConjConcyclic na nb nc nd) e ("Concyclic(" ++ na ++ ", " ++ nb ++ ", " ++ nc ++ ", " ++ nd ++ ")")
           | distinctPts sols [pa, pb, pc, pd] && notCol && e < tol]
      checkSegPair (((_, (na, pa)), (_, (nb, pb))), ((_, (nc, pc)), (_, (nd, pd)))) =
        let ok = distinctPts sols [pa, pb, pc, pd]
            ePar  = toMaxError (geometricTest tol sols (PredParallel pa pb pc pd))
            ePerp = toMaxError (geometricTest tol sols (PredPerpendicular pa pb pc pd))
            eDist = toMaxError (geometricTest tol sols (PredEqualDist pa pb pc pd))
        in [Conjecture (ConjParallel na nb nc nd) ePar (na ++ nb ++ " || " ++ nc ++ nd) | ok && ePar < tol]
           ++ [Conjecture (ConjPerp na nb nc nd) ePerp (na ++ nb ++ " perp " ++ nc ++ nd) | ok && ePerp < tol]
           ++ [Conjecture (ConjEqualDist na nb nc nd) eDist ("|" ++ na ++ nb ++ "| = |" ++ nc ++ nd ++ "|") | ok && eDist < tol]
  in concatMap checkConc quads ++ concatMap checkSegPair segPairs

-- ============================================================================
-- Built-In Famous Theorem Scenes (Wolfram GeometricScene Entities)
-- ============================================================================

-- Malfatti's problem: three mutually tangent circles inside a scalene triangle.
sceneMalfatti :: (SceneSpec, (PtVar, PtVar, PtVar), (CircVar, CircVar, CircVar))
sceneMalfatti =
  let (vA, s1) = addFixedPointNamed "A" (0.0, 0.0) emptyScene
      (vB, s2) = addFixedPointNamed "B" (5.6, 0.0) s1
      (vC, s3) = addFixedPointNamed "C" (1.5, 4.1) s2
      (c1, s4) = addFreeCircleNamed "C1" (1.2, 0.9) 0.7 s3
      (c2, s5) = addFreeCircleNamed "C2" (3.6, 0.8) 0.7 s4
      (c3, s6) = addFreeCircleNamed "C3" (1.8, 2.5) 0.7 s5
      sc = addStep "Malfatti tangencies"
             [ CTangentLineSigned c1 vA vB 1.0, CTangentLineSigned c1 vC vA 1.0
             , CTangentLineSigned c2 vA vB 1.0, CTangentLineSigned c2 vB vC 1.0
             , CTangentLineSigned c3 vB vC 1.0, CTangentLineSigned c3 vC vA 1.0
             , CTangentExt c1 c2, CTangentExt c2 c3, CTangentExt c3 c1
             , CPositiveRadius c1 0.1, CPositiveRadius c2 0.1, CPositiveRadius c3 0.1
             ] s6
  in (sc, (vA, vB, vC), (c1, c2, c3))

-- Varignon's Theorem: midpoints of any convex quadrilateral form a parallelogram
-- of exactly half the area.
sceneVarignon :: (SceneSpec, (PtVar, PtVar, PtVar, PtVar), (PtVar, PtVar, PtVar, PtVar))
sceneVarignon =
  let (pA, s1) = addUnconstrainedPoint "A" (0.0, 1.2, 0.0, 1.0) emptyScene
      (pB, s2) = addUnconstrainedPoint "B" (3.2, 4.8, 0.0, 1.1) s1
      (pC, s3) = addUnconstrainedPoint "C" (2.8, 4.5, 2.6, 3.8) s2
      (pD, s4) = addUnconstrainedPoint "D" (0.2, 1.6, 2.4, 3.6) s3
      (m1, s5) = addFreePointNamed "M1" (2.0, 0.4) s4
      (m2, s6) = addFreePointNamed "M2" (3.8, 1.8) s5
      (m3, s7) = addFreePointNamed "M3" (2.2, 3.2) s6
      (m4, s8) = addFreePointNamed "M4" (0.6, 1.7) s7
      sc = addStep "Edge midpoints"
             [ CConvex [pA, pB, pC, pD] 0.2
             , CMidpoint m1 pA pB, CMidpoint m2 pB pC
             , CMidpoint m3 pC pD, CMidpoint m4 pD pA
             ] s8
  in (sc, (pA, pB, pC, pD), (m1, m2, m3, m4))

-- Euler Line: circumcenter O, centroid G, and orthocenter H of any triangle
-- are collinear (discovered automatically by findGeometricConjectures).
sceneEulerLine :: (SceneSpec, (PtVar, PtVar, PtVar), (PtVar, PtVar, PtVar))
sceneEulerLine =
  let (pA, s1) = addUnconstrainedPoint "A" (0.0, 1.0, 0.0, 0.8) emptyScene
      (pB, s2) = addUnconstrainedPoint "B" (3.6, 5.0, 0.0, 0.8) s1
      (pC, s3) = addUnconstrainedPoint "C" (1.2, 3.0, 2.6, 4.0) s2
      (pO, s4) = addFreePointNamed "O" (2.2, 1.4) s3
      (pG, s5) = addFreePointNamed "G" (2.2, 1.3) s4
      (pH, s6) = addFreePointNamed "H" (2.2, 1.8) s5
      (mAB, s7) = addFreePoint (2.2, 0.2) s6
      (mBC, s8) = addFreePoint (3.2, 1.8) s7
      sc = addStep "Circumcenter O" [CEqualDist pO pA pO pB, CEqualDist pO pB pO pC]
         $ addStep "Centroid G" [CMidpoint mAB pA pB, CMidpoint mBC pB pC, CCollinear pC pG mAB, CCollinear pA pG mBC]
         $ addStep "Orthocenter H" [CPerpendicular pA pH pB pC, CPerpendicular pB pH pC pA] s8
  in (sc, (pA, pB, pC), (pO, pG, pH))

-- Simson Line: for any point P on the circumcircle of triangle ABC, the feet D, E, F
-- of the perpendiculars from P to sides BC, CA, AB are collinear!
sceneSimsonLine :: (SceneSpec, (PtVar, PtVar, PtVar), PtVar, CircVar, (PtVar, PtVar, PtVar))
sceneSimsonLine =
  let (pA, s1) = addUnconstrainedPoint "A" (0.1, 0.9, 0.1, 0.7) emptyScene
      (pB, s2) = addUnconstrainedPoint "B" (3.8, 4.9, 0.0, 0.7) s1
      (pC, s3) = addUnconstrainedPoint "C" (1.2, 2.8, 2.7, 3.8) s2
      (cO, s4) = addFreeCircleNamed "Omega" (2.3, 1.5) 2.2 s3
      (pP, s5) = addFreePointNamed "P" (4.4, 2.8) s4
      (pD, s6) = addFreePointNamed "D" (3.1, 2.0) s5
      (pE, s7) = addFreePointNamed "E" (2.0, 2.6) s6
      (pF, s8) = addFreePointNamed "F" (4.3, 0.3) s7
      (ang, s9) = addUnconstrainedScalar "theta" (0.25, 0.85) s8
      sc = addStep "Circumcircle"
             [ COnCircle pA cO, COnCircle pB cO, COnCircle pC cO, CPositiveRadius cO 0.5 ]
         $ addStep "Point P on circumcircle"
             [ COnCircle pP cO, CEqualExpr (ExprDist pP pB) (ExprMul (ExprScalar ang) (ExprRadius cO))
             , CPositiveArea pB pP pC 0.4 ]
         $ addStep "Perpendicular feet D, E, F"
             [ CCollinear pD pB pC, CPerpendicular pP pD pB pC
             , CCollinear pE pC pA, CPerpendicular pP pE pC pA
             , CCollinear pF pA pB, CPerpendicular pP pF pA pB ] s9
  in (sc, (pA, pB, pC), pP, cO, (pD, pE, pF))

-- ============================================================================
-- Wu's Method Algebraic Theorem Prover (Ritt-Wu Characteristic Set)
-- ============================================================================

data ProofResult
  = ProofProved
      { prTriangularSize :: Int
      , prNonDegeneracy  :: [String]
      , prSummary        :: String
      }
  | ProofUnproved
      { prRemainderTerms :: Int
      , prSummary        :: String
      }
  | ProofUnsupported String
  deriving (Show, Eq)

data ProvedConjecture = ProvedConjecture
  { pcConjecture :: Conjecture
  , pcProof      :: ProofResult
  } deriving (Show, Eq)

isProved :: ProofResult -> Bool
isProved (ProofProved {}) = True
isProved _                = False

-- Convert a Double constant to exact Rational-cleared polynomial (d * v - n = 0).
polyLinearConst :: Poly -> Double -> Poly
polyLinearConst p val =
  let r = approxRational val 1.0e-12
      n = numerator r
      d = denominator r
  in polySub (polyScale d p) (polyConst n)

polySqDist :: (Poly, Poly) -> (Poly, Poly) -> Poly
polySqDist (x1, y1) (x2, y2) =
  let dx = polySub x2 x1
      dy = polySub y2 y1
  in polyAdd (polyMul dx dx) (polyMul dy dy)

polyConcyclic :: (Poly, Poly) -> (Poly, Poly) -> (Poly, Poly) -> (Poly, Poly) -> Poly
polyConcyclic (x1, y1) (x2, y2) (x3, y3) (x4, y4) =
  let ax = polySub x2 x1; ay = polySub y2 y1; asq = polyAdd (polyMul ax ax) (polyMul ay ay)
      bx = polySub x3 x1; by = polySub y3 y1; bsq = polyAdd (polyMul bx bx) (polyMul by by)
      cx = polySub x4 x1; cy = polySub y4 y1; csq = polyAdd (polyMul cx cx) (polyMul cy cy)
      t1 = polyMul ax  (polySub (polyMul by csq) (polyMul bsq cy))
      t2 = polyMul ay  (polySub (polyMul bx csq) (polyMul bsq cx))
      t3 = polyMul asq (polySub (polyMul bx cy)  (polyMul by cx))
  in polyAdd (polySub t1 t2) t3

-- Build a variable-to-polynomial map applying WLOG Euclidean gauge (A=(0,0), yB=0)
-- whenever the scene has >= 2 unconstrained points and no fixed-coordinate pins.
sceneVarSetup :: SceneSpec -> (VarId -> Poly, VarId -> Int, VarId -> String)
sceneVarSetup sc =
  let hasFixed = any isFixedCoord (ssConstraints sc)
      uncPts   = [i | UncPoint (PtVar i) _ <- ssUnconstrained sc]
      uncScs   = [i | UncScalar (ScalarVar i) _ <- ssUnconstrained sc]
      zeroVars = case uncPts of
                   (p1 : p2 : _) | not hasFixed -> [p1, p1 + 1, p2 + 1]
                   _                            -> []
      paramVars = concat [[i, i + 1] | i <- uncPts] ++ uncScs
      vPoly i = if i `elem` zeroVars then polyZero else polyVar i
      vRank i = if i `elem` paramVars then 0 else i + 1
      ptNames = concat [[(i, "x_" ++ nm), (i + 1, "y_" ++ nm)] | (nm, PtVar i) <- ssPointNames sc]
      cNames  = concat [[(i, "x_" ++ nm), (i + 1, "y_" ++ nm), (i + 2, "r_" ++ nm)] | (nm, CircVar i) <- ssCircleNames sc]
      allNames = ptNames ++ cNames
      vName i = maybe ("v" ++ show i) id (lookup i allNames)
  in (vPoly, vRank, vName)
  where
    isFixedCoord (CFixPoint {})        = True
    isFixedCoord (CFixCircle {})       = True
    isFixedCoord (CFixCircleCenter {}) = True
    isFixedCoord _                     = False

constraintToPolys :: (VarId -> Poly) -> [Int] -> Constraint -> [Poly]
constraintToPolys vp uncScs con =
  let pt (PtVar i)   = (vp i, vp (i + 1))
      ci (CircVar i) = (vp i, vp (i + 1), vp (i + 2))
  in case con of
    CFixPoint pv (tx, ty)        -> let (x, y) = pt pv in [polyLinearConst x tx, polyLinearConst y ty]
    CFixCircle cv (tx, ty) tr    -> let (cx, cy, r) = ci cv in [polyLinearConst cx tx, polyLinearConst cy ty, polyLinearConst r tr]
    CFixCircleCenter cv (tx, ty) -> let (cx, cy, _) = ci cv in [polyLinearConst cx tx, polyLinearConst cy ty]
    CFixScalar (ScalarVar i) tv  -> [polyLinearConst (vp i) tv]
    CDistEq a b d                -> [polyLinearConst (polySqDist (pt a) (pt b)) (d * d)]
    CEqualDist a b c d           -> [polySub (polySqDist (pt a) (pt b)) (polySqDist (pt c) (pt d))]
    CRatioEq a b c d k           ->
      let r = approxRational (k * k) 1.0e-12
      in [polySub (polyScale (denominator r) (polySqDist (pt a) (pt b)))
                  (polyScale (numerator r)   (polySqDist (pt c) (pt d)))]
    CMidpoint m a b ->
      let (xm, ym) = pt m; (xa, ya) = pt a; (xb, yb) = pt b
      in [polySub (polyScale 2 xm) (polyAdd xa xb), polySub (polyScale 2 ym) (polyAdd ya yb)]
    CCollinear a b c ->
      let (x1, y1) = pt a; (x2, y2) = pt b; (x3, y3) = pt c
      in [polySub (polyMul (polySub x2 x1) (polySub y3 y1)) (polyMul (polySub y2 y1) (polySub x3 x1))]
    CParallel a b c d ->
      let (x1, y1) = pt a; (x2, y2) = pt b; (x3, y3) = pt c; (x4, y4) = pt d
      in [polySub (polyMul (polySub x2 x1) (polySub y4 y3)) (polyMul (polySub y2 y1) (polySub x4 x3))]
    CPerpendicular a b c d ->
      let (x1, y1) = pt a; (x2, y2) = pt b; (x3, y3) = pt c; (x4, y4) = pt d
      in [polyAdd (polyMul (polySub x2 x1) (polySub x4 x3)) (polyMul (polySub y2 y1) (polySub y4 y3))]
    CConcyclic a b c d -> [polyConcyclic (pt a) (pt b) (pt c) (pt d)]
    COnCircle p c ->
      let (cx, cy, r) = ci c
      in [polySub (polySqDist (pt p) (cx, cy)) (polyMul r r)]
    CCongruentTri (a1, b1, c1) (a2, b2, c2) ->
      [ polySub (polySqDist (pt a1) (pt b1)) (polySqDist (pt a2) (pt b2))
      , polySub (polySqDist (pt b1) (pt c1)) (polySqDist (pt b2) (pt c2))
      , polySub (polySqDist (pt c1) (pt a1)) (polySqDist (pt c2) (pt a2)) ]
    CSimilarTri (a1, b1, c1) (a2, b2, c2) ->
      [ polySub (polyMul (polySqDist (pt a1) (pt b1)) (polySqDist (pt b2) (pt c2)))
                (polyMul (polySqDist (pt b1) (pt c1)) (polySqDist (pt a2) (pt b2)))
      , polySub (polyMul (polySqDist (pt b1) (pt c1)) (polySqDist (pt c2) (pt a2)))
                (polyMul (polySqDist (pt c1) (pt a1)) (polySqDist (pt b2) (pt c2))) ]
    CEqualExpr e1 e2 ->
      -- Skip auxiliary equations that merely bind an unconstrained scalar.
      if exprUsesAny uncScs e1 || exprUsesAny uncScs e2 then [] else []
    _ -> []

exprUsesAny :: [Int] -> GeoExpr -> Bool
exprUsesAny ids expr = case expr of
  ExprScalar (ScalarVar i) -> i `elem` ids
  ExprAdd a b              -> exprUsesAny ids a || exprUsesAny ids b
  ExprSub a b              -> exprUsesAny ids a || exprUsesAny ids b
  ExprMul a b              -> exprUsesAny ids a || exprUsesAny ids b
  ExprDiv a b              -> exprUsesAny ids a || exprUsesAny ids b
  _                        -> False

predicateToPolys :: (VarId -> Poly) -> GeoPredicate -> Maybe [Poly]
predicateToPolys vp pr = case pr of
  PredCollinear a b c       -> Just (constraintToPolys vp [] (CCollinear a b c))
  PredConcyclic a b c d     -> Just (constraintToPolys vp [] (CConcyclic a b c d))
  PredParallel a b c d      -> Just (constraintToPolys vp [] (CParallel a b c d))
  PredPerpendicular a b c d -> Just (constraintToPolys vp [] (CPerpendicular a b c d))
  PredEqualDist a b c d     -> Just (constraintToPolys vp [] (CEqualDist a b c d))
  PredMidpoint m a b        -> Just (constraintToPolys vp [] (CMidpoint m a b))
  PredOnCircle p c          -> Just (constraintToPolys vp [] (COnCircle p c))
  _                         -> Nothing

wuTermBudget :: Int
wuTermBudget = 2500

proveWithTri :: (VarId -> Poly) -> (VarId -> String) -> Maybe ([(VarId, Poly)], [Poly]) -> GeoPredicate -> ProofResult
proveWithTri vp vName mTri pr = case mTri of
  Nothing -> ProofUnsupported "Triangulation exceeded polynomial term budget"
  Just (triSet, triInits) -> case predicateToPolys vp pr of
    Nothing -> ProofUnsupported "Predicate is not algebraic (inequality or transcendental)"
    Just goals -> case mapM (wuReduceBounded wuTermBudget triSet) goals of
      Nothing -> ProofUnsupported "Pseudo-reduction exceeded polynomial term budget"
      Just results ->
        let rems    = map fst results
            allZero = all polyIsZero rems
            rawInits = triInits ++ concatMap snd results
            nonDeg  = nub [s ++ " /= 0" | p <- map polyPrimitive rawInits, polyNumTerms p > 0, let s = formatPoly vName p, any (`elem` ['_', 'v']) s]
        in if allZero
             then ProofProved (length triSet) nonDeg
                    ("QED (Wu's method, triangular set size " ++ show (length triSet) ++ ")")
             else
               let remTerms = sum (map polyNumTerms rems)
               in ProofUnproved remTerms ("Nonzero pseudo-remainder (" ++ show remTerms ++ " terms)")

-- Prove a geometric predicate algebraically via Wu's Method (Ritt-Wu triangulation).
provePredicate :: SceneSpec -> GeoPredicate -> ProofResult
provePredicate sc pr =
  let (vp, vRank, vName) = sceneVarSetup sc
      uncScs = [i | UncScalar (ScalarVar i) _ <- ssUnconstrained sc]
      hyps   = concatMap (constraintToPolys vp uncScs) (ssConstraints sc)
      mTri   = wuTriangulate wuTermBudget vRank hyps
  in proveWithTri vp vName mTri pr

conjectureToPredicate :: SceneSpec -> Conjecture -> Maybe GeoPredicate
conjectureToPredicate sc conj =
  let lk nm = lookup nm (ssPointNames sc)
  in case conjKind conj of
    ConjCollinear a b c     -> PredCollinear <$> lk a <*> lk b <*> lk c
    ConjMidpoint m a b      -> PredMidpoint <$> lk m <*> lk a <*> lk b
    ConjConcyclic a b c d   -> PredConcyclic <$> lk a <*> lk b <*> lk c <*> lk d
    ConjParallel a b c d    -> PredParallel <$> lk a <*> lk b <*> lk c <*> lk d
    ConjPerp a b c d        -> PredPerpendicular <$> lk a <*> lk b <*> lk c <*> lk d
    ConjEqualDist a b c d   -> PredEqualDist <$> lk a <*> lk b <*> lk c <*> lk d

proveConjecture :: SceneSpec -> Conjecture -> ProofResult
proveConjecture sc conj =
  case conjectureToPredicate sc conj of
    Nothing -> ProofUnsupported "Named points in conjecture not found in SceneSpec"
    Just pr -> provePredicate sc pr

-- Closed-loop automated discovery + algebraic proof:
-- 1. Numerically discover invariant conjectures across random instances.
-- 2. Triangulate the hypothesis ideal ONCE, then prove each conjecture with Wu's Method.
findAndProveConjectures :: Int -> Int -> SceneSpec -> [ProvedConjecture]
findAndProveConjectures seed numInst sc =
  let conjs = findGeometricConjectures seed numInst sc
      (vp, vRank, vName) = sceneVarSetup sc
      uncScs = [i | UncScalar (ScalarVar i) _ <- ssUnconstrained sc]
      hyps   = concatMap (constraintToPolys vp uncScs) (ssConstraints sc)
      mTri   = wuTriangulate wuTermBudget vRank hyps
      proveOne c = case conjectureToPredicate sc c of
                     Nothing -> ProofUnsupported "Named points in conjecture not found"
                     Just pr -> proveWithTri vp vName mTri pr
  in [ProvedConjecture c (proveOne c) | c <- conjs]
