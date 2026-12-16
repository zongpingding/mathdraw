module Main (main) where

import MathDraw.Plain
import System.Directory (createDirectoryIfMissing)
import System.Exit (die)

cobalt :: Color
cobalt = rgb 0.16 0.36 0.72

coral :: Color
coral = rgb 0.88 0.34 0.28

mkFormulaLabel3d :: FormulaBackend -> Pt3 -> String -> Double -> Color -> Draw Scene3D
mkFormulaLabel3d backend anchor src heightPt col = do
  a <- assetFormula backend src
  let (aw, ah) = assetSizePt a
      w = heightPt * aw / max 1.0e-6 ah
  pure (labelNode (Label3D anchor (0.0, 0.0) a w heightPt (Just col)))

panel :: Color -> Asset2D -> Scene3D -> Draw Box2D
panel col formula titleScene = do
  host <- meshCylinder (defaultCylinder { cylZMin = -1.25, cylZMax = 0.75, cylUSegs = 96, cylVSegs = 10 })
  let (fw, fh) = assetSizePt formula
      halfHeight = min 0.8 (fh / max 1.0e-6 fw)
      rect = UVRect (-pi / 2.0 - 1.0) (-pi / 2.0 + 1.0) (-0.25 - halfHeight) (-0.25 + halfHeight)
      mat = defaultMaterial { matCreaseAngleDeg = 30.0 }
        |> withBaseColor col
        |> withSpecular 0.20
        |> withShading Gouraud
      surface = meshNode host mat noSilhouette
      wrapStyle = defaultWrapStyle { wrapTint = Just white }
  decal <- wrapOnto host rect (defaultWrap { wrapLift = 0.018 }) wrapStyle (WrapAsset formula)
  let scene = surface <> wrappedNode decal <> titleScene
      cam = CameraSpec (0.0, -7.0, 0.55) (0.0, 0.0, 0.0) 35.0 Nothing Nothing Nothing |> withOrtho 1.95
      lit = LightingSpec (1.0, 1.0, 2.0) 0.35 0.65
      view = defaultView |> withCamera cam |> withLighting lit
  renderScene view (Viewport 205.0 240.0) scene

example :: Draw ()
example = do
  let anchor = (-0.35, 0.0, 1.28)
      latexSrc = "\\frac{\\alpha^2+\\beta^2}{1+\\sqrt{x}}"
      typstSrc = "frac(alpha^2 + beta^2, 1 + sqrt(x))"
  leftTitle  <- mkFormulaLabel3d FormulaLaTeX anchor "\\mathrm{LaTeX}" 14.0 cobalt
  rightTitle <- mkFormulaLabel3d FormulaTypst anchor "upright(\"Typst\")" 14.0 coral
  leftAsset  <- assetFormula FormulaLaTeX latexSrc
  rightAsset <- assetFormula FormulaTypst typstSrc
  left  <- panel cobalt leftAsset leftTitle
  right <- panel coral rightAsset rightTitle
  let page = hcat [left, right]
  shipoutPdf "review/formula_backends.pdf" Nothing page
  shipoutSvg "review/formula_backends.svg" page

main :: IO ()
main = do
  createDirectoryIfMissing True "review"
  runMathDrawDefault example >>= either (die . show) pure
