module Main (main, renderPreview) where

import qualified Data.IntMap.Strict as IM
import qualified Data.Map.Strict as M
import Control.Exception (finally)
import MathDraw.Plain
import System.Directory (createDirectoryIfMissing, removePathForcibly)

-- Spherical coordinates matching luadraw Ms(r, thetaDeg, phiDeg):
-- theta = azimuth from +X in XY, phi = colatitude from +Z.
msPt :: Double -> Double -> Double -> Pt3
msPt r thetaDeg phiDeg =
  let th = thetaDeg * pi / 180.0
      ph = phiDeg * pi / 180.0
  in (r * sin ph * cos th, r * sin ph * sin th, r * cos ph)

-- Regular tetrahedron inscribed in sphere of radius R with first vertex a0.
tetrahedronVerts :: Double -> Pt3 -> (Pt3, Pt3, Pt3, Pt3)
tetrahedronVerts rad a0 =
  let e3 = vUnit a0
      refAxis = if abs (vDot e3 (0.0, 0.0, 1.0)) > 0.9 then (0.0, 1.0, 0.0) else (0.0, 0.0, 1.0)
      e1 = vUnit (vCross refAxis e3)
      e2 = vCross e3 e1
      zBase = -rad / 3.0
      rBase = rad * sqrt 8.0 / 3.0
      ringPt k =
        let ang = 2.0 * pi * fromIntegral k / 3.0
            radDir = vAdd (vScale (cos ang) e1) (vScale (sin ang) e2)
        in vAdd (vScale zBase e3) (vScale rBase radDir)
  in (a0, ringPt (0 :: Int), ringPt (1 :: Int), ringPt (2 :: Int))

evalCubic :: Pt3 -> Pt3 -> Pt3 -> Pt3 -> Double -> Pt3
evalCubic p0 p1 p2 p3 t =
  let u = 1.0 - t
      b0 = u * u * u
      b1 = 3.0 * u * u * t
      b2 = 3.0 * u * t * t
      b3 = t * t * t
  in vAdd (vAdd (vScale b0 p0) (vScale b1 p1)) (vAdd (vScale b2 p2) (vScale b3 p3))

toSphere :: Double -> Pt3 -> Pt3
toSphere rad p = vScale rad (vUnit p)

-- Antisymmetric spherical S-curve edge from p to q matching luadraw DSregion.
sphericalEdge :: Double -> Int -> Pt3 -> Pt3 -> [Pt3]
sphericalEdge rad nSeg p q =
  let m  = vScale 0.5 (vAdd p q)
      u  = vUnit (vSub q p)
      v  = vCross (vUnit m) u
      p1 = vAdd p (vAdd (vScale 2.0 v) (vScale 0.5 u))
      p2 = vAdd m (vAdd (vScale 2.0 v) (vScale 0.5 u))
      q1 = vSub m (vAdd (vScale 2.0 v) (vScale 0.5 u))
      q2 = vSub q (vAdd (vScale 2.0 v) (vScale 0.5 u))
      ts = [fromIntegral i / fromIntegral nSeg | i <- [0 .. nSeg - 1]]
      s1 = map (toSphere rad . evalCubic p p1 p2 m) ts
      s2 = map (toSphere rad . evalCubic m q1 q2 q) ts
  in s1 ++ s2

sphericalEdgeClosed :: Double -> Int -> Pt3 -> Pt3 -> [Pt3]
sphericalEdgeClosed rad nSeg p q = sphericalEdge rad nSeg p q ++ [q]

signedArea2D :: [Pt2] -> Double
signedArea2D pts =
  let edges = zip pts (tail pts ++ [head pts])
  in 0.5 * sum [x0 * y1 - x1 * y0 | ((x0, y0), (x1, y1)) <- edges]

cross2D :: Pt2 -> Pt2 -> Pt2 -> Double
cross2D (ax, ay) (bx, by) (cx, cy) = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax)

