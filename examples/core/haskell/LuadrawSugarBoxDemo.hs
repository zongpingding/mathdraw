module Main (main, renderPreview) where

import Control.Monad (void)
import Data.Maybe (fromMaybe)
import MathDraw.Core
import MathDraw.Core.Dual (Dual, constD, evalSurfaceWithNormal)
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

noSil :: SilhouetteSpec
noSil = SilhouetteSpec Nothing Nothing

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

-- Rectangular prism (sugar cube) with exact sharp edges.
makeBox :: Double -> Double -> Double -> Double -> Double -> Double -> Draw Mesh3D
makeBox x0 y0 z0 x1 y1 z1 =
  let verts =
        [ (x0, y0, z0) -- 0
        , (x1, y0, z0) -- 1
        , (x1, y1, z0) -- 2
        , (x0, y1, z0) -- 3
        , (x0, y0, z1) -- 4
        , (x1, y0, z1) -- 5
        , (x1, y1, z1) -- 6
        , (x0, y1, z1) -- 7
        ]
      faces =
        [ [0, 3, 2, 1] -- bottom
        , [4, 5, 6, 7] -- top
        , [0, 1, 5, 4] -- front (-Y)
        , [1, 2, 6, 5] -- right (+X)
        , [2, 3, 7, 6] -- back (+Y)
        , [3, 0, 4, 7] -- left (-X)
        ]
  in meshPolyhedron (PolyhedronSpec Nothing) verts faces

-- Parametric planar quad from origin p0 with edge vectors du and dv.
planeQuad :: Pt3 -> Vec3 -> Vec3 -> Int -> Int -> Draw Mesh3D
planeQuad (ox, oy, oz) (ux, uy, uz) (vx, vy, vz) nu nv =
  let f :: Dual -> Dual -> (Dual, Dual, Dual)
      f u v =
        ( constD ox + constD ux * u + constD vx * v
        , constD oy + constD uy * u + constD vy * v
        , constD oz + constD uz * u + constD vz * v
        )
  in sampleParamSurface f (0.0, 1.0) (0.0, 1.0) (nu, nv) (False, False)

