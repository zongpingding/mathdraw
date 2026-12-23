-- Work 14: (2, 3) Trefoil Torus Knot Swept on a Translucent Reference Torus
-- Demonstrates strictly closed periodic sweep, seam tangent continuity, and 3D occlusion.
import qualified MathDraw.Core as C
import MathDraw.Lab

withAlpha :: Double -> C.Color -> C.Color
withAlpha a (C.Color r g b _) = C.Color r g b a

figure :: Figure
figure = panelScope $ do
  let majorR = 1.40
      minorR = 0.54
      torus = torusSurface majorR minorR (48, 28)
      torusMat = (matteMaterial (withAlpha 0.30 (rgb 0.72 0.80 0.90)))
                   { C.matTransparency = C.PerSheetGroup }
      torusSil = C.SilhouetteSpec (Just (strokeOf (withAlpha 0.45 slateGray) 0.40)) Nothing
      knotMat = glossyMaterial (rgb 0.80 0.24 0.22)
      knotSil = silhouetteOutline 0.55
      cam = cameraFrom (4.8, -4.4, 3.6) (0.0, 0.0, 0.0) 34.0
      vp = C.Viewport 340.0 270.0
  knotCrv <- torusKnotCurve 2 3 majorR minorR 180
  let knotTube = closedSweep (circleProfile 0.13 18) knotCrv
  sc <- scene3d
    [ solid torusMat torusSil torus
    , solid knotMat knotSil knotTube
    , titleOverlay2d 340.0 "(2, 3) Torus Knot on Reference Torus (Closed Sweep)"
    ]
  render3d (C.ViewSpec cam defaultLighting defaultRender Nothing) vp (pure sc)
