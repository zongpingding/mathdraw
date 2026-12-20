module Main (main) where

import Control.Monad (void)
import Data.Maybe (fromMaybe)
import MathDraw.Core
import System.Directory (createDirectoryIfMissing)
import System.Environment (lookupEnv)
import System.Exit (die)

idMat4 :: Mat4
idMat4 =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , 0.0, 0.0, 0.0, 1.0
  ]

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

cobalt :: Color
cobalt = rgb 0.16 0.36 0.72

coral :: Color
coral = rgb 0.88 0.34 0.28

mkFormulaLabel3d :: FormulaBackend -> Pt3 -> String -> Double -> Color -> Draw Scene3D
mkFormulaLabel3d backend anchor src heightPt col = do
  a <- assetFormula backend src
  let (aw, ah) = assetSizePt a
      w = heightPt * aw / max 1.0e-6 ah
  pure (mempty { sceneLabels = [Label3D anchor (0.0, 0.0) a w heightPt (Just col)] })

panel :: Color -> Asset2D -> Scene3D -> Draw Box2D
panel col formula titleScene = do
  host <- meshCylinder (CylinderSpec (0.0, 0.0, 0.0) 1.0 (-1.25) 0.75 96 10 True)
  let (fw, fh) = assetSizePt formula
      halfHeight = min 0.8 (fh / max 1.0e-6 fw)
      rect = UVRect (-pi / 2.0 - 1.0) (-pi / 2.0 + 1.0) (-0.25 - halfHeight) (-0.25 + halfHeight)
      mat = MaterialSpec
        { matBaseColor      = col
        , matBackColor      = Nothing
        , matSpecular       = 0.20
        , matShininess      = 24.0
        , matCreaseAngleDeg = 30.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      surface = mempty { sceneMeshes = [MeshNode host idMat4 mat (SilhouetteSpec Nothing Nothing)] }
      wrapStyle = WrapStyle 1.0 (Just (rgb 1.0 1.0 1.0)) HideBack
  ink <- wrapOnto host rect (WrapSpec 0.018 0.04) wrapStyle (WrapAsset formula)
  let scene = surface <> mempty { sceneWrapped = [ink] } <> titleScene
      cam = CameraSpec (0.0, -7.0, 0.55) (0.0, 0.0, 0.0) 35.0 (Just 1.95) Nothing Nothing
      lit = LightingSpec (1.0, 1.0, 2.0) 0.35 0.65
      ren = RenderSpec HiddenLine OpaqueOnly Nothing Nothing
  renderScene (ViewSpec cam lit ren Nothing) (Viewport 205.0 240.0) scene

example :: Draw ()
example = do
  let anchor = (-0.35, 0.0, 1.28)
      latexSrc = "$\\frac{\\alpha^2+\\beta^2}{1+\\sqrt{x}}$"
      typstSrc = "$frac(alpha^2 + beta^2, 1 + sqrt(x))$"
  leftTitle  <- mkFormulaLabel3d FormulaLaTeX anchor "LaTeX" 14.0 cobalt
  rightTitle <- mkFormulaLabel3d FormulaTypst anchor "Typst" 14.0 coral
  leftAsset  <- assetFormula FormulaLaTeX latexSrc
  rightAsset <- assetFormula FormulaTypst typstSrc
  left  <- panel cobalt leftAsset leftTitle
  right <- panel coral rightAsset rightTitle
  let page = hcat [left, right]
  void (shipoutPdf "review/formula_backends.pdf" (PdfSpec PdfOutlines Nothing) page)
  shipoutSvg "review/formula_backends.svg" page

main :: IO ()
main = do
  createDirectoryIfMissing True "review"
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  runMathDraw sock example >>= either (die . show) pure
