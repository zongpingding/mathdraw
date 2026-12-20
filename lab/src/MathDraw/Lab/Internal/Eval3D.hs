-- Single internal adapter for Core 3D geometry calls used by Lab and Experiment A.
module MathDraw.Lab.Internal.Eval3D
  ( evalSplit
  , evalBool
  , evalCylinder
  , evalSphere
  , evalSweep
  , evalTransform
  , evalWrapOnto
  ) where

import qualified MathDraw.Core as C

evalSplit :: C.SplitSpec -> C.Cutter -> C.Mesh3D -> C.Draw C.SplitResult
evalSplit = C.meshSplit

evalBool :: C.BoolSpec -> C.BoolOp -> C.Mesh3D -> C.Mesh3D -> C.Draw C.Mesh3D
evalBool = C.meshBool

evalCylinder :: C.CylinderSpec -> C.Draw C.Mesh3D
evalCylinder = C.meshCylinder

evalSphere :: C.SphereSpec -> C.Draw C.Mesh3D
evalSphere = C.meshSphere

evalSweep :: C.SweepSpec -> C.Profile2D -> C.Curve3D -> C.Draw C.Mesh3D
evalSweep = C.meshSweep

evalTransform :: C.Mat4 -> C.Mesh3D -> C.Draw C.Mesh3D
evalTransform = C.meshTransform

evalWrapOnto :: C.Mesh3D -> C.UVRect -> C.WrapSpec -> C.WrapStyle -> C.WrapSource -> C.Draw C.Wrapped3D
evalWrapOnto = C.wrapOnto
