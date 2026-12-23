-- Work 04: Swept 3D helix around a plane-split capped cylinder.
-- Evaluates meshSweep, meshCylinder, and meshSplit ONCE, sharing all handles across two views.
module HelixSection3D
  ( figure
  , explodedOnly
  ) where

import qualified MathDraw.Core as C
import MathDraw.Lab

helixCurve :: C.Curve3D
helixCurve =
  let f t = (cos t, sin t, 0.35 * t)
      df t = (-sin t, cos t, 0.35)
  in curve3dWithTangents f df (0.0, 4.0 * pi) 160

helixPipe :: Shape3D
helixPipe = sweep (circleProfile 0.15 20) helixCurve

hostCylinder :: Shape3D
hostCylinder = cylinder 0.8 (0.0, 4.0)

panelView :: C.ViewSpec
panelView = defaultView (6.2, -7.8, 4.4) (0.0, 0.0, 2.0)

panelVp :: C.Viewport
panelVp = C.Viewport 240.0 260.0

pipeMat :: C.MaterialSpec
pipeMat = glossyMaterial steelBlue

lowerMat :: C.MaterialSpec
lowerMat = matteMaterial (rgb 0.72 0.76 0.82)

upperMat :: C.MaterialSpec
upperMat = matteMaterial (rgb 0.84 0.72 0.56)

outline :: C.SilhouetteSpec
outline = silhouetteOutline 0.55

buildView :: String -> Double -> Shape3D -> Shape3D -> Shape3D -> Figure
buildView title liftZ pipe lower upper =
  scene3d
    [ solid pipeMat outline pipe
    , solid lowerMat outline lower
    , solidAt (translate3d (0.0, 0.0, liftZ)) upperMat outline upper
    , titleOverlay2d 240.0 title
    ]
    |> render3d panelView panelVp

figure :: Figure
figure =
  withShape helixPipe $ \pipe ->
    withSplit defaultSplitSpec (planeCutter (planeZ 1.5)) hostCylinder $ \lower upper ->
      hstackSepM 12.0
        [ buildView "In-Place (z = 1.5 cut)" 0.0 pipe lower upper
        , buildView "Separated (upper +0.5 z)" 0.5 pipe lower upper
        ]

explodedOnly :: Figure
explodedOnly =
  withShape helixPipe $ \pipe ->
    withSplit defaultSplitSpec (planeCutter (planeZ 1.5)) hostCylinder $ \lower upper ->
      buildView "Helix & Split Cylinder" 0.5 pipe lower upper
