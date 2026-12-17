module Main (main, renderPreview) where

import MathDraw.Plain
import System.Directory (createDirectoryIfMissing)
import System.Environment (getArgs)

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

signedArea2D :: [(Double, Double)] -> Double
signedArea2D pts =
  let edges = zip pts (tail pts ++ [head pts])
  in 0.5 * sum [x0 * y1 - x1 * y0 | ((x0, y0), (x1, y1)) <- edges]

cross2D :: (Double, Double) -> (Double, Double) -> (Double, Double) -> Double
cross2D (ax, ay) (bx, by) (cx, cy) = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax)

pointInTri2D :: (Double, Double) -> (Double, Double) -> (Double, Double) -> (Double, Double) -> Bool
pointInTri2D a b c p =
  let c1 = cross2D a b p
      c2 = cross2D b c p
      c3 = cross2D c a p
  in c1 >= 0.0 && c2 >= 0.0 && c3 >= 0.0

earClip2D :: [(Double, Double)] -> [(Int, Int, Int)]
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

-- Watertight star-shaped radial cone from origin through spherical loop,
-- capped far outside the sphere (radius 4*R) via stereographic ear-clipping.
buildRadialCone :: Bool -> Double -> Pt3 -> [Pt3] -> Draw Mesh3D
buildRadialCone useTwoRings rad oppVert rawLoop =
  let pole = vUnit oppVert
      refAxis = if abs (vDot pole (0.0, 0.0, 1.0)) > 0.9 then (0.0, 1.0, 0.0) else (0.0, 0.0, 1.0)
      e1 = vUnit (vCross refAxis pole)
      e2 = vCross pole e1
      stereo p =
        let q = vUnit p
            denom = 1.0 - vDot q pole
        in (vDot q e1 / denom, vDot q e2 / denom)
      proj0 = map stereo rawLoop
      (loopPts, proj2D) =
        if signedArea2D proj0 >= 0.0
          then (rawLoop, proj0)
          else (reverse rawLoop, reverse proj0)
      n = length loopPts
      rOuter = 4.0 * rad
      outerPts = map (toSphere rOuter) loopPts
      capTris0 = earClip2D proj2D
      vol3 (a, b, c) = vDot a (vCross b c)
      capVol = sum [vol3 (outerPts !! i, outerPts !! j, outerPts !! k) | (i, j, k) <- capTris0]
      (capFaces, sideFaces) =
        if capVol >= 0.0
          then ( [[i + 1, j + 1, k + 1] | (i, j, k) <- capTris0]
               , [[0, ((i + 1) `mod` n) + 1, i + 1] | i <- [0 .. n - 1]]
               )
          else ( [[i + 1, k + 1, j + 1] | (i, j, k) <- capTris0]
               , [[0, i + 1, ((i + 1) `mod` n) + 1] | i <- [0 .. n - 1]]
               )
      -- Split long radial cutter faces in their own planes at 0.875R and 1.125R
      -- to tighten edge AABBs during boolean intersection while preserving geometry.
      ring r = map (vScale (r / 4.0)) outerPts
      band k face = case face of
        [_, aIdx, bIdx] ->
          let i = k * n + aIdx
              j = k * n + bIdx
          in [[i, i + n, j + n], [i, j + n, j]]
        _ -> error "unexpected radial cone side face"
      vertsTwoRing = (0.0, 0.0, 0.0) : (ring 0.875 ++ ring 1.125 ++ outerPts)
      bands = concat [band k face | k <- [0, 1], face <- sideFaces]
      facesTwoRing = sideFaces ++ bands ++ map (map (+ (2 * n))) capFaces
  in if useTwoRings
       then meshPolyhedron vertsTwoRing facesTwoRing
       else meshPolyhedron ((0.0, 0.0, 0.0) : outerPts) (sideFaces ++ capFaces)

