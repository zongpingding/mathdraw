-- Deterministic animation timelines, composable rigid Motion, and PreparedScene rigs.
-- Note: Core NodeUpdate supports absolute rigid Mat4 poses and whole-material replacement;
-- scaling, topology changes, dynamic curves, and visibility require a scene rebuild.
module MathDraw.Lab.Animation
  ( Easing (..)
  , Timeline (..)
  , defaultTimeline
  , applyEasing
  , frameProgress
  , frameTime
  , Motion (..)
  , stillMotion
  , translateMotion
  , spinMotion
  , NamedSolid (..)
  , PreparedRig (..)
  , FrameUpdate (..)
  , prepareRig
  , resolveUpdates
  , renderRigFrame
  , measureRigFrame
  , renderTriptych
  , shipoutRigMdva
  ) where

import Data.List (nub)
import GHC.Stack (HasCallStack)
import qualified MathDraw.Core as C
import MathDraw.Lab.Base
import MathDraw.Lab.Geometry
import MathDraw.Lab.Internal.Diagnostic
import MathDraw.Lab.Internal.Mat4 (isFiniteMat4)
import MathDraw.Lab.Layout (hstack)

data Easing
  = EaseLinear
  | EaseInOutSine
  | EaseInOutCubic
  deriving (Show, Eq)

data Timeline = Timeline
  { tlFrames     :: Int
  , tlDuration   :: Double
  , tlIncludeEnd :: Bool
  , tlLoop       :: Bool
  , tlEasing     :: Easing
  } deriving (Show, Eq)

defaultTimeline :: Int -> Double -> Timeline
defaultTimeline n dur = Timeline
  { tlFrames     = max 1 n
  , tlDuration   = dur
  , tlIncludeEnd = True
  , tlLoop       = False
  , tlEasing     = EaseLinear
  }

applyEasing :: Easing -> Double -> Double
applyEasing EaseLinear u = u
applyEasing EaseInOutSine u = 0.5 * (1.0 - cos (pi * u))
applyEasing EaseInOutCubic u =
  if u < 0.5
    then 4.0 * u * u * u
    else 1.0 - ((-2.0 * u + 2.0) ^ (3 :: Int)) / 2.0

-- Normalized progress u in [0, 1] for integer frame index k.
frameProgress :: Timeline -> Int -> Double
frameProgress tl k
  | tlFrames tl <= 1 = 0.0
  | tlLoop tl || not (tlIncludeEnd tl) =
      fromIntegral k / fromIntegral (tlFrames tl)
  | otherwise =
      fromIntegral k / fromIntegral (tlFrames tl - 1)

-- Physical time t for integer frame index k after easing.
frameTime :: Timeline -> Int -> Double
frameTime tl k =
  let u = max 0.0 (min 1.0 (frameProgress tl k))
  in applyEasing (tlEasing tl) u * tlDuration tl

-- Composable absolute rigid motion function (left-to-right transform order: a t <> b t).
newtype Motion = Motion { runMotion :: Double -> Transform3D }

instance Semigroup Motion where
  Motion a <> Motion b = Motion (\t -> a t <> b t)

instance Monoid Motion where
  mempty = stillMotion
  mappend = (<>)

stillMotion :: Motion
stillMotion = Motion (const identity3d)

translateMotion :: (Double -> C.Vec3) -> Motion
translateMotion posFn = Motion (translate3d . posFn)

spinMotion :: Axis -> (Double -> Double) -> Motion
spinMotion ax angFn = Motion (rotate3d ax . angFn)

data NamedSolid = NamedSolid
  { nsName       :: String
  , nsShape      :: Shape3D
  , nsMaterial   :: C.MaterialSpec
  , nsSilhouette :: C.SilhouetteSpec
  }

data PreparedRig = PreparedRig
  { rigPrepared :: C.PreparedScene
  , rigNodeMap  :: [(String, C.MeshNodeId)]
  } deriving (Show, Eq)

data FrameUpdate = FrameUpdate
  { fuName      :: String
  , fuTransform :: Maybe Transform3D
  , fuMaterial  :: Maybe C.MaterialSpec
  }