buildSugarBox :: Draw ()
buildSugarBox = do
  let cw = 1.0
      cl = 1.45
      ch = 0.56

      -- Grid heights: (col in 0..3 along X, row in 0..4 along Y) -> stack height (0..3)
      heights :: [(Int, Int, Int)]
      heights =
        -- col 0 (along back-left wall)
        [ (0, 0, 3), (0, 1, 2), (0, 2, 3), (0, 3, 2), (0, 4, 3)
        -- col 1 (mostly empty channel, full at back row)
        , (1, 0, 0), (1, 1, 0), (1, 2, 0), (1, 3, 0), (1, 4, 3)
        -- col 2 (tall at front & back, single cube at row 3)
        , (2, 0, 3), (2, 1, 0), (2, 2, 0), (2, 3, 1), (2, 4, 3)
        -- col 3 (along front-right SUGAR wall)
        , (3, 0, 2), (3, 1, 2), (3, 2, 2), (3, 3, 0), (3, 4, 3)
        ]

      cubeCoords :: [(Double, Double, Double, Double, Double, Double)]
      cubeCoords =
        [ ( fromIntegral c * cw
          , fromIntegral r * cl
          , fromIntegral k * ch
          , fromIntegral (c + 1) * cw
          , fromIntegral (r + 1) * cl
          , fromIntegral (k + 1) * ch
          )
        | (c, r, h) <- heights
        , h > 0
        , k <- [0 .. h - 1]
        ]

  cubes <- mapM (\(x0, y0, z0, x1, y1, z1) -> makeBox x0 y0 z0 x1 y1 z1) cubeCoords

  let sugarMat = MaterialSpec
        { matBaseColor      = rgb 0.96 0.96 0.96
        , matBackColor      = Nothing
        , matSpecular       = 0.03
        , matShininess      = 8.0
        , matCreaseAngleDeg = 30.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      cubeEdge = SilhouetteSpec (Just (strokeSolid (rgb 0.14 0.14 0.14) 0.42)) Nothing
      cubeNodes = mempty { sceneMeshes = [MeshNode g idMat4 sugarMat cubeEdge | g <- cubes] }

      -- Open-top translucent brown box: 5 single unsplit planar quads
      pad = 0.07
      bx0 = -pad
      bx1 = 4.0 * cw + pad
      by0 = -pad
      by1 = 5.0 * cl + pad
      bz0 = -0.05
      bz1 = 3.0 * ch + 0.18
      bw  = bx1 - bx0
      bl  = by1 - by0
      bh  = bz1 - bz0

  floorWall  <- planeQuad (bx0, by0, bz0) (bw, 0.0, 0.0) (0.0, bl, 0.0) 1 1
  wallFrontL <- planeQuad (bx0, by0, bz0) (bw, 0.0, 0.0) (0.0, 0.0, bh) 1 1
  wallBackR  <- planeQuad (bx1, by1, bz0) (-bw, 0.0, 0.0) (0.0, 0.0, bh) 1 1
  wallBackL  <- planeQuad (bx0, by1, bz0) (0.0, -bl, 0.0) (0.0, 0.0, bh) 1 1
  wallFrontR <- planeQuad (bx1, by0, bz0) (0.0, bl, 0.0) (0.0, 0.0, bh) 1 1

  -- Slight outward offset plane for crisp "SUGAR" lettering on front-right wall
  sugarHost <- planeQuad (bx1 + 0.015, by0, bz0) (0.0, bl, 0.0) (0.0, 0.0, bh) 2 2
  sugarAsset <- assetFormula FormulaLaTeX "\\textit{\\textrm{SUGAR}}"
  sugarWrapped <- wrapOnto
    sugarHost
    (UVRect 0.24 0.78 0.26 0.74)
    (WrapSpec 0.015 0.05)
    (WrapStyle 1.0 (Just (rgb 0.05 0.03 0.02)) HideBack)
    (WrapAsset sugarAsset)

  let floorMat = MaterialSpec
        { matBaseColor      = rgb 0.70 0.58 0.45
        , matBackColor      = Nothing
        , matSpecular       = 0.02
        , matShininess      = 24.0
        , matCreaseAngleDeg = 30.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerSheetGroup
        , matShading        = Gouraud
        }
      backWallMat = floorMat
        { matBaseColor = withAlpha 0.72 (rgb 0.74 0.58 0.43)
        , matSpecular  = 0.03
        }
      frontWallMat = floorMat
        { matBaseColor = withAlpha 0.60 (rgb 0.62 0.38 0.14)
        , matSpecular  = 0.04
        }
      wallEdge = strokeSolid (rgb 0.18 0.10 0.04) 0.85
      wallEdgeHid = Just (strokeSolid (withAlpha 0.28 (rgb 0.24 0.15 0.06)) 0.50)

      -- Explicit crisp edges of the open-top box
      boxCorners =
        [ ((bx0, by0, bz0), (bx1, by0, bz0))
        , ((bx1, by0, bz0), (bx1, by1, bz0))
        , ((bx1, by1, bz0), (bx0, by1, bz0))
        , ((bx0, by1, bz0), (bx0, by0, bz0))
        , ((bx0, by0, bz1), (bx1, by0, bz1))
        , ((bx1, by0, bz1), (bx1, by1, bz1))
        , ((bx1, by1, bz1), (bx0, by1, bz1))
        , ((bx0, by1, bz1), (bx0, by0, bz1))
        , ((bx0, by0, bz0), (bx0, by0, bz1))
        , ((bx1, by0, bz0), (bx1, by0, bz1))
        , ((bx1, by1, bz0), (bx1, by1, bz1))
        , ((bx0, by1, bz0), (bx0, by1, bz1))
        ]
      boxEdgeNodes = mempty
        { sceneCurves =
            [ CurveNode (Curve3D [p, q] []) wallEdge wallEdgeHid False Nothing []
            | (p, q) <- boxCorners
            ]
        }

      boxNodes = mempty
        { sceneMeshes =
            [ MeshNode floorWall  idMat4 floorMat     noSil
            , MeshNode wallBackL  idMat4 backWallMat  noSil
            , MeshNode wallBackR  idMat4 backWallMat  noSil
            , MeshNode wallFrontL idMat4 frontWallMat noSil
            , MeshNode wallFrontR idMat4 frontWallMat noSil
            ]
        , sceneWrapped = [sugarWrapped]
        } <> boxEdgeNodes

      cx = 2.0 * cw
      cy = 2.5 * cl
      cz = 0.85
      cam = CameraSpec (cx + 10.2, cy - 10.8, cz + 11.8) (cx, cy, cz) 35.0 (Just 3.45) Nothing Nothing
      lit = LightingSpec (0.45, -0.35, 0.82) 0.68 0.32
      ren = RenderSpec HiddenLine OpaqueOnly Nothing Nothing
      view = ViewSpec cam lit ren (Just defaultTuningNoBorder)
      scene = cubeNodes <> boxNodes

  diag <- renderScene view (Viewport 340.0 245.0) scene
  void (shipoutPdf "review/luadraw_sugar_box.pdf" (PdfSpec PdfOutlines Nothing) diag)
  shipoutSvg "review/luadraw_sugar_box.svg" diag

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  sock <- fmap (fromMaybe "/tmp/mathdraw-daemon.sock") (lookupEnv "MATHDRAW_SOCKET")
  runMathDraw sock buildSugarBox >>= either (error . show) pure

main :: IO ()
main = renderPreview
