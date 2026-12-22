module KeplerDemo where

import Data.List (foldl')
import MathDraw.Plain

-- Reproduce the source palette, not the separately colorized screenshot.
-- Dimensions are in the original picture units (15 mm).

spherePoint :: Double -> Double -> Double -> Pt3
spherePoint r lon lat =
  (r * cos lat * cos lon, r * cos lat * sin lon, r * sin lat)

data Style = Single | TwoColor | DoubleWall deriving (Eq)

data Platonic = Tetrahedron | Cube | Octahedron | Dodecahedron | Icosahedron deriving (Eq)

ensureOutward :: [Pt3] -> [Int] -> [Int]
ensureOutward verts idxs =
  case idxs of
    (i0 : i1 : i2 : _) ->
      let p0 = verts !! i0
          p1 = verts !! i1
          p2 = verts !! i2
          n  = vCross (vSub p1 p0) (vSub p2 p0)
          c  = foldl' vAdd (0.0, 0.0, 0.0) (map (verts !!) idxs)
      in if vDot n c < 0.0 then reverse idxs else idxs
    _ -> idxs

platonicFaces :: Platonic -> Double -> ([Pt3], [[Int]])
platonicFaces solid r =
  let scaleV raw = [vScale r (vUnit p) | p <- raw]
      phi = (1.0 + sqrt 5.0) / 2.0
      icoRaw =
        [ (-1.0,  phi, 0.0), ( 1.0,  phi, 0.0), (-1.0, -phi, 0.0), ( 1.0, -phi, 0.0)
        , ( 0.0, -1.0,  phi), ( 0.0,  1.0,  phi), ( 0.0, -1.0, -phi), ( 0.0,  1.0, -phi)
        , ( phi, 0.0, -1.0), ( phi, 0.0,  1.0), (-phi, 0.0, -1.0), (-phi, 0.0,  1.0)
        ]
      icoFaces =
        [ [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11]
        , [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8]
        , [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9]
        , [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1]
        ]
  in case solid of
       Tetrahedron ->
         let vs = scaleV [(1.0, 1.0, 1.0), (1.0, -1.0, -1.0), (-1.0, 1.0, -1.0), (-1.0, -1.0, 1.0)]
             fs = [[0, 1, 2], [0, 2, 3], [0, 3, 1], [1, 3, 2]]
         in (vs, map (ensureOutward vs) fs)
       Cube ->
         let vs = scaleV
               [ (-1.0, -1.0, -1.0), ( 1.0, -1.0, -1.0), ( 1.0,  1.0, -1.0), (-1.0,  1.0, -1.0)
               , (-1.0, -1.0,  1.0), ( 1.0, -1.0,  1.0), ( 1.0,  1.0,  1.0), (-1.0,  1.0,  1.0)
               ]
             fs =
               [ [0, 3, 2, 1], [4, 5, 6, 7]
               , [0, 1, 5, 4], [2, 3, 7, 6]
               , [0, 4, 7, 3], [1, 2, 6, 5]
               ]
         in (vs, map (ensureOutward vs) fs)
       Octahedron ->
         let vs = scaleV
               [ (1.0, 0.0, 0.0), (-1.0, 0.0, 0.0)
               , (0.0, 1.0, 0.0), (0.0, -1.0, 0.0)
               , (0.0, 0.0, 1.0), (0.0, 0.0, -1.0)
               ]
             fs =
               [ [4, 0, 2], [4, 2, 1], [4, 1, 3], [4, 3, 0]
               , [5, 2, 0], [5, 1, 2], [5, 3, 1], [5, 0, 3]
               ]
         in (vs, map (ensureOutward vs) fs)
       Icosahedron ->
         let vs = scaleV icoRaw
         in (vs, map (ensureOutward vs) icoFaces)
       Dodecahedron ->
         -- Exact dual of the icosahedron: 20 face centroids, 12 pentagonal faces.
         let faceCenter idxs =
               let pts = map (icoRaw !!) idxs
                   s   = foldl' vAdd (0.0, 0.0, 0.0) pts
               in vScale (1.0 / fromIntegral (length idxs)) s
             vs = scaleV (map faceCenter icoFaces)
             -- For each icosahedron vertex, order its 5 incident faces around the vertex normal.
             incident vIdx = [fi | (fi, f) <- zip [0 :: Int ..] icoFaces, vIdx `elem` f]
             orderCycle vIdx fis =
               let z = vUnit (icoRaw !! vIdx)
                   p0 = vs !! head fis
                   x0 = vUnit (vSub p0 (vScale (vDot p0 z) z))
                   y0 = vCross z x0
                   angleOf fi =
                     let p = vs !! fi
                     in atan2 (vDot p y0) (vDot p x0)
                   insertByAng a [] = [a]
                   insertByAng a (b : bs)
                     | angleOf a <= angleOf b = a : b : bs
                     | otherwise              = b : insertByAng a bs
               in foldr insertByAng [] fis
             fs = [ensureOutward vs (orderCycle vi (incident vi)) | vi <- [0 .. 11]]
         in (vs, fs)

-- Build hollow polygonal frame; flipWinding = True produces inward-facing frames.
buildHollowFrame :: Bool -> Double -> Double -> [Pt3] -> [[Int]] -> Draw Mesh3D
buildHollowFrame flipWinding circumR holeRatio rawVerts faces = do
  let verts = [vScale circumR (vUnit p) | p <- rawVerts]
      buildFace (accV, accF) idxs =
        let k = length idxs
            pts = [verts !! i | i <- idxs]
            c = vScale (1.0 / fromIntegral k) (foldl' vAdd (0.0, 0.0, 0.0) pts)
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
  meshPolyhedron defaultPolyhedron allV allF

-- Build miter seam lines (outer-vertex -> inner-hole-vertex) for crisp videsolid corners
buildHollowMiterLines :: Double -> Double -> [Pt3] -> [[Int]] -> StrokeStyle -> Scene3D
buildHollowMiterLines circumR holeRatio rawVerts faces pen =
  let verts = [vScale circumR (vUnit p) | p <- rawVerts]
      faceLines idxs =
        let k = length idxs
            pts = [verts !! i | i <- idxs]
            c = vScale (1.0 / fromIntegral k) (foldl' vAdd (0.0, 0.0, 0.0) pts)
            innerPts = [vAdd c (vScale holeRatio (vSub p c)) | p <- pts]
        in mconcat [seg3d pen Nothing p q | (p, q) <- zip pts innerPts]
  in mconcat (map faceLines faces)

-- Align the standard solids with the poles and azimuths of the source.
-- Each pair gives the pole and a point in the positive XZ half-plane.
orientation :: Platonic -> [Pt3] -> [[Int]] -> (Vec3, Vec3, Vec3)
orientation solid vs faces =
  let basis pole meridian =
        let z = vUnit pole
            y = vUnit (vCross z meridian)
        in (vCross y z, y, z)
  in case solid of
       Tetrahedron -> basis (head vs) (vs !! 1)
       Icosahedron -> basis (head vs) (vs !! 11)
       Dodecahedron ->
         let top = map (vs !!) (head faces)
             (x, y, z) = basis (foldl' vAdd (0.0, 0.0, 0.0) top) (head top)
         in (vScale (-1.0) y, x, z)
       _ -> ((1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0))

edgePen :: StrokeStyle
edgePen = strokeSolid black 0.0

-- PSTricks clamps diffuse intensity at one. Compensate for the renderer's
-- 1.15 highlight headroom so a fully lit Gray8 still produces 80% gray.
highlightLimit :: Double
highlightLimit = 1.15

sourceColor :: Color -> Color
sourceColor (Color r g b alpha) =
  Color (r / highlightLimit) (g / highlightLimit) (b / highlightLimit) alpha

shellMaterial :: Style -> Color -> Color -> MaterialSpec
shellMaterial mode outside inside =
  defaultMaterial { matShininess = 32.0, matCreaseAngleDeg = 45.0 }
    |> withBaseColor (sourceColor outside)
    |> withBackColor (if mode == TwoColor then Just (sourceColor inside) else Nothing)
    |> withSpecular 0.0
    |> withTransparency PerFacet

hollowLayer :: Style -> Double -> Double -> Platonic -> Color -> Color -> Draw Scene3D
hollowLayer mode radius ratio solid outside inside = do
  let (raw, faces) = platonicFaces solid 1.0
      ((a, b, c), (d, e, f), (g, h, i)) = orientation solid raw faces
      rotate (x, y, z) = (a * x + b * y + c * z, d * x + e * y + f * z, g * x + h * y + i * z)
      verts = map rotate raw
      mat = (shellMaterial mode outside inside) { matCreaseAngleDeg = 15.0 }
      frame m geom = meshNode geom m (silSolid edgePen)
  outer <- buildHollowFrame False radius ratio verts faces
  inner <- if mode == DoubleWall then do
      geom <- buildHollowFrame True (0.990 * radius) ratio verts faces
      pure (frame (mat |> withBaseColor (sourceColor inside)) geom)
    else pure mempty
  pure (inner <> frame mat outer <> buildHollowMiterLines radius ratio verts faces edgePen)

spherePatch :: Double -> Bool -> (Double, Double) -> Int -> Int -> Draw Mesh3D
spherePatch rad inward (lat0, lat1) nLon nLat =
  let uVals = [2.0 * pi * fromIntegral i / fromIntegral nLon | i <- [0 .. nLon]]
      vVals = [lat0 + (lat1 - lat0) * fromIntegral j / fromIntegral nLat | j <- [0 .. nLat]]
      lonOf u = if inward then -u else u
      sSign   = if inward then -1.0 else 1.0
      pts  = [spherePoint rad (lonOf u) v | v <- vVals, u <- uVals]
      nrms = [vScale sSign (spherePoint 1.0 (lonOf u) v) | v <- vVals, u <- uVals]
      grid = ParamGridSpec
        { paramUCount    = nLon + 1
        , paramVCount    = nLat + 1
        , paramURange    = (0.0, 2.0 * pi)
        , paramVRange    = (lat0, lat1)
        , paramPoints    = pts
        , paramNormals   = nrms
        , paramUPeriodic = True
        , paramVPeriodic = False
        }
  in meshParamSurface grid

buildHemisphere :: Style -> Double -> Int -> Int -> Color -> Color -> Draw Scene3D
buildHemisphere mode rad nLat nLon outCol inCol = do
  let mat = shellMaterial mode outCol inCol |> withMeshEdge (Just (ParameterGrid edgePen))
      shell m geom = meshNode geom m (silSolid edgePen)
  outer <- spherePatch rad False (-pi / 2.0, 0.0) nLon nLat
  inside <- if mode == DoubleWall then do
      g <- spherePatch (0.988 * rad) True (-pi / 2.0, 0.0) nLon nLat
      pure (shell (mat |> withBaseColor (sourceColor inCol)) g)
    else pure mempty
  pure (inside <> shell mat outer)

buildScene :: Style -> Draw Box2D
buildScene mode = do
  let cap = buildHemisphere mode
      frame = hollowLayer mode
      -- newcube takes side length. Other regular solids take circumradius.
      -- solidaffine scales each opening about the face center.
  layers <- sequence
    [ cap 6.0     12 36 (gray 0.4) (gray 0.8)
    , frame (3.0 * sqrt 3.0) 0.9 Cube (gray 0.5) (gray 0.7)
    , cap 3.0     12 36 (rgb 0.0 0.0 1.0) (rgb 0.8 0.8 1.0)
    , frame 3.0   0.9 Tetrahedron (gray 0.4) (gray 0.7)
    , cap 1.5      6 18 (gray 0.5) (gray 0.8)
    , frame 1.3   0.9 Dodecahedron (gray 0.6) (gray 0.8)
    , cap 0.85     6 18 (gray 0.6) (gray 0.9)
    , frame 0.7   0.8 Icosahedron (gray 0.7) (gray 0.8)
    , cap 0.5      6 18 (gray 0.7) white
    , frame 0.4   0.8 Octahedron (gray 0.5) (gray 0.8)
    , cap 0.2      6 18 (gray 0.5) white
    ]
  -- A full newsphere with six intermediate rings has seven latitude intervals.
  sun <- spherePatch 0.125 False (-pi / 2.0, pi / 2.0) 18 7
  let sunMat = shellMaterial mode (rgb 1.0 1.0 0.0) white |> withMeshEdge (Just (ParameterGrid edgePen))
      globe = meshNode sun sunMat (silSolid edgePen)
      deg x = x * pi / 180.0
      -- Center the asymmetric picture in a symmetric perspective frustum.
      -- Leave space for the projected rim just beyond radius six.
      cam = defaultCamera
        { camEye    = spherePoint 50.0 (deg (-20.0)) (deg 30.0)
        , camTarget = (0.0, 0.0, -0.65)
        , camFovDeg = 360.0 / pi * atan (5.61 / 50.0)
        }
      view =
        defaultView
          |> withCamera cam
          |> withLighting (LightingSpec (spherePoint 1.0 (deg 15.0) (deg 45.0)) 0.0 (2.0 * highlightLimit))
          |> withTuning (Just (defaultTuning { tunPanelBorderWidthPt = 0.0 }))
  renderScene view (Viewport (mm 183.6) (mm 168.3)) (mconcat layers <> globe)
