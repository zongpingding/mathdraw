module Main (main, renderPreview) where

import Control.Exception (finally)
import MathDraw.Plain
import System.Directory (createDirectoryIfMissing, getTemporaryDirectory, removeFile)
import System.Exit (exitFailure)
import System.FilePath ((</>))

-- | Chebyshev polynomial of the first kind T_d(t) and its derivative T_d'(t).
chebyshevTD :: Int -> Double -> (Double, Double)
chebyshevTD d t
  | d <= 0    = (1.0, 0.0)
  | d == 1    = (t, 1.0)
  | otherwise = go 1 1.0 0.0 t 1.0
  where
    go k tPrev dPrev tCurr dCurr
      | k >= d    = (tCurr, dCurr)
      | otherwise =
          let tNext = 2.0 * t * tCurr - tPrev
              dNext = 2.0 * tCurr + 2.0 * t * dCurr - dPrev
          in go (k + 1) tCurr dCurr tNext dNext

-- | Chmutov implicit function f_d(x,y,z) = T_d(x) + T_d(y) + T_d(z)
-- and its exact analytical gradient (T_d'(x), T_d'(y), T_d'(z)).
chmutovValGrad :: Int -> Pt3 -> (Double, Vec3)
chmutovValGrad d (x, y, z) =
  let (tx, dx) = chebyshevTD d x
      (ty, dy) = chebyshevTD d y
      (tz, dz) = chebyshevTD d z
  in (tx + ty + tz, (dx, dy, dz))

-- | Balanced binary search tree built in O(n) from a strictly sorted [(Int, a)] list.
data BTree a
  = BLeaf
  | BNode !Int a (BTree a) (BTree a)

fromSortedList :: [(Int, a)] -> BTree a
fromSortedList xs = fst (build (length xs) xs)
  where
    build 0 rest = (BLeaf, rest)
    build n rest =
      let leftN = n `div` 2
          rightN = n - leftN - 1
          (lTree, rest1) = build leftN rest
      in case rest1 of
           []            -> (lTree, [])
           ((k, v) : r2) ->
             let (rTree, rest2) = build rightN r2
             in (BNode k v lTree rTree, rest2)

lookupTree :: Int -> BTree a -> Maybe a
lookupTree _ BLeaf = Nothing
lookupTree k (BNode nk v l r)
  | k < nk    = lookupTree k l
  | k > nk    = lookupTree k r
  | otherwise = Just v

vDist2 :: Pt3 -> Pt3 -> Double
vDist2 a b = vNormSq (vSub a b)

safeUnit :: Vec3 -> Vec3
safeUnit v =
  let u = vUnit v
  in if vNormSq u > 0.5 then u else (0.0, 0.0, 1.0)

clamp :: Double -> Double -> Double -> Double
clamp lo hi x = max lo (min hi x)

-- | Project an initial cell vertex onto f_d(p) = 0 with clamped Newton steps.
newtonProject :: Int -> (Double, Double) -> (Double, Double) -> (Double, Double) -> Pt3 -> Pt3
newtonProject d (xLo, xHi) (yLo, yHi) (zLo, zHi) = go (5 :: Int)
  where
    go 0 p = p
    go k p@(x, y, z) =
      let (val, g@(gx, gy, gz)) = chmutovValGrad d p
          g2 = vNormSq g
      in if abs val < 1.0e-10 || g2 < 1.0e-12
           then p
           else
             let s  = val / g2
                 p' = ( clamp xLo xHi (x - s * gx)
                      , clamp yLo yHi (y - s * gy)
                      , clamp zLo zHi (z - s * gz)
                      )
             in go (k - 1) p'