buildScene :: Bool -> Pt3 -> Draw Scene3D
buildScene useTwoRings eye = do
  let rad = 3.0
      shellThick = 0.025
      nEdge = 32
      (a, b, c, d) = tetrahedronVerts rad (msPt rad 30.0 20.0)
      loopABD = sphericalEdge rad nEdge a b ++ sphericalEdge rad nEdge b d ++ sphericalEdge rad nEdge d a
      loopABC = sphericalEdge rad nEdge a b ++ sphericalEdge rad nEdge b c ++ sphericalEdge rad nEdge c a
      loopADC = sphericalEdge rad nEdge a d ++ sphericalEdge rad nEdge d c ++ sphericalEdge rad nEdge c a
      loopBCD = sphericalEdge rad nEdge b c ++ sphericalEdge rad nEdge c d ++ sphericalEdge rad nEdge d b
      boolSpec = BoolSpec SolverManifold 35.0

  outerSph <- meshSphere (SphereSpec (0.0, 0.0, 0.0) rad 72 36)
  innerSph <- meshSphere (SphereSpec (0.0, 0.0, 0.0) (rad - shellThick) 56 28)
  shell <- meshBool boolSpec BoolDifference outerSph innerSph

  coneABD <- buildRadialCone useTwoRings rad c loopABD
  coneABC <- buildRadialCone useTwoRings rad d loopABC
  coneADC <- buildRadialCone useTwoRings rad b loopADC
  coneBCD <- buildRadialCone useTwoRings rad a loopBCD

  patchABD <- meshBool boolSpec BoolIntersect shell coneABD
  patchABC <- meshBool boolSpec BoolIntersect shell coneABC
  patchADC <- meshBool boolSpec BoolIntersect shell coneADC
  patchBCD <- meshBool boolSpec BoolIntersect shell coneBCD

  -- Each hollow shell patch contributes two front walls (outer + inner);
  -- alpha = 0.62 gives ~0.86 combined front opacity so back seams show through.
  let patchMat col = (defaultMaterial
        |> withBaseColor (withAlpha 0.62 col)
        |> withShading Gouraud
        |> withSpecular 0.35) { matShininess = 28.0, matCreaseAngleDeg = 40.0 }
      noSil = SilhouetteSpec Nothing Nothing

      seamVis = strokeSolid (rgb 0.08 0.08 0.08) 1.35
      seamHid = Just (strokeSolid (rgb 0.04 0.04 0.04) 0.95)
      edgePairs = [(a, b), (a, c), (a, d), (b, c), (b, d), (c, d)]
      seamCurves =
        [ curveNode (Curve3D (sphericalEdgeClosed (rad + 0.004) nEdge p q) []) seamVis Nothing
        | (p, q) <- edgePairs
        ] ++
        [ curveNode (Curve3D (sphericalEdgeClosed (rad - shellThick - 0.004) nEdge p q) []) seamVis seamHid
        | (p, q) <- edgePairs
        ]

      -- Outer horizon circle shifted slightly toward the orthographic camera
      -- at exact radius rad so it is never HLR-clipped and leaves zero outer gap.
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

renderPreviewWith :: Bool -> Draw ()
renderPreviewWith useTwoRings = do
  let eye = msPt 12.0 30.0 65.0
  scene <- buildScene useTwoRings eye
  let cam = CameraSpec eye (0.0, 0.0, 0.0) 35.0 (Just 3.4) (Just 0.5) (Just 40.0)
      view = defaultView
        |> withCamera cam
        |> withLighting (LightingSpec (vAdd eye (msPt 6.0 (-25.0) 35.0)) 0.35 0.65)
        |> withRender (defaultRender |> withBgColor (Just white))
      vp = Viewport 320.0 320.0
  panel <- renderScene view vp scene
  shipoutPdf "review/luadraw_spherical_regions_shell_demo.pdf" Nothing panel
  shipoutSvg "review/luadraw_spherical_regions_shell_demo.svg" panel

renderPreview :: Draw ()
renderPreview = renderPreviewWith True

main :: IO ()
main = do
  args <- getArgs
  let useTwoRings = "--orig-cutter" `notElem` args
  createDirectoryIfMissing True "review"
  res <- runMathDrawDefault (renderPreviewWith useTwoRings)
  case res of
    Left err -> error (show err)
    Right () -> putStrLn "Wrote review/luadraw_spherical_regions_shell_demo.{pdf,svg}"