-- Prepare a named rigid assembly once inside a child scope, transferring PreparedScene to parent.
prepareRig :: HasCallStack => [NamedSolid] -> [Item3D] -> C.Draw PreparedRig
prepareRig solids staticItems = do
  let names = map nsName solids
  if length (nub names) /= length names
    then failDiag (LabDiagnostic "LAB_DUPLICATE_NODE_NAME" "prepareRig.solids"
           "Duplicate node name in prepareRig"
           "give every NamedSolid a unique name"
           (captureOrigin "prepareRig"))
    else do
      prep <- C.withScope (C.TransferToParent (\p -> [C.preparedResource p])) $ do
        let solidItems = [solid (nsMaterial s) (nsSilhouette s) (nsShape s) | s <- solids]
        sc <- scene3d (solidItems ++ staticItems)
        C.prepareScene sc
      let ids = C.preparedMeshNodes prep
      if length ids < length names
        then failDiag (LabDiagnostic "LAB_NODE_COUNT_MISMATCH" "prepareRig"
               "Core returned fewer prepared mesh nodes than named solids"
               "ensure each NamedSolid builds a valid mesh"
               (captureOrigin "prepareRig"))
        else pure (PreparedRig prep (zip names ids))

-- Validate and translate named updates into Core NodeUpdate records.
resolveUpdates :: HasCallStack => PreparedRig -> [FrameUpdate] -> C.Draw [C.NodeUpdate]
resolveUpdates rig ups = do
  let names = map fuName ups
  if length (nub names) /= length names
    then failDiag (LabDiagnostic "LAB_DUPLICATE_NODE_UPDATE" "resolveUpdates"
           "Multiple FrameUpdate entries target the same node in one frame"
           "emit at most one FrameUpdate per node per frame"
           (captureOrigin "resolveUpdates"))
    else mapM (resolveOne rig) ups

resolveOne :: HasCallStack => PreparedRig -> FrameUpdate -> C.Draw C.NodeUpdate
resolveOne rig fu =
  case lookup (fuName fu) (rigNodeMap rig) of
    Nothing ->
      failDiag (LabDiagnostic "LAB_UNKNOWN_NODE_NAME" "resolveUpdates"
        ("Unknown prepared node name: " ++ fuName fu)
        "check node names passed to prepareRig"
        (captureOrigin "resolveUpdates"))
    Just nid ->
      case fuTransform fu of
        Just tf | not (isFiniteMat4 (transformMatrix tf)) ->
          failDiag (LabDiagnostic "LAB_INVALID_TRANSFORM" "resolveUpdates"
            ("Non-finite transform matrix for node: " ++ fuName fu)
            "ensure all pose coordinates and angles are finite"
            (captureOrigin "resolveUpdates"))
        mTf ->
          pure (C.NodeUpdate nid (fmap transformMatrix mTf) (fuMaterial fu))

renderRigFrame
  :: HasCallStack
  => PreparedRig
  -> C.ViewSpec
  -> C.Viewport
  -> [FrameUpdate]
  -> Figure
renderRigFrame rig view vp ups = panelScope $ do
  coreUps <- resolveUpdates rig ups
  C.renderPreparedFrame (rigPrepared rig) view vp coreUps

measureRigFrame
  :: HasCallStack
  => PreparedRig
  -> C.CameraSpec
  -> C.Viewport
  -> [FrameUpdate]
  -> C.Draw (Maybe C.SceneMeasure)
measureRigFrame rig cam vp ups = do
  coreUps <- resolveUpdates rig ups
  C.measurePreparedFrame (rigPrepared rig) cam vp coreUps

-- Render first, middle, and last frames from one PreparedRig into a horizontal triptych.
renderTriptych
  :: HasCallStack
  => PreparedRig
  -> Timeline
  -> (Double -> C.ViewSpec)
  -> C.Viewport
  -> (Double -> [FrameUpdate])
  -> Figure
renderTriptych rig tl viewAt vp updatesAt = panelScope $ do
  let n = max 1 (tlFrames tl)
      idxs = [0, n `div` 2, n - 1]
      renderAt k =
        let t = frameTime tl k
        in renderRigFrame rig (viewAt t) vp (updatesAt t)
  boxes <- mapM renderAt idxs
  pure (hstack boxes)

-- Stream every frame of a PreparedRig timeline directly to an MDVA v1.1 file.
shipoutRigMdva
  :: HasCallStack
  => FilePath
  -> C.MdvaSpec
  -> PreparedRig
  -> Timeline
  -> (Double -> C.ViewSpec)
  -> C.Viewport
  -> (Double -> [FrameUpdate])
  -> C.Draw C.AnimReport
shipoutRigMdva outPath spec rig tl viewAt vp updatesAt =
  C.shipoutMdva outPath spec (max 1 (tlFrames tl)) $ \k ->
    let t = frameTime tl k
    in renderRigFrame rig (viewAt t) vp (updatesAt t)