pointInTri2D :: Pt2 -> Pt2 -> Pt2 -> Pt2 -> Bool
pointInTri2D a b c p =
  let c1 = cross2D a b p
      c2 = cross2D b c p
      c3 = cross2D c a p
  in c1 >= 0.0 && c2 >= 0.0 && c3 >= 0.0

pointStrictlyInTri2D :: Pt2 -> Pt2 -> Pt2 -> Pt2 -> Bool
pointStrictlyInTri2D a b c p =
  let c1 = cross2D a b p
      c2 = cross2D b c p
      c3 = cross2D c a p
  in c1 > 1.0e-10 && c2 > 1.0e-10 && c3 > 1.0e-10

distSq2D :: Pt2 -> Pt2 -> Double
distSq2D (ax, ay) (bx, by) = (ax - bx) * (ax - bx) + (ay - by) * (ay - by)

pointToSegDistSq2D :: Pt2 -> Pt2 -> Pt2 -> Double
pointToSegDistSq2D (px, py) (ax, ay) (bx, by) =
  let dx = bx - ax
      dy = by - ay
      l2 = dx * dx + dy * dy
      t0 = if l2 <= 1.0e-12 then 0.0 else ((px - ax) * dx + (py - ay) * dy) / l2
      t  = max 0.0 (min 1.0 t0)
  in distSq2D (px, py) (ax + t * dx, ay + t * dy)

earClip2D :: [Pt2] -> [(Int, Int, Int)]
earClip2D pts = go (zip [0 ..] pts)
  where
    go []        = []
    go [_]       = []
    go [_, _]    = []
    go [a, b, c] = [(fst a, fst b, fst c)]
    go ring =
      case findEar ring of
        Just (tri, rest) -> tri : go rest
        Nothing          -> fanFallback ring

    fanFallback (a : bs) = [(fst a, fst b, fst c) | (b, c) <- zip bs (tail bs)]
    fanFallback []       = []

    findEar ring =
      let n = length ring
          idxs = [0 .. n - 1]
          tryAt i =
            let prev = ring !! ((i + n - 1) `mod` n)
                curr = ring !! i
                next = ring !! ((i + 1) `mod` n)
                (pa, pb, pc) = (snd prev, snd curr, snd next)
                others = [snd (ring !! j) | j <- idxs, j /= i, j /= ((i + n - 1) `mod` n), j /= ((i + 1) `mod` n)]
                isEar = cross2D pa pb pc > 1.0e-12 && not (any (pointInTri2D pa pb pc) others)
            in if isEar
                 then Just ((fst prev, fst curr, fst next), take i ring ++ drop (i + 1) ring)
                 else Nothing
      in firstJust (map tryAt idxs)

    firstJust []             = Nothing
    firstJust (Just x : _)   = Just x
    firstJust (Nothing : xs) = firstJust xs

-- Positive iff d lies strictly inside the circumcircle of CCW triangle (a, b, c).
inCircle2D :: Pt2 -> Pt2 -> Pt2 -> Pt2 -> Bool
inCircle2D (ax, ay) (bx, by) (cx, cy) (dx, dy) =
  let adx = ax - dx
      ady = ay - dy
      bdx = bx - dx
      bdy = by - dy
      cdx = cx - dx
      cdy = cy - dy
      ad2 = adx * adx + ady * ady
      bd2 = bdx * bdx + bdy * bdy
      cd2 = cdx * cdx + cdy * cdy
      det = adx * (bdy * cd2 - bd2 * cdy)
          - ady * (bdx * cd2 - bd2 * cdx)
          + ad2 * (bdx * cdy - bdy * cdx)
  in det > 1.0e-10

edgeKey :: Int -> Int -> (Int, Int)
edgeKey u v = if u < v then (u, v) else (v, u)

