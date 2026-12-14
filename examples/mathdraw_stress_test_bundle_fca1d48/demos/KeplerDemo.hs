module Main where

import Data.List (foldl')
import MathDraw.Core

-- =========================================================================
-- Kepler's Mysterium Cosmographicum (Keplerienne3.tex — High-Precision v2)
-- Pure MathDraw.Core API (zero internal hacks, zero manual occlusion split):
--   - 6 double-walled lower hemispheres (colored outer + light-gray inner shell)
--   - 5 double-walled hollow Platonic solids (colored outer + light-gray inner)
--   - Faceted yellow Sun globe (R = 0.125, [6, 18]) with exact meridian/parallel grid
--   - Exact-vertex UV quad grid lines (no chord-piercing fragments!)
--   - PDF 0 w hairline strokes (0.0 pt) so lines stay 1-pixel crisp at ANY zoom!
-- =========================================================================

vAdd, vSub :: Vec3 -> Vec3 -> Vec3
vAdd (x1, y1, z1) (x2, y2, z2) = (x1 + x2, y1 + y2, z1 + z2)
vSub (x1, y1, z1) (x2, y2, z2) = (x1 - x2, y1 - y2, z1 - z2)

vScale :: Double -> Vec3 -> Vec3
vScale s (x, y, z) = (s * x, s * y, s * z)

vNorm :: Vec3 -> Vec3
vNorm (x, y, z) =
  let l = max 1.0e-12 (sqrt (x*x + y*y + z*z))
  in (x / l, y / l, z / l)

-- Hairline stroke: 0.0 pt emits PDF `0 w` (1-device-pixel constant-width hairline!)
hairPen :: Color -> StrokeStyle
hairPen c = strokeSolid c 0.0

-- Build a hollow-face polyhedron (PSTricks `videsolid`):
-- `flipWinding = True` builds the inward-facing gray inner lining.
buildHollowPoly :: Bool -> Double -> Double -> [Pt3] -> [[Int]] -> Draw Geometry3D
buildHollowPoly flipWinding circumR holeRatio rawVerts faces = do
  let verts = [vScale circumR (vNorm p) | p <- rawVerts]
      buildFace (accV, accF) idxs =
        let k = length idxs
            pts = [verts !! i | i <- idxs]
            c = vScale (1.0 / fromIntegral k) (foldl' vAdd (0, 0, 0) pts)
            innerPts = [vAdd c (vScale holeRatio (vSub p c)) | p <- pts]
            base = length accV
            newV = accV ++ pts ++ innerPts
            quads =
              [ let next = (i + 1) `mod` k
                    q = [base + i, base + next, base + k + next, base + k + i]
                in if flipWinding then reverse q else q
              | i <- [0 .. k - 1]
              ]
        in (newV, accF ++ quads)
      (allV, allF) = foldl' buildFace ([], []) faces
  polyhedron allV allF

-- Build miter seam lines (outer-vertex -> inner-hole-vertex) for crisp videsolid corners
buildHollowMiterLines :: Double -> Double -> [Pt3] -> [[Int]] -> StrokeStyle -> Scene3D
buildHollowMiterLines circumR holeRatio rawVerts faces pen =
  let verts = [vScale circumR (vNorm p) | p <- rawVerts]
      faceLines idxs =
        let k = length idxs
            pts = [verts !! i | i <- idxs]
            c = vScale (1.0 / fromIntegral k) (foldl' vAdd (0, 0, 0) pts)
            innerPts = [vAdd c (vScale holeRatio (vSub p c)) | p <- pts]
        in [ stroke3d pen Nothing (Curve3DData [p, q] []) | (p, q) <- zip pts innerPts ]
  in foldl' (<>) mempty (concatMap faceLines faces)

-- Build double-walled hollow Platonic solid (colored exterior + light-gray interior)
buildDoubleHollowPoly :: Double -> Double -> [Pt3] -> [[Int]] -> Color -> Color -> Draw Scene3D
buildDoubleHollowPoly circumR holeRatio rawVerts faces outCol inCol = do
  outerG <- buildHollowPoly False circumR holeRatio rawVerts faces
  innerG <- buildHollowPoly True  (circumR * 0.990) holeRatio rawVerts faces
  let edgePen = hairPen (rgb 0.04 0.04 0.05)
      outMat  = defaultMat { matBaseColor = outCol, matSpecular = 0.08, matShading = Faceted, matCreaseAngleDeg = 15.0 }
      inMat   = defaultMat { matBaseColor = inCol,  matSpecular = 0.04, matShading = Faceted, matCreaseAngleDeg = 15.0 }
      -- Slight radial offset (+0.002 / -0.002) for miter lines so they never hit coplanar hlr.rs spin
      outMiters = buildHollowMiterLines (circumR * 1.002) holeRatio rawVerts faces edgePen
      inMiters  = buildHollowMiterLines (circumR * 0.988) holeRatio rawVerts faces edgePen
  pure $ (meshNode outerG |> material outMat |> silhouette edgePen)
      <> (meshNode innerG |> material inMat  |> silhouette edgePen)
      <> outMiters
      <> inMiters

-- 1. Cube (6 quad faces, outward CCW)
cubeVerts :: [Pt3]
cubeVerts =
  [ (-1, -1, -1), ( 1, -1, -1), ( 1,  1, -1), (-1,  1, -1)
  , (-1, -1,  1), ( 1, -1,  1), ( 1,  1,  1), (-1,  1,  1)
  ]
cubeFaces :: [[Int]]
cubeFaces =
  [ [0, 3, 2, 1], [4, 5, 6, 7]
  , [0, 1, 5, 4], [2, 3, 7, 6]
  , [1, 2, 6, 5], [3, 0, 4, 7]
  ]

-- 2. Regular Tetrahedron (apex pointing straight up along +Z)
tetVerts :: [Pt3]
tetVerts =
  let zBot = -1.0 / 3.0
      rBot = sqrt (8.0 / 9.0)
      a0   = pi / 6.0
  in [ (0.0, 0.0, 1.0)
     , (rBot * cos a0,                 rBot * sin a0,                 zBot)
     , (rBot * cos (a0 + 2.0*pi/3.0),  rBot * sin (a0 + 2.0*pi/3.0),  zBot)
     , (rBot * cos (a0 + 4.0*pi/3.0),  rBot * sin (a0 + 4.0*pi/3.0),  zBot)
     ]
tetFaces :: [[Int]]
tetFaces = [[0, 1, 2], [0, 2, 3], [0, 3, 1], [1, 3, 2]]

-- 3. Regular Octahedron
octVerts :: [Pt3]
octVerts = [(1,0,0), (-1,0,0), (0,1,0), (0,-1,0), (0,0,1), (0,0,-1)]
octFaces :: [[Int]]
octFaces =
  [ [4, 0, 2], [4, 2, 1], [4, 1, 3], [4, 3, 0]
  , [5, 2, 0], [5, 1, 2], [5, 3, 1], [5, 0, 3]
  ]

-- 4. Regular Icosahedron
icoVerts :: [Pt3]
icoVerts =
  let phi = (1.0 + sqrt 5.0) / 2.0
  in [ (-1,  phi, 0), ( 1,  phi, 0), (-1, -phi, 0), ( 1, -phi, 0)
     , ( 0, -1,  phi), ( 0,  1,  phi), ( 0, -1, -phi), ( 0,  1, -phi)
     , ( phi, 0, -1), ( phi, 0,  1), (-phi, 0, -1), (-phi, 0,  1)
     ]
icoFaces :: [[Int]]
icoFaces =
  [ [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11]
  , [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8]
  , [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9]
  , [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1]
  ]

-- 5. Regular Dodecahedron (dual of icosahedron)
dodVerts :: [Pt3]
dodVerts =
  [ vNorm (foldl' vAdd (0, 0, 0) [icoVerts !! i | i <- f])
  | f <- icoFaces
  ]

dodFaces :: [[Int]]
dodFaces =
  [ let v = vNorm (icoVerts !! vi)
        inc = [fi | (fi, f) <- zip [0..] icoFaces, vi `elem` f]
        ref = if abs (let (_,_,z) = v in z) < 0.9 then (0,0,1) else (1,0,0)
        cross3 (a1,a2,a3) (b1,b2,b3) = (a2*b3-a3*b2, a3*b1-a1*b3, a1*b2-a2*b1)
        dot3   (a1,a2,a3) (b1,b2,b3) = a1*b1 + a2*b2 + a3*b3
        e1 = vNorm (cross3 ref v)
        e2 = cross3 v e1
        ang fi =
          let d = vSub (dodVerts !! fi) v
          in atan2 (dot3 d e2) (dot3 d e1)
        insertByA x [] = [x]
        insertByA x (y:ys) = if ang x <= ang y then x : y : ys else y : insertByA x ys
    in foldr insertByA [] inc
  | vi <- [0 .. 11]
  ]

-- Exact-vertex UV grid curves on a sphere of radius `rGrid` (matching `nLon x nLat` vertices!)
-- Sampling at the EXACT same (nLon, nLat) vertices ensures every chord is strictly parallel
-- to the faceted mesh edges — zero chord-piercing fragments!
sphereGridCurves :: Double -> Double -> Double -> Int -> Int -> StrokeStyle -> Scene3D
sphereGridCurves rGrid lat0 lat1 nLat nLon pen =
  let ptAt u v = (rGrid * cos v * cos u, rGrid * cos v * sin u, rGrid * sin v)
      poly pts = stroke3d pen Nothing (Curve3DData pts [])
      uVals = [2.0 * pi * fromIntegral i / fromIntegral nLon | i <- [0 .. nLon]]
      vVals = [lat0 + (lat1 - lat0) * fromIntegral j / fromIntegral nLat | j <- [0 .. nLat]]
      latLines = [ poly [ptAt u lat | u <- uVals] | lat <- drop 1 vVals ]
      lonLines = [ poly [ptAt lon v | v <- vVals] | lon <- take nLon uVals ]
  in foldl' (<>) mempty (latLines ++ lonLines)

-- Double-walled lower hemisphere bowl:
--   Outer shell at `rad` (outCol) + Inner shell at `rad * 0.988` (inCol, reversed winding)
--   + Exact-vertex hairline UV grid on both outer (`1.001*rad`) and inner (`0.987*rad`) faces.
buildHemisphere :: Double -> Int -> Int -> Color -> Color -> Draw Scene3D
buildHemisphere rad nLat nLon outCol inCol = do
  let lat0 = -pi / 2.0 + 0.02
      lat1 = 0.0
      rInShell = rad * 0.988
      ptOut u v = (rad * cos v * cos u, rad * cos v * sin u, rad * sin v)
      -- Negate u so surface normal points INWARD (facing interior light & camera!)
      ptIn  u v = (rInShell * cos v * cos (-u), rInShell * cos v * sin (-u), rInShell * sin v)

  outerMesh <- paramSurfaceNum ptOut (0.0, 2.0 * pi) (lat0, lat1) (nLon, nLat) (False, False)
  innerMesh <- paramSurfaceNum ptIn  (0.0, 2.0 * pi) (lat0, lat1) (nLon, nLat) (False, False)

  let outMat = defaultMat
        { matBaseColor      = outCol
        , matSpecular       = 0.08
        , matShininess      = 16.0
        , matShading        = Faceted
        , matCreaseAngleDeg = 45.0
        }
      inMat = defaultMat
        { matBaseColor      = inCol
        , matSpecular       = 0.03
        , matShininess      = 8.0
        , matShading        = Faceted
        , matCreaseAngleDeg = 45.0
        }
      edgePen = hairPen (rgb 0.04 0.04 0.05)

  pure $ (meshNode outerMesh |> material outMat |> silhouette edgePen)
      <> (meshNode innerMesh |> material inMat  |> silhouette edgePen)
      <> sphereGridCurves (rad * 1.001)      lat0 lat1 nLat nLon edgePen
      <> sphereGridCurves (rInShell * 0.998) lat0 lat1 nLat nLon edgePen

-- Faceted full Sun sphere (R = 0.125, [6, 18]) with exact-vertex meridian/parallel hairlines
buildSunSphere :: Double -> Int -> Int -> Color -> Draw Scene3D
buildSunSphere rad nLat nLon col = do
  let lat0 = -pi / 2.0 + 0.02
      lat1 =  pi / 2.0 - 0.02
      ptFn u v = (rad * cos v * cos u, rad * cos v * sin u, rad * sin v)
  mesh <- paramSurfaceNum ptFn (0.0, 2.0 * pi) (lat0, lat1) (nLon, nLat) (False, False)
  let mat = defaultMat
        { matBaseColor      = col
        , matSpecular       = 0.12
        , matShading        = Faceted
        , matCreaseAngleDeg = 45.0
        }
      edgePen = hairPen (rgb 0.04 0.04 0.05)
  pure $ (meshNode mesh |> material mat |> silhouette edgePen)
      <> sphereGridCurves (rad * 1.003) lat0 lat1 nLat nLon edgePen

buildScene :: Draw ()
buildScene = do
  let gray7 = rgb 0.72 0.72 0.74
      gray8 = rgb 0.80 0.80 0.82
      gray9 = rgb 0.88 0.88 0.90
      white = rgb 0.96 0.96 0.97

  -- 6 Nested Double-Walled Lower Hemispheres matching Keplerienne3.tex
  sph1 <- buildHemisphere 6.0  12 36 (rgb 0.58 0.90 0.22) gray8
  sph2 <- buildHemisphere 3.0  12 36 (rgb 0.16 0.80 0.42) gray8
  sph3 <- buildHemisphere 1.5   6 18 (rgb 0.22 0.80 0.58) gray8
  sph4 <- buildHemisphere 0.85  6 18 (rgb 0.22 0.78 0.68) gray9
  sph5 <- buildHemisphere 0.50  6 18 (rgb 0.24 0.74 0.72) white
  sph6 <- buildHemisphere 0.20  6 18 (rgb 0.26 0.36 0.84) white

  -- 5 Nested Double-Walled Hollow Platonic Solids (colored exterior + gray interior)
  cubNode <- buildDoubleHollowPoly (6.0 * 0.90) 0.84 cubeVerts cubeFaces (rgb 0.26 0.42 0.84) gray7
  tetNode <- buildDoubleHollowPoly (3.0 * 0.90) 0.80 tetVerts  tetFaces  (rgb 0.18 0.58 0.72) gray7
  dodNode <- buildDoubleHollowPoly (1.3 * 0.90) 0.78 dodVerts  dodFaces  (rgb 0.30 0.82 0.86) gray8
  icoNode <- buildDoubleHollowPoly (0.7 * 0.80) 0.74 icoVerts  icoFaces  (rgb 0.40 0.86 0.56) gray8
  octNode <- buildDoubleHollowPoly (0.4 * 0.80) 0.74 octVerts  octFaces  (rgb 0.46 0.82 0.22) gray8

  -- Central Yellow Faceted Sun Globe (R = 0.125, [6, 18] matching Keplerienne3.tex)
  sunNode <- buildSunSphere 0.125 6 18 (rgb 1.00 0.92 0.12)

  let cam = defaultCamera
        { camEye    = (40.69, -14.81, 25.00)
        , camTarget = (0.0, 0.0, -0.45)
        , camFovDeg = 13.4
        }

      scene =
        ( sph1 <> cubNode <> sph2 <> tetNode <> sph3 <> dodNode
        <> sph4 <> icoNode <> sph5 <> octNode <> sph6 <> sunNode
        )
        |> camera cam
        |> lighting (LightingSpec (0.683, 0.183, 0.707) 0.20 0.80)
        |> tuning (defaultTuning { tunPanelBorderWidthPt = 0.0 })

  diag <- renderWith defaultRenderOptions (viewport (mm 160) (mm 136)) scene
  outputPdf "/tmp/kepler_repro.pdf" diag

main :: IO ()
main = do
  res <- runMathDrawDefault buildScene
  case res of
    Left err -> putStrLn ("ERROR: " ++ show err)
    Right () -> putStrLn "Rendered /tmp/kepler_repro.pdf"
