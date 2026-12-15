module Main (main, renderPreview) where

import MathDraw.Core
import MathDraw.Core.Dual (Dual, constD)

-- Rectangular prism (sugar cube) with exact sharp edges.
makeBox :: Double -> Double -> Double -> Double -> Double -> Double -> Draw Geometry3D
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
  in polyhedron verts faces

-- Parametric planar quad from origin p0 with edge vectors du and dv.
planeQuad :: Pt3 -> Vec3 -> Vec3 -> Int -> Int -> Draw Geometry3D
planeQuad (ox, oy, oz) (ux, uy, uz) (vx, vy, vz) nu nv =
  let f :: Dual -> Dual -> (Dual, Dual, Dual)
      f u v =
        ( constD ox + constD ux * u + constD vx * v
        , constD oy + constD uy * u + constD vy * v
        , constD oz + constD uz * u + constD vz * v
        )
  in paramSurface f (0.0, 1.0) (0.0, 1.0) (nu, nv) (False, False)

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

  let sugarMat = defaultMaterial
        { matBaseColor = rgb 0.96 0.96 0.96
        , matSpecular = 0.03
        , matShininess = 8.0
        , matShading = Gouraud
        , matCreaseAngleDeg = 30.0
        }
      cubeEdge = strokeSolid (rgb 0.14 0.14 0.14) 0.42

      cubeNodes = mconcat
        [ g |> meshNode |> material sugarMat |> silhouette cubeEdge
        | g <- cubes
        ]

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
  sugarAsset <- texAsset "\\textit{\\textrm{SUGAR}}"
  sugarWrapped <- wrapWith
    sugarHost
    (uvRect (0.24, 0.78) (0.26, 0.74))
    defaultWrap
    (defaultWrapStyle { wrapTint = (Just (rgb 0.05 0.03 0.02)) })
    (WrapAsset sugarAsset)

  let floorMat = defaultMaterial
        { matBaseColor = rgb 0.70 0.58 0.45
        , matSpecular = 0.02
        , matShading = Gouraud
        }
      backWallMat = defaultMaterial
        { matBaseColor = rgb 0.74 0.58 0.43 |> withAlpha 0.72
        , matSpecular = 0.03
        , matTransparency = PerSheetGroup
        , matShading = Gouraud
        }
      frontWallMat = defaultMaterial
        { matBaseColor = rgb 0.62 0.38 0.14 |> withAlpha 0.60
        , matSpecular = 0.04
        , matTransparency = PerSheetGroup
        , matShading = Gouraud
        }
      wallEdge = strokeSolid (rgb 0.18 0.10 0.04) 0.85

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
      boxEdgeNodes = mconcat
        [ stroke3d wallEdge (Just (strokeSolid (rgb 0.24 0.15 0.06 |> withAlpha 0.28) 0.50)) (segment3d p q)
        | (p, q) <- boxCorners
        ]

      boxNodes =
        (floorWall  |> meshNode |> material floorMat)
        <> (wallBackL  |> meshNode |> material backWallMat)
        <> (wallBackR  |> meshNode |> material backWallMat)
        <> (wallFrontL |> meshNode |> material frontWallMat)
        <> (wallFrontR |> meshNode |> material frontWallMat)
        <> boxEdgeNodes
        <> wrappedNode sugarWrapped

      cx = 2.0 * cw
      cy = 2.5 * cl
      cz = 0.85
      cam = orthoCamera (cx + 10.2, cy - 10.8, cz + 11.8) (cx, cy, cz) 3.45
      lit = LightingSpec (0.45, -0.35, 0.82) 0.68 0.32
      tune = defaultTuning { tunPanelBorderWidthPt = 0.0 }

      scene =
        (cubeNodes <> boxNodes)
        |> lighting lit
        |> camera cam
        |> tuning tune

  diag <- renderWith defaultRender (viewport 340.0 245.0) scene
  outputPdf "review/luadraw_sugar_box.pdf" diag
  outputSvg "review/luadraw_sugar_box.svg" diag

renderPreview :: IO ()
renderPreview = runMathDrawDefault buildSugarBox >>= either (error . show) pure

main :: IO ()
main = renderPreview