-- | Surface Nets extraction for T_d(x) + T_d(y) + T_d(z) = 0 on [-bound, bound]^3.
-- Returns (vertices_with_unit_normals, 0-based_oriented_triangles).
extractChmutovMesh :: Int -> Int -> Double -> ([(Pt3, Vec3)], [(Int, Int, Int)])
extractChmutovMesh d n bound =
  let step = (2.0 * bound) / fromIntegral n
      coords = [ -bound + fromIntegral i * step | i <- [0 .. n] ]
      tVals  = [ fst (chebyshevTD d c) | c <- coords ]
      cTree  = fromSortedList (zip [0 ..] coords)
      tTree  = fromSortedList (zip [0 ..] tVals)

      coordAt i = case lookupTree i cTree of
        Just c  -> c
        Nothing -> 0.0

      tAt i = case lookupTree i tTree of
        Just v  -> v
        Nothing -> 0.0

      cellKey ix iy iz = (ix * n + iy) * n + iz

      cubeEdges :: [((Int, Int, Int), (Int, Int, Int))]
      cubeEdges =
        [ ((0,0,0), (1,0,0)), ((0,1,0), (1,1,0)), ((0,0,1), (1,0,1)), ((0,1,1), (1,1,1))
        , ((0,0,0), (0,1,0)), ((1,0,0), (1,1,0)), ((0,0,1), (0,1,1)), ((1,0,1), (1,1,1))
        , ((0,0,0), (0,0,1)), ((1,0,0), (1,0,1)), ((0,1,0), (0,1,1)), ((1,1,0), (1,1,1))
        ]

      cellVertex ix iy iz =
        let x0 = coordAt ix
            x1 = coordAt (ix + 1)
            y0 = coordAt iy
            y1 = coordAt (iy + 1)
            z0 = coordAt iz
            z1 = coordAt (iz + 1)
            tx0 = tAt ix
            tx1 = tAt (ix + 1)
            ty0 = tAt iy
            ty1 = tAt (iy + 1)
            tz0 = tAt iz
            tz1 = tAt (iz + 1)
            valC (dx, dy, dz) =
              (if dx == 0 then tx0 else tx1)
              + (if dy == 0 then ty0 else ty1)
              + (if dz == 0 then tz0 else tz1)
            ptC (dx, dy, dz) =
              ( if dx == 0 then x0 else x1
              , if dy == 0 then y0 else y1
              , if dz == 0 then z0 else z1
              )
            crossings =
              [ let t = clamp 0.05 0.95 (va / (va - vb))
                in vLerp t (ptC ca) (ptC cb)
              | (ca, cb) <- cubeEdges
              , let va = valC ca
                    vb = valC cb
              , (va <= 0.0) /= (vb <= 0.0)
              ]
        in case crossings of
             [] -> Nothing
             cs ->
               let invLen = 1.0 / fromIntegral (length cs)
                   pInit  = vScale invLen (foldr vAdd (0.0, 0.0, 0.0) cs)
                   pad    = 0.15 * step
                   pProj  = newtonProject d (x0 - pad, x1 + pad) (y0 - pad, y1 + pad) (z0 - pad, z1 + pad) pInit
                   (_, g) = chmutovValGrad d pProj
               in Just (pProj, safeUnit g)

      activeCells =
        [ (cellKey ix iy iz, vn)
        | ix <- [0 .. n - 1]
        , iy <- [0 .. n - 1]
        , iz <- [0 .. n - 1]
        , Just vn <- [cellVertex ix iy iz]
        ]

      indexedCells = zipWith (\idx (k, vn) -> (k, (idx, vn))) [0 ..] activeCells
      cellMap = fromSortedList indexedCells
      verts = map snd activeCells

      orientTri (ia, (pa, na)) (ib, (pb, nb)) (ic, (pc, nc)) =
        let cr = vCross (vSub pb pa) (vSub pc pa)
            area2 = vNormSq cr
        in if area2 < 1.0e-18
             then []
             else
               let avgN = vAdd na (vAdd nb nc)
               in if vDot cr avgN >= 0.0
                    then [(ia, ib, ic)]
                    else [(ia, ic, ib)]

      emitQuad k0 k1 k2 k3 =
        case (lookupTree k0 cellMap, lookupTree k1 cellMap, lookupTree k2 cellMap, lookupTree k3 cellMap) of
          (Just v0, Just v1, Just v2, Just v3) ->
            let d02 = vDist2 (fst (snd v0)) (fst (snd v2))
                d13 = vDist2 (fst (snd v1)) (fst (snd v3))
            in if d02 <= d13
                 then orientTri v0 v1 v2 ++ orientTri v0 v2 v3
                 else orientTri v0 v1 v3 ++ orientTri v1 v2 v3
          _ -> []

      xQuads = concat
        [ emitQuad
            (cellKey ix (iy - 1) (iz - 1))
            (cellKey ix iy       (iz - 1))
            (cellKey ix iy       iz)
            (cellKey ix (iy - 1) iz)
        | ix <- [0 .. n - 1]
        , iy <- [1 .. n - 1]
        , iz <- [1 .. n - 1]
        , let tyz = tAt iy + tAt iz
              va  = tAt ix + tyz
              vb  = tAt (ix + 1) + tyz
        , (va <= 0.0) /= (vb <= 0.0)
        ]

      yQuads = concat
        [ emitQuad
            (cellKey (ix - 1) iy (iz - 1))
            (cellKey (ix - 1) iy iz)
            (cellKey ix       iy iz)
            (cellKey ix       iy (iz - 1))
        | ix <- [1 .. n - 1]
        , iy <- [0 .. n - 1]
        , iz <- [1 .. n - 1]
        , let txz = tAt ix + tAt iz
              va  = tAt iy + txz
              vb  = tAt (iy + 1) + txz
        , (va <= 0.0) /= (vb <= 0.0)
        ]

      zQuads = concat
        [ emitQuad
            (cellKey (ix - 1) (iy - 1) iz)
            (cellKey ix       (iy - 1) iz)
            (cellKey ix       iy       iz)
            (cellKey (ix - 1) iy       iz)
        | ix <- [1 .. n - 1]
        , iy <- [1 .. n - 1]
        , iz <- [0 .. n - 1]
        , let txy = tAt ix + tAt iy
              va  = tAt iz + txy
              vb  = tAt (iz + 1) + txy
        , (va <= 0.0) /= (vb <= 0.0)
        ]

  in (verts, xQuads ++ yQuads ++ zQuads)

