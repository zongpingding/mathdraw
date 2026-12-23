module Main (main, renderPreview) where

import Control.Monad (void)
import Data.Maybe (fromMaybe)
import MathDraw.Core
import MathDraw.Core.Dual (Dual, constD, evalSurfaceWithNormal, evalWithDeriv)
import System.Directory (createDirectoryIfMissing)
import System.Environment (lookupEnv)
import System.Exit (exitFailure)

idMat4 :: Mat4
idMat4 =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , 0.0, 0.0, 0.0, 1.0
  ]

matScale :: (Double, Double, Double) -> Mat4
matScale (sx, sy, sz) =
  [ sx,  0.0, 0.0, 0.0
  , 0.0, sy,  0.0, 0.0
  , 0.0, 0.0, sz,  0.0
  , 0.0, 0.0, 0.0, 1.0
  ]

vecNorm :: Vec3 -> Double
vecNorm (x, y, z) = sqrt (x * x + y * y + z * z)

vecNormalize :: Vec3 -> Vec3
vecNormalize v@(x, y, z) =
  let n = vecNorm v
  in if n < 1.0e-12 then (0.0, 0.0, 1.0) else (x / n, y / n, z / n)

vecDot :: Vec3 -> Vec3 -> Double
vecDot (ax, ay, az) (bx, by, bz) = ax * bx + ay * by + az * bz

vecCross :: Vec3 -> Vec3 -> Vec3
vecCross (ax, ay, az) (bx, by, bz) =
  (ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx)

matRotateAxis :: Vec3 -> Double -> Mat4
matRotateAxis axis theta =
  let (ux, uy, uz) = vecNormalize axis
      c = cos theta
      s = sin theta
      t = 1.0 - c
      r00 = c + ux * ux * t
      r10 = uy * ux * t + uz * s
      r20 = uz * ux * t - uy * s
      r01 = ux * uy * t - uz * s
      r11 = c + uy * uy * t
      r21 = uz * uy * t + ux * s
      r02 = ux * uz * t + uy * s
      r12 = uy * uz * t - ux * s
      r22 = c + uz * uz * t
  in [ r00, r10, r20, 0.0
     , r01, r11, r21, 0.0
     , r02, r12, r22, 0.0
     , 0.0, 0.0, 0.0, 1.0
     ]

matRotateFromTo :: Vec3 -> Vec3 -> Mat4
matRotateFromTo a b =
  let ua = vecNormalize a
      ub = vecNormalize b
      d  = max (-1.0) (min 1.0 (vecDot ua ub))
      cr = vecCross ua ub
      cn = vecNorm cr
  in if cn < 1.0e-12
       then if d > 0.0
              then idMat4
              else let ortho = if abs (fst3 ua) < 0.9 then (1.0, 0.0, 0.0) else (0.0, 1.0, 0.0)
                   in matRotateAxis (vecCross ua ortho) pi
       else matRotateAxis cr (atan2 cn d)
  where
    fst3 (x, _, _) = x

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

withAlpha :: Double -> Color -> Color
withAlpha a (Color r g b _) = Color r g b a

crimson :: Color
crimson = rgb 0.80 0.10 0.22

strokeSolid :: Color -> Double -> StrokeStyle
strokeSolid col w = StrokeStyle col w [] JoinRound CapRound 4

strokeDashed :: Color -> Double -> Double -> Double -> StrokeStyle
strokeDashed col w onPt offPt = StrokeStyle col w [onPt, offPt] JoinRound CapRound 4

defaultTextSpec :: TextSpec
defaultTextSpec = TextSpec (FontSpec BundledFont 0 []) (ShapingSpec [] Nothing Nothing Nothing) 10

defaultRender :: RenderSpec
defaultRender = RenderSpec HiddenLine OpaqueOnly Nothing Nothing

sampleParamSurface
  :: (Dual -> Dual -> (Dual, Dual, Dual))
  -> (Double, Double)
  -> (Double, Double)
  -> (Int, Int)
  -> (Bool, Bool)
  -> Draw Mesh3D
sampleParamSurface f (u0, u1) (v0, v1) (nu, nv) (up, vp) =
  let uCount = nu + 1
      vCount = nv + 1
      samples =
        [ evalSurfaceWithNormal f u v
        | iv <- [0 .. vCount - 1]
        , let v = v0 + (v1 - v0) * fromIntegral iv / fromIntegral nv
        , iu <- [0 .. uCount - 1]
        , let u = u0 + (u1 - u0) * fromIntegral iu / fromIntegral nu
        ]
  in meshParamSurface ParamGridSpec
       { paramUCount    = uCount
       , paramVCount    = vCount
       , paramURange    = (u0, u1)
       , paramVRange    = (v0, v1)
       , paramPoints    = map fst samples
       , paramNormals   = map snd samples
       , paramUPeriodic = up
       , paramVPeriodic = vp
       }

