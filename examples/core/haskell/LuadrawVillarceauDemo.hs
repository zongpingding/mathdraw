module Main (main, renderPreview) where

import Control.Monad (void)
import Data.Maybe (fromMaybe)
import MathDraw.Core
import MathDraw.Core.Dual (Dual, constD, evalSurfaceWithNormal, evalWithDeriv)
import MathDraw.Core.Tuning (TuningSpec (..))
import System.Directory (createDirectoryIfMissing)
import System.Environment (lookupEnv)

idMat4 :: Mat4
idMat4 =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , 0.0, 0.0, 0.0, 1.0
  ]

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

withAlpha :: Double -> Color -> Color
withAlpha a (Color r g b _) = Color r g b a

strokeSolid :: Color -> Double -> StrokeStyle
strokeSolid col w = StrokeStyle col w [] JoinRound CapRound 4

strokeDashed :: Color -> Double -> Double -> Double -> StrokeStyle
strokeDashed col w onPt offPt = StrokeStyle col w [onPt, offPt] JoinRound CapRound 4

defaultTuningNoBorder :: TuningSpec
defaultTuningNoBorder = TuningSpec
  { tunHlrRayBias         = 0.0025
  , tunHlrRayBiasMin      = 0.012
  , tunHlrPierceEps       = 1.0e-4
  , tunSilOpenRayBias     = 0.004
  , tunSilSmoothNormBias  = 0.0015
  , tunSilSmoothViewBias  = 0.0004
  , tunSilCornerSplitDeg  = 41.4
  , tunSilSimplifyPt      = 0.35
  , tunRasterMaxPx        = 420
  , tunAntiSeamBevelPt    = 0.18
  , tunPanelBorderWidthPt = 0.0
  }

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

mkTexLabel3d :: Pt3 -> String -> Double -> Color -> Draw Scene3D
mkTexLabel3d anchor tex heightPt col = do
  a <- assetFormula FormulaLaTeX tex
  let (aw, ah) = assetSizePt a
      w = heightPt * aw / max 1.0e-6 ah
  pure (mempty { sceneLabels = [Label3D anchor (0.0, 0.0) a w heightPt (Just col)] })

-- Parametric torus centered at Origin with major radius rMaj, minor radius rMin.
torusSurf :: Double -> Double -> Dual -> Dual -> (Dual, Dual, Dual)
torusSurf rMaj rMin u v =
  let rad = constD rMaj + constD rMin * cos v
  in (rad * cos u, rad * sin u, constD rMin * sin v)

-- Plane quad from center + u*e1 + v*e2.
planeQuadCenter :: Pt3 -> Vec3 -> Vec3 -> (Double, Double) -> (Double, Double) -> Int -> Int -> Draw Mesh3D
planeQuadCenter (ox, oy, oz) (ux, uy, uz) (vx, vy, vz) (u0, u1) (v0, v1) nu nv =
  let f :: Dual -> Dual -> (Dual, Dual, Dual)
      f u v =
        ( constD ox + constD ux * u + constD vx * v
        , constD oy + constD uy * u + constD vy * v
        , constD oz + constD uz * u + constD vz * v
        )
  in sampleParamSurface f (u0, u1) (v0, v1) (nu, nv) (False, False)

-- 3D circle with center c, radius rad, orthonormal in-plane basis (e1, e2).
circleInPlane :: Pt3 -> Double -> Vec3 -> Vec3 -> Int -> Curve3D
circleInPlane (cx, cy, cz) rad (e1x, e1y, e1z) (e2x, e2y, e2z) n =
  let f :: Dual -> (Dual, Dual, Dual)
      f t =
        let ct = cos t
            st = sin t
        in ( constD cx + constD rad * (constD e1x * ct + constD e2x * st)
           , constD cy + constD rad * (constD e1y * ct + constD e2y * st)
           , constD cz + constD rad * (constD e1z * ct + constD e2z * st)
           )
  in sampleCurve f (0.0, 2.0 * pi) n

addV :: Pt3 -> Vec3 -> Pt3
addV (x, y, z) (dx, dy, dz) = (x + dx, y + dy, z + dz)