-- | Continuous Z-height rainbow palette matching the Mathematica Rainbow gradient:
-- violet (bottom) -> royal blue -> bright cyan -> soft mint -> warm peach-amber -> coral -> bright red (top).
rainbowRgb :: Double -> (Double, Double, Double)
rainbowRgb tIn =
  let t = clamp 0.0 1.0 tIn
      stops =
        [ (0.47, 0.16, 0.90)  -- violet / purple (bottom)
        , (0.20, 0.50, 1.00)  -- royal / sky blue
        , (0.16, 0.90, 0.96)  -- bright cyan
        , (0.60, 0.98, 0.68)  -- luminous mint green
        , (0.98, 0.86, 0.52)  -- warm cream-amber
        , (1.00, 0.48, 0.18)  -- coral orange-red
        , (1.00, 0.10, 0.06)  -- pure bright red (top)
        ]
      segCount = length stops - 1
      scaled = t * fromIntegral segCount
      i0 = min (segCount - 1) (floor scaled :: Int)
      f  = scaled - fromIntegral i0
      (r0, g0, b0) = stops !! i0
      (r1, g1, b1) = stops !! (i0 + 1)
  in (r0 + (r1 - r0) * f, g0 + (g1 - g0) * f, b0 + (b1 - b0) * f)