sampleCurve :: (Dual -> (Dual, Dual, Dual)) -> (Double, Double) -> Int -> Curve3D
sampleCurve f (t0, t1) n =
  let samples =
        [ evalWithDeriv f (t0 + (t1 - t0) * fromIntegral i / fromIntegral n)
        | i <- [0 .. n]
        ]
  in Curve3D (map fst samples) (map snd samples)

segment3d :: Pt3 -> Pt3 -> Curve3D
segment3d p q = Curve3D [p, q] []

evalCurveAtArc :: Double -> Curve3D -> Pt3
evalCurveAtArc frac c =
  case curvePoints c of
    []  -> (0.0, 0.0, 0.0)
    [p] -> p
    pts ->
      let segLen (x0, y0, z0) (x1, y1, z1) =
            sqrt ((x1 - x0) * (x1 - x0) + (y1 - y0) * (y1 - y0) + (z1 - z0) * (z1 - z0))
          lens = zipWith segLen pts (tail pts)
          total = sum lens
          target = max 0.0 (min 1.0 frac) * total
          walk _ [p] _ = p
          walk acc (p0 : p1 : rest) (l : ls)
            | acc + l >= target || null rest =
                let u = if l < 1.0e-12 then 0.0 else max 0.0 (min 1.0 ((target - acc) / l))
                    (x0, y0, z0) = p0
                    (x1, y1, z1) = p1
                in (x0 + u * (x1 - x0), y0 + u * (y1 - y0), z0 + u * (z1 - z0))
            | otherwise = walk (acc + l) (p1 : rest) ls
          walk _ (p : _) [] = p
          walk _ [] _ = (0.0, 0.0, 0.0)
      in walk 0.0 pts lens

mkTextLabel3d :: Pt3 -> String -> Double -> Color -> Draw Scene3D
mkTextLabel3d anchor txt heightPt col = do
  a <- shapeText (defaultTextSpec { textSizePt = heightPt }) txt >>= assetGlyphRun col
  let (aw, ah) = assetSizePt a
      w = heightPt * aw / max 1.0e-6 ah
  pure (mempty { sceneLabels = [Label3D anchor (0.0, 0.0) a w heightPt (Just col)] })