scaleV :: Double -> Vec3 -> Vec3
scaleV s (x, y, z) = (s * x, s * y, s * z)

buildVillarceau :: Draw ()
buildVillarceau = do
  let rMaj = 3.0
      rMin = 1.0
      alpha = asin (rMin / rMaj)
      sa = sin alpha
      ca = cos alpha

      -- Normal N = rotate3d(vecK, asin(r/R), {Origin, vecJ}) = (sin alpha, 0, cos alpha)
      nVec = (sa, 0.0, ca)
      -- Orthonormal in-plane basis: e1 along +x tilted down, e2 along +y
      e1 = (ca, 0.0, -sa)
      e2 = (0.0, 1.0, 0.0)

  -- 1. Torus clipped by bitangent plane P = {Origin, -N} (keeps x . N <= 0)
  torusFull <- sampleParamSurface (torusSurf rMaj rMin) (0.0, 2.0 * pi) (0.0, 2.0 * pi) (96, 48) (True, True)
  cutRes <- meshSplit (SplitSpec SolverAuto 32.0) (PlaneCutter (sa, 0.0, ca, 0.0) (PlaneCutSpec False 1.0e-8)) torusFull
  let torusClipped = splitNegative cutRes

      -- 2. Bitangent plane (SeaGreen, opacity 0.4, edge=true)
      uMin = -4.55
      uMax = 4.55
      vMin = -5.05
      vMax = 5.05
      pOff = scaleV 0.004 nVec
  planeMesh <- planeQuadCenter pOff e1 e2 (uMin, uMax) (vMin, vMax) 2 2

  -- Planar strip along front edge of the bitangent plane for wrapped label
  let lblStripCenter = addV (scaleV 0.016 nVec) (scaleV 4.05 e1)
  lblHost <- planeQuadCenter lblStripCenter e2 (scaleV (-1.0) e1) (-3.6, 3.6) (-0.36, 0.36) 2 2
  planeTextAsset <- assetFormula FormulaLaTeX "\\textrm{bitangent plane to the torus}"
  planeTextWrapped <- wrapOnto
    lblHost
    (UVRect (-3.45) 3.45 (-0.32) 0.32)
    (WrapSpec 0.015 0.05)
    (WrapStyle 1.0 (Just (rgb 0.08 0.10 0.10)) HideBack)
    (WrapAsset planeTextAsset)

  -- 3. Stealth arrows (for 2D dimension bars) & dot markers
  stealthBlackFwd <- assetPath
    [ Path2DItem
        [ MoveTo (0.0, 0.16)
        , LineTo (1.0, 0.50)
        , LineTo (0.0, 0.84)
        , CubicTo (0.28, 0.62) (0.28, 0.38) (0.0, 0.16)
        , ClosePath
        ]
        (Just (rgb 0.08 0.08 0.08))
        FillNonZero
        Nothing
    ]
  stealthBlackRev <- assetPath
    [ Path2DItem
        [ MoveTo (1.0, 0.16)
        , LineTo (0.0, 0.50)
        , LineTo (1.0, 0.84)
        , CubicTo (0.72, 0.62) (0.72, 0.38) (1.0, 0.16)
        , ClosePath
        ]
        (Just (rgb 0.08 0.08 0.08))
        FillNonZero
        Nothing
    ]
  dotAsset <- assetSvgPath
    (AssetFlattenSpec 10)
    "M10 1 A9 9 0 1 0 10 19 A9 9 0 1 0 10 1 Z"
    (Just (rgb 0.06 0.06 0.06))
    Nothing

  -- 4. Two Crimson Villarceau circles (lifted slightly along +N above the plane)
  let cOff = scaleV 0.018 nVec
      circle1 = circleInPlane (addV (0.0, rMin, 0.0) cOff) rMaj e1 e2 160
      circle2 = circleInPlane (addV (0.0, -rMin, 0.0) cOff) rMaj e1 e2 160
      crimsonVis = strokeSolid (rgb 0.88 0.10 0.28) 2.4
      crimsonHid = Just (strokeSolid (withAlpha 0.45 (rgb 0.88 0.10 0.28)) 1.7)

      -- 5. Bitangent plane border edges
      pC0 = addV pOff (addV (scaleV uMin e1) (scaleV vMin e2))
      pC1 = addV pOff (addV (scaleV uMax e1) (scaleV vMin e2))
      pC2 = addV pOff (addV (scaleV uMax e1) (scaleV vMax e2))
      pC3 = addV pOff (addV (scaleV uMin e1) (scaleV vMax e2))
      planeEdgeStyle = strokeSolid (rgb 0.16 0.22 0.20) 0.85
      planeEdges =
        [ CurveNode (segment3d p q) planeEdgeStyle Nothing False Nothing []
        | (p, q) <- [(pC0, pC1), (pC1, pC2), (pC2, pC3), (pC3, pC0)]
        ]

      -- 6. Extended 3D Gold axes with genuine 3D ConeMarker3D arrowheads
      goldCol = rgb 0.88 0.76 0.10
      goldVis = strokeSolid goldCol 1.05
      goldHid = Just (strokeSolid (withAlpha 0.55 (rgb 0.82 0.72 0.16)) 0.90)
      goldCone = CurveMarker 1.0 (ConeMarker3D 0.13 0.42 goldCol ConeAlignChord)
      axesCurves =
        [ CurveNode (segment3d (-5.6, 0.0, 0.0) (4.65, 0.0, 0.0)) goldVis goldHid False Nothing [goldCone]
        , CurveNode (segment3d (0.0, -5.8, 0.0) (0.0, 6.0, 0.0))  goldVis goldHid False Nothing [goldCone]
        , CurveNode (segment3d (0.0, 0.0, -4.4) (0.0, 0.0, 5.2))  goldVis goldHid False Nothing [goldCone]
        ]

      -- 6b. Fourth gray double-ended axis along e1 (passing through the two Villarceau circle intersections)
      grayCol = rgb 0.55 0.58 0.60
      grayVis = strokeSolid (withAlpha 0.60 grayCol) 0.85
      grayHid = Just (strokeSolid (withAlpha 0.50 grayCol) 0.80)
      grayCone = CurveMarker 1.0 (ConeMarker3D 0.11 0.34 (withAlpha 0.65 grayCol) ConeAlignChord)
      auxBase = scaleV (-0.025) nVec
      auxPos  = addV auxBase (scaleV 3.55 e1)
      auxNeg  = addV auxBase (scaleV (-4.25) e1)
      auxAxisCurves =
        [ CurveNode (segment3d auxBase auxPos) grayVis grayHid False Nothing [grayCone]
        , CurveNode (segment3d auxBase auxNeg) grayVis grayHid False Nothing [grayCone]
        ]

      -- 7. Dimension lines & double-ended stealth arrows
      dimStroke = strokeSolid (rgb 0.10 0.10 0.10) 0.85
      dimArrowEnd   = CurveMarker 1.0 (ScreenMarker stealthBlackFwd 6.2 4.6 Nothing)
      dimArrowStart = CurveMarker 0.0 (ScreenMarker stealthBlackRev 6.2 4.6 Nothing)
      dimCurves =
        [ CurveNode (segment3d (0.0, -rMin, 0.0) (0.0, -rMin, 1.0)) dimStroke Nothing False Nothing []
        , CurveNode (segment3d (0.0, -(rMaj + rMin), 0.0) (0.0, -(rMaj + rMin), 1.0)) dimStroke Nothing False Nothing []
        , CurveNode (segment3d (0.0, rMin, 0.0) (0.0, rMin, 1.0)) dimStroke Nothing False Nothing []
        , CurveNode (segment3d (0.0, rMaj + rMin, 0.0) (0.0, rMaj + rMin, 1.0)) dimStroke Nothing False Nothing []
        , CurveNode (segment3d (0.0, -(rMin + 0.125), 1.0) (0.0, -(rMaj + rMin - 0.125), 1.0)) dimStroke Nothing False Nothing [dimArrowStart, dimArrowEnd]
        , CurveNode (segment3d (0.0, rMin + 0.125, 1.0) (0.0, rMaj + rMin - 0.125, 1.0)) dimStroke Nothing False Nothing [dimArrowStart, dimArrowEnd]
        ]

      -- 8. Dots at Origin, -r*vecJ, r*vecJ
      dotMarkers =
        [ Marker3D (0.0, 0.0, 0.0)   dotAsset 5.4 5.4 Nothing False
        , Marker3D (0.0, -rMin, 0.0) dotAsset 3.6 3.6 Nothing False
        , Marker3D (0.0, rMin, 0.0)  dotAsset 3.6 3.6 Nothing False
        ]

  -- 9. 3D TeX labels
  let lblCol = rgb 0.08 0.08 0.10
  lblX  <- mkTexLabel3d (4.85, -0.52, -0.22) "$x$" 6.8 lblCol
  lblY  <- mkTexLabel3d (0.15, 6.28, -0.32) "$y$" 7.8 lblCol
  lblZ  <- mkTexLabel3d (0.0, -0.10, 5.55) "$z$" 6.8 lblCol
  lblR1 <- mkTexLabel3d (0.0, -(rMaj / 2.0 + rMin) - 0.10, 1.24) "$R$" 9.2 lblCol
  lblR2 <- mkTexLabel3d (0.0, (rMaj / 2.0 + rMin) - 0.08, 1.24) "$R$" 9.2 lblCol
  lblMr <- mkTexLabel3d (0.48, -rMin - 0.45, -0.62) "$-r$" 6.8 lblCol
  lblPr <- mkTexLabel3d (0.48, rMin - 0.08, -0.60) "$r$" 6.8 lblCol

  let torusMat = MaterialSpec
        { matBaseColor      = withAlpha 0.65 (rgb 0.24 0.56 0.62)
        , matBackColor      = Nothing
        , matSpecular       = 0.36
        , matShininess      = 28.0
        , matCreaseAngleDeg = 30.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      torusSil = SilhouetteSpec
        (Just (strokeSolid (withAlpha 0.60 (rgb 0.12 0.32 0.38)) 0.55))
        (Just (strokeDashed (withAlpha 0.30 (rgb 0.14 0.34 0.40)) 0.45 2.4 2.0))

      planeMat = MaterialSpec
        { matBaseColor      = withAlpha 0.40 (rgb 0.46 0.72 0.58)
        , matBackColor      = Nothing
        , matSpecular       = 0.06
        , matShininess      = 24.0
        , matCreaseAngleDeg = 30.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }

      -- viewdir = {20, 65}
      az = 20.0 * pi / 180.0
      polar = 65.0 * pi / 180.0
      dist = 25.0
      eyePos = (dist * sin polar * cos az, dist * sin polar * sin az, dist * cos polar)
      cam = CameraSpec eyePos (0.0, 0.0, 0.35) 28.5 Nothing Nothing Nothing
      lit = LightingSpec (0.42, 0.30, 0.85) 0.42 0.58
      ren = RenderSpec HiddenLine OpaqueOnly Nothing Nothing
      view = ViewSpec cam lit ren (Just defaultTuningNoBorder)

      scene = mempty
        { sceneMeshes =
            [ MeshNode torusClipped idMat4 torusMat torusSil
            , MeshNode planeMesh    idMat4 planeMat (SilhouetteSpec Nothing Nothing)
            ]
        , sceneCurves =
            planeEdges
            ++ [ CurveNode circle1 crimsonVis crimsonHid False Nothing []
               , CurveNode circle2 crimsonVis crimsonHid False Nothing []
               ]
            ++ axesCurves
            ++ auxAxisCurves
            ++ dimCurves
        , sceneWrapped   = [planeTextWrapped]
        , sceneMarkers3d = dotMarkers
        }
        <> lblX <> lblY <> lblZ <> lblR1 <> lblR2 <> lblMr <> lblPr

  diag <- renderScene view (Viewport 340.0 275.0) scene
  void (shipoutPdf "review/luadraw_villarceau.pdf" (PdfSpec PdfOutlines Nothing) diag)
  shipoutSvg "review/luadraw_villarceau.svg" diag

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  runMathDraw sock buildVillarceau >>= either (error . show) pure

main :: IO ()
main = renderPreview
