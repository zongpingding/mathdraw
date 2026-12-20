module Main (main, renderPreview) where

import MathDraw.Plain
import System.Directory (createDirectoryIfMissing)
import System.Exit (exitFailure)

matRotateFromTo :: Vec3 -> Vec3 -> Mat4
matRotateFromTo a b =
  let ua = vUnit a
      ub = vUnit b
      d  = max (-1.0) (min 1.0 (vDot ua ub))
      cr = vCross ua ub
      cn = vNorm cr
  in if cn < 1.0e-12
       then if d > 0.0
              then matIdentity
              else let ortho = if abs (fst3 ua) < 0.9 then (1.0, 0.0, 0.0) else (0.0, 1.0, 0.0)
                   in matRotateAxis (vCross ua ortho) pi
       else matRotateAxis cr (atan2 cn d)
  where
    fst3 (x, _, _) = x

crimson :: Color
crimson = rgb 0.80 0.10 0.22

evalCurveAtArc :: Double -> Curve3D -> Pt3
evalCurveAtArc frac c =
  case curvePoints c of
    []  -> (0.0, 0.0, 0.0)
    [p] -> p
    pts ->
      let lens = zipWith (\p0 p1 -> vNorm (vSub p1 p0)) pts (tail pts)
          total = sum lens
          target = max 0.0 (min 1.0 frac) * total
          walk _ [p] _ = p
          walk acc (p0 : p1 : rest) (l : ls)
            | acc + l >= target || null rest =
                let u = if l < 1.0e-12 then 0.0 else max 0.0 (min 1.0 ((target - acc) / l))
                in vLerp u p0 p1
            | otherwise = walk (acc + l) (p1 : rest) ls
          walk _ (p : _) [] = p
          walk _ [] _ = (0.0, 0.0, 0.0)
      in walk 0.0 pts lens

mkTextLabel3d :: Pt3 -> String -> Double -> Color -> Draw Scene3D
mkTextLabel3d anchor txt heightPt col = do
  a <- assetText (defaultTextSpec { textSizePt = heightPt }) col txt
  let (aw, ah) = assetSizePt a
      w = heightPt * aw / max 1.0e-6 ah
  pure (labelNode (Label3D anchor (0.0, 0.0) a w heightPt (Just col)))

mkTexLabel3d :: Pt3 -> String -> Double -> Color -> Draw Scene3D
mkTexLabel3d anchor tex heightPt col = do
  a <- assetFormula FormulaLaTeX tex
  let (aw, ah) = assetSizePt a
      w = heightPt * aw / max 1.0e-6 ah
  pure (labelNode (Label3D anchor (0.0, 0.0) a w heightPt (Just col)))

-- 1x1 tilted spatial plane patch (triggers automatic Rust planar fast-path).
tiltedPlane :: Dual -> Dual -> (Dual, Dual, Dual)
tiltedPlane u v =
  ( u * constD 0.92 - v * constD 0.28
  , u * constD 0.25 + v * constD 0.82
  , constD 0.35 + u * constD 0.22 + v * constD 0.48
  )

-- Reference ground plane z = -1.22 to anchor vertical drop lines from P1 and P2.
groundPlane :: Dual -> Dual -> (Dual, Dual, Dual)
groundPlane u v = (u, v, constD (-1.22))

-- Smooth 3D curve cleanly piercing the rotated ellipsoid on both sides.
piercingCurve :: Dual -> (Dual, Dual, Dual)
piercingCurve t =
  ( constD 2.15 * t
  , constD 0.42 * sin (constD 1.6 * t)
  , constD 0.28 * cos (constD 1.3 * t) + constD 0.22 * t
  )