-- Insert an interior point into the CCW triangle containing it.
insertInteriorPt :: IM.IntMap Pt2 -> [(Int, Int, Int)] -> Pt2 -> (IM.IntMap Pt2, [(Int, Int, Int)])
insertInteriorPt vm tris p = go [] tris
  where
    go _ [] = (vm, tris)
    go acc (t@(a, b, c) : rest) =
      if pointStrictlyInTri2D (vm IM.! a) (vm IM.! b) (vm IM.! c) p
        then
          let idx = IM.size vm
              vm' = IM.insert idx p vm
              newTris = [(a, b, idx), (b, c, idx), (c, a, idx)]
          in (vm', reverse acc ++ newTris ++ rest)
        else go (t : acc) rest

-- One Lawson Delaunay edge-flip pass over interior edges only (boundary locked).
-- Returns (flippedCount, updatedTriangles) so we can iterate strictly to convergence.
delaunayFlipPass :: IM.IntMap Pt2 -> Int -> [(Int, Int, Int)] -> (Int, [(Int, Int, Int)])
delaunayFlipPass vm nBnd tris0 =
  let indexed = IM.fromList (zip [0 ..] tris0)
      isBnd u v = u < nBnd && v < nBnd && ((u + 1) `mod` nBnd == v || (v + 1) `mod` nBnd == u)
      addTri m (tid, (a, b, c)) =
        let ins k opp mp = M.insertWith (++) k [(tid, opp)] mp
        in ins (edgeKey c a) b (ins (edgeKey b c) a (ins (edgeKey a b) c m))
      adj = foldl addTri M.empty (IM.toList indexed)
      step (tmap, locked, cnt) ((u, v), owners) =
        case owners of
          [(t1, c), (t2, d)]
            | not (isBnd u v) && not (IM.member t1 locked) && not (IM.member t2 locked) ->
              let (a1, b1, c1) = tmap IM.! t1
                  (p, q) =
                    if c1 == c then (a1, b1)
                    else if a1 == c then (b1, c1)
                    else (c1, a1)
                  pp = vm IM.! p
                  pq = vm IM.! q
                  pc = vm IM.! c
                  pd = vm IM.! d
                  convex = cross2D pc pd pq > 1.0e-10 && cross2D pd pc pp > 1.0e-10
              in if convex && inCircle2D pp pq pc pd
                   then
                     let tmap' = IM.insert t1 (p, d, c) (IM.insert t2 (q, c, d) tmap)
                         locked' = IM.insert t1 () (IM.insert t2 () locked)
                     in (tmap', locked', cnt + 1)
                   else (tmap, locked, cnt)
          _ -> (tmap, locked, cnt)
      (finalMap, _, flips) = foldl step (indexed, IM.empty, 0) (M.toList adj)
  in (flips, IM.elems finalMap)

delaunayConverge :: IM.IntMap Pt2 -> Int -> Int -> [(Int, Int, Int)] -> [(Int, Int, Int)]
delaunayConverge _ _ 0 tris = tris
delaunayConverge vm nBnd fuel tris =
  case delaunayFlipPass vm nBnd tris of
    (0, tris') -> tris'
    (_, tris') -> delaunayConverge vm nBnd (fuel - 1) tris'

-- Zero-thickness single-layer spherical patch via stereographic constrained
-- Delaunay triangulation (compact fat triangles, exact boundary, radius R).

formatObjWithAnalyticalNormals :: [Pt3] -> [(Int, Int, Int)] -> String
formatObjWithAnalyticalNormals verts tris =
  unlines (vLines ++ vnLines ++ fLines)
  where
    vLines = ["v " ++ show x ++ " " ++ show y ++ " " ++ show z | (x, y, z) <- verts]
    vnLines =
      [ let (nx, ny, nz) = vUnit p
        in "vn " ++ show nx ++ " " ++ show ny ++ " " ++ show nz
      | p <- verts
      ]
    fLines =
      [ let a = i + 1; b = j + 1; c = k + 1
        in "f " ++ show a ++ "//" ++ show a ++ " " ++ show b ++ "//" ++ show b ++ " " ++ show c ++ "//" ++ show c
      | (i, j, k) <- tris
      ]

writeSphericalPatchObj :: String -> Double -> Pt3 -> [Pt3] -> IO FilePath
writeSphericalPatchObj tag rad oppVert rawLoop = do
  let pole = vUnit oppVert
      refAxis = if abs (vDot pole (0.0, 0.0, 1.0)) > 0.9 then (0.0, 1.0, 0.0) else (0.0, 0.0, 1.0)
      e1 = vUnit (vCross refAxis pole)
      e2 = vCross pole e1
      stereo p =
        let q = vUnit p
            denom = 1.0 - vDot q pole
        in (vDot q e1 / denom, vDot q e2 / denom)
      invStereo (x, y) =
        let s = x * x + y * y
            d = 1.0 + s
            qx = 2.0 * x / d
            qy = 2.0 * y / d
            qz = (s - 1.0) / d
        in vScale rad (vAdd (vAdd (vScale qx e1) (vScale qy e2)) (vScale qz pole))
      proj0 = map stereo rawLoop
      proj2D = if signedArea2D proj0 >= 0.0 then proj0 else reverse proj0
      nBnd = length proj2D
      tris0 = earClip2D proj2D
      vm0 = IM.fromList (zip [0 ..] proj2D)
      bndSegs = zip proj2D (tail proj2D ++ [head proj2D])
      minBndDistSq p = minimum [pointToSegDistSq2D p a b | (a, b) <- bndSegs]
      -- Uniform 2D interior grid inside stereographic domain for compact fat spherical triangles.
      gridStep = 0.065
      gridCoords = [-1.14, -1.14 + gridStep .. 1.14]
      candPts =
        [ (x, y)
        | x <- gridCoords
        , y <- gridCoords
        , minBndDistSq (x, y) > 0.030 * 0.030
        ]
      (vm1, tris1) = foldl (\(vm, ts) p -> insertInteriorPt vm ts p) (vm0, tris0) candPts
      trisDelaunay = delaunayConverge vm1 nBnd (120 :: Int) tris1
      signedVol (i, j, k) =
        let pi' = invStereo (vm1 IM.! i)
            pj' = invStereo (vm1 IM.! j)
            pk' = invStereo (vm1 IM.! k)
        in vDot pi' (vCross pj' pk')
      trisFinal =
        if sum (map signedVol trisDelaunay) >= 0.0
          then trisDelaunay
          else [(i, k, j) | (i, j, k) <- trisDelaunay]
      verts = [invStereo (vm1 IM.! i) | i <- [0 .. IM.size vm1 - 1]]
      objPath = "review/_luadraw_patch_" ++ tag ++ ".obj"
  writeFile objPath (formatObjWithAnalyticalNormals verts trisFinal)
  pure objPath

buildScene :: Pt3 -> Double -> Int -> (Pt3, Pt3, Pt3, Pt3) -> (FilePath, FilePath, FilePath, FilePath) -> Draw Scene3D
buildScene eye rad nEdge (a, b, c, d) (objABD, objABC, objADC, objBCD) = do
  let spec = MeshImportSpec 40.0 False False
  patchABD <- meshImport spec objABD
  patchABC <- meshImport spec objABC
  patchADC <- meshImport spec objADC
  patchBCD <- meshImport spec objBCD

  -- Zero-thickness single-layer shell: alpha = 0.78 gives clean single-wall
  -- translucency so back-side patches and back-side S-curves show through naturally.
  let patchMat col = (defaultMaterial
        |> withBaseColor (withAlpha 0.80 col)
        |> withShading Gouraud
        |> withSpecular 0.35) { matShininess = 28.0, matCreaseAngleDeg = 40.0 }
      noSil = SilhouetteSpec Nothing Nothing

      seamVis = strokeSolid (rgb 0.08 0.08 0.08) 1.35
      seamHid = Just (strokeSolid (rgb 0.04 0.04 0.04) 0.90)
      edgePairs = [(a, b), (a, c), (a, d), (b, c), (b, d), (c, d)]
      seamCurves =
        [ curveNode (Curve3D (sphericalEdgeClosed (rad + 0.004) nEdge p q) []) seamVis seamHid
        | (p, q) <- edgePairs
        ]

      -- Outer horizon circle in the view equatorial plane for a crisp sphere border.
      vz = vUnit eye
      vx = vUnit (vCross (0.0, 0.0, 1.0) vz)
      vy = vCross vz vx
      nHoriz = 160 :: Int
      horizPts =
        [ let ang = 2.0 * pi * fromIntegral i / fromIntegral nHoriz
              rim = vScale rad (vAdd (vScale (cos ang) vx) (vScale (sin ang) vy))
          in vAdd (vScale 0.008 vz) rim
        | i <- [0 .. nHoriz]
        ]
      horizCurve = curveNode (Curve3D horizPts []) seamVis Nothing

      redCol    = rgb 0.80 0.28 0.32
      greenCol  = rgb 0.24 0.62 0.30
      blueCol   = rgb 0.36 0.44 0.86
      yellowCol = rgb 0.72 0.72 0.26

  pure $ mconcat
    ( [ meshNode patchABD (patchMat redCol) noSil
      , meshNode patchABC (patchMat greenCol) noSil
      , meshNode patchADC (patchMat blueCol) noSil
      , meshNode patchBCD (patchMat yellowCol) noSil
      , horizCurve
      ] ++ seamCurves
    )

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  let rad = 3.0
      nEdge = 44
      verts@(a, b, c, d) = tetrahedronVerts rad (msPt rad 30.0 20.0)
      loopABD = sphericalEdge rad nEdge a b ++ sphericalEdge rad nEdge b d ++ sphericalEdge rad nEdge d a
      loopABC = sphericalEdge rad nEdge a b ++ sphericalEdge rad nEdge b c ++ sphericalEdge rad nEdge c a
      loopADC = sphericalEdge rad nEdge a d ++ sphericalEdge rad nEdge d c ++ sphericalEdge rad nEdge c a
      loopBCD = sphericalEdge rad nEdge b c ++ sphericalEdge rad nEdge c d ++ sphericalEdge rad nEdge d b
  objABD <- writeSphericalPatchObj "abd" rad c loopABD
  objABC <- writeSphericalPatchObj "abc" rad d loopABC
  objADC <- writeSphericalPatchObj "adc" rad b loopADC
  objBCD <- writeSphericalPatchObj "bcd" rad a loopBCD
  let cleanup = mapM_ removePathForcibly [objABD, objABC, objADC, objBCD]
      drawAction = do
        let eye = msPt 12.0 30.0 65.0
        scene <- buildScene eye rad nEdge verts (objABD, objABC, objADC, objBCD)
        let cam = CameraSpec eye (0.0, 0.0, 0.0) 35.0 (Just 3.4) (Just 0.5) (Just 40.0)
            view = defaultView
              |> withCamera cam
              |> withLighting (LightingSpec (vAdd eye (msPt 6.0 (-25.0) 35.0)) 0.35 0.65)
              |> withRender (defaultRender |> withBgColor (Just white))
            vp = Viewport 320.0 320.0
        panel <- renderScene view vp scene
        shipoutPdf "review/luadraw_spherical_regions_zero_thick_demo.pdf" Nothing panel
        shipoutSvg "review/luadraw_spherical_regions_zero_thick_demo.svg" panel
  res <- runMathDrawDefault drawAction `finally` cleanup
  case res of
    Left err -> error (show err)
    Right () -> putStrLn "Wrote review/luadraw_spherical_regions_zero_thick_demo.{pdf,svg}"

main :: IO ()
main = renderPreview