mkTexLabel3d :: Pt3 -> String -> Double -> Color -> Draw Scene3D
mkTexLabel3d anchor tex heightPt col = do
  a <- assetFormula FormulaLaTeX tex
  let (aw, ah) = assetSizePt a
      w = heightPt * aw / max 1.0e-6 ah
  pure (mempty { sceneLabels = [Label3D anchor (0.0, 0.0) a w heightPt (Just col)] })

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
      bothSil = SilhouetteSpec (Just visSil) (Just hidSil)

  -- Panel 1: High-res smooth translucent rotated ellipsoid + curve-surface intersection drop lines
  sph0   <- meshSphere (SphereSpec (0.0, 0.0, 0.0) 1.0 72 48)
  ellip0 <- meshTransform (matScale (1.32, 0.92, 0.82)) sph0
  ellip1 <- meshTransform (matRotateAxis (1.0, 1.0, 0.0) (pi / 5.5)) ellip0
  ellip  <- meshTransform (matRotateFromTo (0.0, 0.0, 1.0) (0.20, 0.12, 0.97)) ellip1

  gPlane <- sampleParamSurface groundPlane (-1.62, 1.62) (-1.18, 1.18) (1, 1) (False, False)

  let ray = sampleCurve piercingCurve (-1.38, 1.15) 140
  hits <- intersectCurveSurface ray ellip

  let dropLines =
        [ CurveNode
            (segment3d (hx, hy, hz) (hx, hy, -1.22))
            (strokeDashed (rgb 0.08 0.48 0.38) 1.05 2.6 1.8)
            (Just (strokeDashed (withAlpha 0.45 (rgb 0.08 0.48 0.38)) 0.85 2.6 1.8))
            False
            Nothing
            []
        | (hx, hy, hz) <- hits
        ]
      footSpan = case hits of
        ((x1, y1, _) : (x2, y2, _) : _) ->
          [ CurveNode
              (segment3d (x1, y1, -1.22) (x2, y2, -1.22))
              (strokeSolid (withAlpha 0.85 (rgb 0.12 0.44 0.36)) 0.95)
              Nothing
              False
              Nothing
              []
          ]
        _ -> []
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

  let glassMat = MaterialSpec
        { matBaseColor      = withAlpha 0.48 (rgb 0.64 0.78 0.93)
        , matBackColor      = Nothing
        , matSpecular       = 0.28
        , matShininess      = 24.0
        , matCreaseAngleDeg = 30.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      groundMat = glassMat
        { matBaseColor = withAlpha 0.88 (rgb 0.93 0.95 0.97)
        , matSpecular  = 0.0
        , matShading   = Faceted
        }
      groundSil = SilhouetteSpec (Just (strokeSolid (withAlpha 0.80 (rgb 0.56 0.62 0.70)) 0.65)) Nothing
      rayNode = CurveNode
        ray
        (strokeSolid (withAlpha 0.96 crimson) 1.45)
        (Just (strokeDashed (withAlpha 0.68 crimson) 1.05 2.8 2.0))
        False
        Nothing
        []
      leftScene = mempty
        { sceneMeshes =
            [ MeshNode gPlane idMat4 groundMat groundSil
            , MeshNode ellip  idMat4 glassMat  bothSil
            ]
        , sceneCurves = rayNode : dropLines ++ footSpan
        }
        <> mconcat hitLabels
        <> mconcat footLabels
        <> lblArc
        <> lblTex
      leftView = ViewSpec
        (CameraSpec (5.1, 4.7, 2.45) (0.0, 0.0, -0.16) 34.0 Nothing Nothing Nothing)
        (LightingSpec (1.3, 1.2, 2.2) 0.36 0.64)
        defaultRender
        Nothing
  pLeft <- renderScene leftView vp leftScene

  -- Panel 2: 1x1 planar paramSurface (planar fast-path) + compound-hole text & TeX wrapping
  planePatch <- sampleParamSurface tiltedPlane (-1.45, 1.45) (-1.0, 1.0) (1, 1) (False, False)
  plainTxt <- shapeText (defaultTextSpec { textSizePt = 14.0 }) "MATHDRAW OA0" >>= assetGlyphRun (rgb 0.10 0.18 0.34)
  texEq    <- assetFormula FormulaLaTeX "$\\iint K\\,dA = 2\\pi\\chi$"
  svgBadge <- assetImport AssetAuto "assets/p35_samples/badge_multicolor.svg"

  wrappedTxt <- wrapOnto
    planePatch
    (UVRect (-1.28) 1.28 0.35 0.82)
    (WrapSpec 0.015 0.05)
    (WrapStyle 1.0 (Just (rgb 0.10 0.18 0.34)) HideBack)
    (WrapAsset plainTxt)

  wrappedTex <- wrapOnto
    planePatch
    (UVRect (-1.20) 1.20 (-0.30) 0.22)
    (WrapSpec 0.015 0.05)
    (WrapStyle 1.0 (Just (rgb 0.72 0.14 0.18)) HideBack)
    (WrapAsset texEq)

  wrappedLogo <- wrapOnto
    planePatch
    (UVRect (-0.55) 0.55 (-0.90) (-0.38))
    (WrapSpec 0.015 0.05)
    (WrapStyle 1.0 Nothing HideBack)
    (WrapAsset svgBadge)

  lblPlanar <- mkTextLabel3d (0.0, 0.0, 1.25) "Planar 1x1 Fast-Path" 9.0 (rgb 0.14 0.20 0.28)
  let planeMat = glassMat
        { matBaseColor = withAlpha 0.92 (rgb 0.94 0.95 0.97)
        , matSpecular  = 0.20
        , matShading   = Faceted
        }
      rightScene = mempty
        { sceneMeshes  = [MeshNode planePatch idMat4 planeMat bothSil]
        , sceneWrapped = [wrappedTxt, wrappedTex, wrappedLogo]
        }
        <> lblPlanar
      rightView = ViewSpec
        (CameraSpec (3.6, -3.4, 2.7) (0.0, 0.0, 0.30) 34.0 Nothing Nothing Nothing)
        (LightingSpec (1.1, 1.2, 2.4) 0.45 0.55)
        defaultRender
        Nothing
  pRight <- renderScene rightView vp rightScene

  let page = hcat [pLeft, strutX 12.0, pRight]
  void (shipoutPdf "review/phase35_primitives_demo.pdf" (PdfSpec PdfOutlines Nothing) page)
  shipoutSvg "review/phase35_primitives_demo.svg" page

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  res <- runMathDraw sock buildDemo
  case res of
    Right () -> putStrLn "Rendered review/phase35_primitives_demo.pdf and .svg"
    Left err -> do
      putStrLn ("Phase35PrimitivesDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