buildDemo :: Draw ()
buildDemo = do
  let vp = Viewport 220.0 195.0
      hidSil = strokeDashed (withAlpha 0.62 (rgb 0.20 0.28 0.38)) 0.55 2.5 2.0
      visSil = strokeSolid (rgb 0.14 0.19 0.26) 0.90
      bothSil = silBoth visSil hidSil

  -- Panel 1: High-res smooth translucent rotated ellipsoid + curve-surface intersection drop lines
  sph0   <- meshSphere (defaultSphere { sphRadius = 1.0, sphUSegs = 72, sphVSegs = 48 })
  ellip0 <- meshTransform (matScaleXYZ (1.32, 0.92, 0.82)) sph0
  ellip1 <- meshTransform (matRotateAxis (1.0, 1.0, 0.0) (pi / 5.5)) ellip0
  ellip  <- meshTransform (matRotateFromTo (0.0, 0.0, 1.0) (0.20, 0.12, 0.97)) ellip1

  gPlane <- sampleSurface groundPlane (-1.62, 1.62) (-1.18, 1.18) (1, 1) (False, False)

  let ray = sampleCurve piercingCurve (-1.38, 1.15) 140
  hits <- intersectCurveSurface ray ellip

  let dropLines = mconcat
        [ seg3d
            (strokeDashed (rgb 0.08 0.48 0.38) 1.05 2.6 1.8)
            (Just (strokeDashed (withAlpha 0.45 (rgb 0.08 0.48 0.38)) 0.85 2.6 1.8))
            (hx, hy, hz)
            (hx, hy, -1.22)
        | (hx, hy, hz) <- hits
        ]
      footSpan = case hits of
        ((x1, y1, _) : (x2, y2, _) : _) ->
          seg3d
            (strokeSolid (withAlpha 0.85 (rgb 0.12 0.44 0.36)) 0.95)
            Nothing
            (x1, y1, -1.22)
            (x2, y2, -1.22)
        _ -> mempty
      arcPt = evalCurveAtArc 0.92 ray

  hitLabels <- sequence
    [ mkTextLabel3d (hx + 0.06, hy, hz + 0.12) ("P" ++ show idx) 9.5 (rgb 0.78 0.12 0.14)
    | (idx, (hx, hy, hz)) <- zip ([1 :: Int ..]) hits
    ]
  footLabels <- sequence
    [ mkTextLabel3d
        (if idx == 1 then (hx - 0.24, hy + 0.12, -1.20) else (hx + 0.28, hy - 0.22, -1.24))
        ("P" ++ show idx ++ "'")
        8.5
        (rgb 0.08 0.44 0.35)
    | (idx, (hx, hy, _)) <- zip ([1 :: Int ..]) hits
    ]
  lblArc <- mkTextLabel3d (let (mx, my, mz) = arcPt in (mx, my, mz - 0.22)) "s = 0.92" 8.5 (rgb 0.10 0.28 0.62)
  lblTex <- mkTexLabel3d (-0.20, 0.0, 1.08) "$\\mathcal{S}$" 13.0 (rgb 0.10 0.14 0.22)

  let glassMat = defaultMaterial { matCreaseAngleDeg = 30.0 }
        |> withBaseColor (withAlpha 0.48 (rgb 0.64 0.78 0.93))
        |> withSpecular 0.28
        |> withShading Gouraud
      groundMat = glassMat
        |> withBaseColor (withAlpha 0.88 (rgb 0.93 0.95 0.97))
        |> withSpecular 0.0
        |> withShading Faceted
      groundSil = silSolid (strokeSolid (withAlpha 0.80 (rgb 0.56 0.62 0.70)) 0.65)
      rayNode = curveNode
        ray
        (strokeSolid (withAlpha 0.96 crimson) 1.45)
        (Just (strokeDashed (withAlpha 0.68 crimson) 1.05 2.8 2.0))
      leftScene = mconcat
        [ meshNode gPlane groundMat groundSil
        , meshNode ellip  glassMat  bothSil
        , rayNode
        , dropLines
        , footSpan
        , mconcat hitLabels
        , mconcat footLabels
        , lblArc
        , lblTex
        ]
      leftView = defaultView
        |> withCamera (CameraSpec (5.1, 4.7, 2.45) (0.0, 0.0, -0.16) 34.0 Nothing Nothing Nothing)
        |> withLighting (LightingSpec (1.3, 1.2, 2.2) 0.36 0.64)
  pLeft <- renderScene leftView vp leftScene

  -- Panel 2: 1x1 planar paramSurface (planar fast-path) + compound-hole text & TeX wrapping
  planePatch <- sampleSurface tiltedPlane (-1.45, 1.45) (-1.0, 1.0) (1, 1) (False, False)
  plainTxt <- assetText (defaultTextSpec { textSizePt = 14.0 }) (rgb 0.10 0.18 0.34) "MATHDRAW OA0"
  texEq    <- assetFormula FormulaLaTeX "$\\iint K\\,dA = 2\\pi\\chi$"
  svgBadge <- assetImport AssetAuto "assets/p35_samples/badge_multicolor.svg"

  let wrapSpec = defaultWrap { wrapSubdivMax = 0.05 }
  wrappedTxt <- wrapOnto
    planePatch
    (UVRect (-1.28) 1.28 0.35 0.82)
    wrapSpec
    (defaultWrapStyle { wrapTint = Just (rgb 0.10 0.18 0.34) })
    (WrapAsset plainTxt)

  wrappedTex <- wrapOnto
    planePatch
    (UVRect (-1.20) 1.20 (-0.30) 0.22)
    wrapSpec
    (defaultWrapStyle { wrapTint = Just (rgb 0.72 0.14 0.18) })
    (WrapAsset texEq)

  wrappedLogo <- wrapOnto
    planePatch
    (UVRect (-0.55) 0.55 (-0.90) (-0.38))
    wrapSpec
    defaultWrapStyle
    (WrapAsset svgBadge)

  lblPlanar <- mkTextLabel3d (0.0, 0.0, 1.25) "Planar 1x1 Fast-Path" 9.0 (rgb 0.14 0.20 0.28)
  let planeMat = glassMat
        |> withBaseColor (withAlpha 0.92 (rgb 0.94 0.95 0.97))
        |> withSpecular 0.20
        |> withShading Faceted
      rightScene = mconcat
        [ meshNode planePatch planeMat bothSil
        , wrappedNode wrappedTxt
        , wrappedNode wrappedTex
        , wrappedNode wrappedLogo
        , lblPlanar
        ]
      rightView = defaultView
        |> withCamera (CameraSpec (3.6, -3.4, 2.7) (0.0, 0.0, 0.30) 34.0 Nothing Nothing Nothing)
        |> withLighting (LightingSpec (1.1, 1.2, 2.4) 0.45 0.55)
  pRight <- renderScene rightView vp rightScene

  let page = hcatSep 12.0 [pLeft, pRight]
  pdf "review/phase35_primitives_demo.pdf" page
  shipoutSvg "review/phase35_primitives_demo.svg" page

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  res <- runMathDrawDefault buildDemo
  case res of
    Right () -> putStrLn "Rendered review/phase35_primitives_demo.pdf and .svg"
    Left err -> do
      putStrLn ("Phase35PrimitivesDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
