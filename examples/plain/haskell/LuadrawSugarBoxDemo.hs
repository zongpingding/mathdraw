module Main (main, renderPreview) where

import MathDraw.Plain
import System.Directory (createDirectoryIfMissing)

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
  in meshPolyhedron defaultPolyhedron verts faces

-- Parametric planar quad from origin p0 with edge vectors du and dv.
planeQuad :: Pt3 -> Vec3 -> Vec3 -> Int -> Int -> Draw Mesh3D
planeQuad (ox, oy, oz) (ux, uy, uz) (vx, vy, vz) nu nv =
  let f :: Dual -> Dual -> (Dual, Dual, Dual)
      f u v =
        ( constD ox + constD ux * u + constD vx * v
        , constD oy + constD uy * u + constD vy * v
        , constD oz + constD uz * u + constD vz * v
        )
  in sampleSurface f (0.0, 1.0) (0.0, 1.0) (nu, nv) (False, False)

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

  let sugarMat = defaultMaterial { matShininess = 8.0, matCreaseAngleDeg = 30.0 }
        |> withBaseColor (rgb 0.96 0.96 0.96)
        |> withSpecular 0.03
        |> withShading Gouraud
      cubeEdge = silSolid (strokeSolid (rgb 0.14 0.14 0.14) 0.42)
      cubeNodes = mconcat [meshNode g sugarMat cubeEdge | g <- cubes]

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
    (defaultWrap { wrapSubdivMax = 0.05 })
    (defaultWrapStyle { wrapTint = Just (rgb 0.05 0.03 0.02) })
    (WrapAsset sugarAsset)

  let floorMat = defaultMaterial { matCreaseAngleDeg = 30.0 }
        |> withBaseColor (rgb 0.70 0.58 0.45)
        |> withSpecular 0.02
        |> withShading Gouraud
      backWallMat = floorMat
        |> withBaseColor (withAlpha 0.72 (rgb 0.74 0.58 0.43))
        |> withSpecular 0.03
      frontWallMat = floorMat
        |> withBaseColor (withAlpha 0.60 (rgb 0.62 0.38 0.14))
        |> withSpecular 0.04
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
      boxEdgeNodes = mconcat [seg3d wallEdge wallEdgeHid p q | (p, q) <- boxCorners]

      boxNodes = mconcat
        [ meshNode floorWall  floorMat     noSilhouette
        , meshNode wallBackL  backWallMat  noSilhouette
        , meshNode wallBackR  backWallMat  noSilhouette
        , meshNode wallFrontL frontWallMat noSilhouette
        , meshNode wallFrontR frontWallMat noSilhouette
        , wrappedNode sugarWrapped
        , boxEdgeNodes
        ]

      cx = 2.0 * cw
      cy = 2.5 * cl
      cz = 0.85
      cam = CameraSpec (cx + 10.2, cy - 10.8, cz + 11.8) (cx, cy, cz) 35.0 Nothing Nothing Nothing
        |> withOrtho 3.45
      lit = LightingSpec (0.45, -0.35, 0.82) 0.68 0.32
      view = defaultView
        |> withCamera cam
        |> withLighting lit
        |> withTuning (Just (defaultTuning { tunPanelBorderWidthPt = 0.0 }))
      scene = cubeNodes <> boxNodes

  diag <- renderScene view (Viewport 340.0 245.0) scene
  pdf "review/luadraw_sugar_box.pdf" diag
  shipoutSvg "review/luadraw_sugar_box.svg" diag

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  runMathDrawDefault buildSugarBox >>= either (error . show) pure

main :: IO ()
main = renderPreview