-- | Write a Wavefront .obj file with explicit smooth vertex normals (v / vn / f i//i j//j k//k)
-- and return the exact face-corner RGB vertex color list expected by meshSetVertexColors.
writeChmutovObj :: FilePath -> Int -> Int -> Double -> IO [(Double, Double, Double)]
writeChmutovObj path d n bound = do
  let (verts, tris) = extractChmutovMesh d n bound
      zs = [ z | ((_, _, z), _) <- verts ]
      zMin = minimum zs
      zMax = maximum zs
      zSpan = max 1.0e-9 (zMax - zMin)
      colorTree = fromSortedList
        [ (idx, rainbowRgb ((z - zMin) / zSpan))
        | (idx, ((_, _, z), _)) <- zip [0 ..] verts
        ]
      colorOf idx = case lookupTree idx colorTree of
        Just c  -> c
        Nothing -> (1.0, 1.0, 1.0)
      vLines =
        [ "v " ++ show x ++ " " ++ show y ++ " " ++ show z
        | ((x, y, z), _) <- verts
        ]
      vnLines =
        [ "vn " ++ show nx ++ " " ++ show ny ++ " " ++ show nz
        | (_, (nx, ny, nz)) <- verts
        ]
      fLines =
        [ let a = ia + 1
              b = ib + 1
              c = ic + 1
          in "f " ++ show a ++ "//" ++ show a
             ++ " " ++ show b ++ "//" ++ show b
             ++ " " ++ show c ++ "//" ++ show c
        | (ia, ib, ic) <- tris
        ]
      faceColors = concatMap (\(ia, ib, ic) -> [colorOf ia, colorOf ib, colorOf ic]) tris
  writeFile path (unlines (vLines ++ vnLines ++ fLines))
  return faceColors

renderChmutovPanel :: Pt3 -> FilePath -> [(Double, Double, Double)] -> Draw Box2D
renderChmutovPanel camPos objPath faceColors = do
  rawMesh <- meshImport defaultMeshImport objPath
  coloredMesh <- meshSetVertexColors faceColors rawMesh
  let mat = defaultMaterial
        |> withBaseColor white
        |> withSpecular 0.26
        |> withShading Gouraud
        |> (\m -> m { matShininess = 32.0 })
      vp = Viewport 180.0 165.0
      noBorder = defaultTuning { tunPanelBorderWidthPt = 0.0 }
      viewSpec = (defaultView
        |> withCamera (CameraSpec camPos (0.0, 0.0, 0.0) 24.0 Nothing Nothing Nothing)
        |> withLighting (LightingSpec (2.2, 2.0, 2.2) 0.58 0.44))
        { viewTuning = Just noBorder }
  renderScene viewSpec vp (meshNode coloredMesh mat noSilhouette)

buildDemo :: [(Pt3, FilePath, [(Double, Double, Double)])] -> Draw ()
buildDemo specs = do
  panels <- mapM (\(cam, p, cols) -> renderChmutovPanel cam p cols) specs
  let page = hcatSep 36.0 panels
  shipoutPdf "review/chmutov_surface_demo.pdf" Nothing page
  shipoutSvg "review/chmutov_surface_demo.svg" page

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  tmpDir <- getTemporaryDirectory
  let objSpecs =
        [ (4, 34, 1.16, (5.2, 5.2, 2.95), tmpDir </> "mathdraw_chmutov_d4.obj")
        , (6, 44, 1.10, (5.2, 5.2, 3.10), tmpDir </> "mathdraw_chmutov_d6.obj")
        , (8, 54, 1.07, (5.2, 5.2, 3.25), tmpDir </> "mathdraw_chmutov_d8.obj")
        ]
      cleanup = mapM_ (\(_, _, _, _, p) -> removeFile p) objSpecs
  loaded <- mapM (\(d, n, b, cam, p) -> do
    cols <- writeChmutovObj p d n b
    return (cam, p, cols)) objSpecs
  res <- runMathDrawDefault (buildDemo loaded) `finally` cleanup
  case res of
    Right () -> putStrLn "Rendered review/chmutov_surface_demo.pdf and .svg"
    Left err -> do
      putStrLn ("ChmutovSurfaceDemo failed: " ++ show err)
      exitFailure

main :: IO ()
main = renderPreview
