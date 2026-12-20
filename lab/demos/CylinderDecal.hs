-- Work 06: LaTeX formula wrapped onto a complete cylinder vs a split & lifted upper half.
-- Verifies assetFormula FormulaLaTeX + WrapAsset + wrapOnto and explicit transform tracking.
module CylinderDecal
  ( figure
  , intactOnly
  ) where

import qualified MathDraw.Core as C
import MathDraw.Lab

cylRadius :: Double
cylRadius = 1.05

cylRange :: (Double, Double)
cylRange = (-1.55, 1.55)

hostCyl :: Shape3D
hostCyl = cylinder cylRadius cylRange

-- Camera at azimuth atan2(-6.8, 5.8) ~= -0.86 rad; pulled back for clean top/bottom margins.
panelView :: C.ViewSpec
panelView = defaultView (5.8, -6.8, 2.5) (0.0, 0.0, 0.15)

panelVp :: C.Viewport
panelVp = C.Viewport 245.0 270.0

cylMat :: C.MaterialSpec
cylMat = matteMaterial (rgb 0.78 0.84 0.90)

upperMat :: C.MaterialSpec
upperMat = matteMaterial (rgb 0.86 0.80 0.70)

outline :: C.SilhouetteSpec
outline = silhouetteOutline 0.55

formulaTex :: String
formulaTex = "$x^2 + y^2 = r^2$"

decalStyle :: C.WrapStyle
decalStyle = C.WrapStyle 1.0 (Just crimsonRed) (C.FadeBack 0.25)

decalSpec :: C.WrapSpec
decalSpec = C.WrapSpec 0.016 0.045

-- Panel 1: Formula wrapped onto the intact cylinder, centered on camera azimuth (-0.86 rad).
intactOnly :: Figure
intactOnly =
  let rect = C.UVRect (-1.66) (-0.06) (-0.28) 0.28
      decal = wrapFormulaWith formulaTex rect decalSpec decalStyle hostCyl
  in scene3d
       [ solid cylMat outline hostCyl
       , decal3d decal
       , titleOverlay2d 245.0 "Intact Host Cylinder"
       ]
       |> render3d panelView panelVp

-- Panel 2: Split at z = 0; bake upper-half translation with transformShape (meshTransform)
-- before wrapOnto so the wrapped decal moves cleanly with the lifted upper half.
splitMovedPanel :: Figure
splitMovedPanel =
  withSplit defaultSplitSpec (planeCutter (planeZ 0.0)) hostCyl $ \lower upper ->
    let movedUpper = transformShape (translate3d (0.0, 0.0, 0.50)) upper
        upperRect = C.UVRect (-1.66) (-0.06) 0.45 1.01
        movedDecal = wrapFormulaWith formulaTex upperRect decalSpec decalStyle movedUpper
    in scene3d
         [ solid cylMat outline lower
         , solid upperMat outline movedUpper
         , decal3d movedDecal
         , titleOverlay2d 245.0 "Split + Lifted Upper (+0.50 z)"
         ]
         |> render3d panelView panelVp

figure :: Figure
figure = hstackSepM 12.0 [intactOnly, splitMovedPanel]
