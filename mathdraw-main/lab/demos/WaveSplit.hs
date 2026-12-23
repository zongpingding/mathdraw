-- Work 13: Sphere Split by Non-Zero-Level Implicit Wave Surface
-- Demonstrates Core.ImplicitCutter (half-space split at level = 0.18) with shared withSplit.
import qualified MathDraw.Core as C
import MathDraw.Lab

withAlpha :: Double -> C.Color -> C.Color
withAlpha a (C.Color r g b _) = C.Color r g b a

figure :: Figure
figure =
  let ball = sphere 1.45
      level = 0.18
      wave = implicitCutter "z - 0.32*sin(2.1*x)*cos(2.1*y)" level (Just 0.14)
      spec = C.SplitSpec C.SolverManifold 32.0
      lowMat = (glossyMaterial (withAlpha 0.94 (rgb 0.18 0.44 0.74))) { C.matTransparency = C.PerSheetGroup }
      highMat = (glossyMaterial (withAlpha 0.92 (rgb 0.90 0.54 0.20))) { C.matTransparency = C.PerSheetGroup }
      lowSil = C.SilhouetteSpec
        (Just (strokeOf (rgb 0.08 0.18 0.34) 0.45))
        (Just (dashedStroke (rgb 0.92 0.82 0.34) 0.32 [1.8, 1.3]))
      highSil = C.SilhouetteSpec (Just (strokeOf (rgb 0.44 0.20 0.06) 0.45)) Nothing
      cam = cameraFrom (5.6, -5.0, 3.6) (0.35, 0.0, 0.26) 34.0
      vp = C.Viewport 400.0 270.0
  in withSplit spec wave ball $ \negHalf posHalf -> do
       sc <- scene3d
         [ solid lowMat lowSil negHalf
         , solidAt (translate3d (0.0, 0.0, 0.56)) highMat highSil posHalf
         , label3d (1.78, 0.0, -0.55) (10.0, 0.0) (rgb 0.12 0.32 0.58) "$f(x,y,z) \\le 0.18$"
         , label3d (1.78, 0.0, 1.15)  (10.0, 0.0) (rgb 0.62 0.30 0.08) "$f(x,y,z) \\ge 0.18$"
         , titleOverlay2d 400.0 "Implicit Wave Split: z - 0.32 sin(2.1x) cos(2.1y) = 0.18"
         ]
       render3d (C.ViewSpec cam defaultLighting defaultRender Nothing) vp (pure sc)
