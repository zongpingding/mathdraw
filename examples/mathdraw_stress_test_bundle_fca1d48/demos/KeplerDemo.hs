module KeplerDemo where

import Data.List (foldl')
import MathDraw.Core
import MathDraw.Std.Surfaces
import MathDraw.Std.Spherical

-- Reproduce the source palette, not the separately colorized screenshot.
-- Dimensions are in the original picture units (15 mm).
vAdd, vSub :: Vec3 -> Vec3 -> Vec3
vAdd (x1, y1, z1) (x2, y2, z2) = (x1 + x2, y1 + y2, z1 + z2)
vSub (x1, y1, z1) (x2, y2, z2) = (x1 - x2, y1 - y2, z1 - z2)

vScale :: Double -> Vec3 -> Vec3
vScale s (x, y, z) = (s * x, s * y, s * z)

vNorm :: Vec3 -> Vec3
vNorm (x, y, z) =
  let l = sqrt (x*x + y*y + z*z)
  in (x / l, y / l, z / l)

data ShellMode = Single | TwoColor | DoubleWall deriving Eq

-- Only the double-wall control needs inward-facing frames.
innerFrame :: Double -> Double -> [Pt3] -> [[Int]] -> Draw Geometry3D
innerFrame circumR holeRatio rawVerts faces = do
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
                in reverse q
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

-- Align the standard solids with the poles and azimuths of the source.
-- Each pair gives the pole and a point in the positive XZ half-plane.
orientation :: Platonic -> [Pt3] -> [[Int]] -> (Vec3,Vec3,Vec3)
orientation solid vs faces =
  let cross (a,b,c) (d,e,f) = (b*f-c*e,c*d-a*f,a*e-b*d)
      basis pole meridian =
        let z = vNorm pole
            y = vNorm (cross z meridian)
        in (cross y z,y,z)
  in case solid of
       Tetrahedron -> basis (head vs) (vs !! 1)
       Icosahedron -> basis (head vs) (vs !! 11)
       Dodecahedron ->
         let top = map (vs !!) (head faces)
             (x,y,z) = basis (foldl' vAdd (0,0,0) top) (head top)
         in (vScale (-1) y,x,z)
       _ -> ((1,0,0),(0,1,0),(0,0,1))

edgePen :: StrokeStyle
edgePen = strokeHairline (rgb 0 0 0)

-- PSTricks clamps diffuse intensity at one. Compensate for the renderer's
-- 1.15 highlight headroom so a fully lit Gray8 still produces 80% gray.
highlightLimit :: Double
highlightLimit = 1.15

sourceColor :: Color -> Color
sourceColor (Color r g b alpha) =
  Color (r/highlightLimit) (g/highlightLimit) (b/highlightLimit) alpha

shellMaterial :: ShellMode -> Color -> Color -> MaterialSpec
shellMaterial mode outside inside = defaultMaterial
  { matBaseColor = sourceColor outside
  , matBackColor = if mode == TwoColor then Just (sourceColor inside) else Nothing
  , matSpecular = 0, matShading = Faceted, matCreaseAngleDeg = 45 }

hollowLayer :: ShellMode -> Double -> Double -> Platonic -> Color -> Color -> Draw Scene3D
hollowLayer mode radius ratio solid outside inside = do
  let (raw, faces) = platonicFaces solid 1
      ((a,b,c),(d,e,f),(g,h,i)) = orientation solid raw faces
      rotate (x,y,z) = (a*x+b*y+c*z,d*x+e*y+f*z,g*x+h*y+i*z)
      matrix = [a,d,g,0,b,e,h,0,c,f,i,0,0,0,0,1]
      verts = map rotate raw
      mat = (shellMaterial mode outside inside) { matCreaseAngleDeg = 15 }
      frame m geom = meshNode geom |> material m |> silhouette edgePen
  outer <- hollowFaces solid radius ratio >>= transformMesh matrix
  inner <- if mode == DoubleWall then do
      geom <- innerFrame (0.990*radius) ratio verts faces
      pure (frame mat { matBaseColor = sourceColor inside } geom)
    else pure mempty
  pure (inner <> frame mat outer <> buildHollowMiterLines radius ratio verts faces edgePen)

buildHemisphere :: ShellMode -> Double -> Int -> Int -> Color -> Color -> Draw Scene3D
buildHemisphere mode rad nLat nLon outCol inCol = do
  let mat = (shellMaterial mode outCol inCol) { matMeshEdge = Just (ParameterGrid edgePen) }
      cap fn = paramSurfaceNum fn (0,2*pi) (-pi/2,0) (nLon,nLat) (True,False)
      shell m geom = meshNode geom |> material m |> silhouette edgePen
  outer <- cap (spherePoint rad)
  inside <- if mode == DoubleWall then do
      g <- cap (\u v -> spherePoint (0.988*rad) (-u) v)
      pure (shell mat { matBaseColor = sourceColor inCol } g)
    else pure mempty
  pure (inside <> shell mat outer)

buildScene :: ShellMode -> Draw Diagram2D
buildScene mode = do
  let gray v = rgb v v v
      cap = buildHemisphere mode
      frame = hollowLayer mode
      -- newcube takes side length. Other regular solids take circumradius.
      -- solidaffine scales each opening about the face center.
  layers <- sequence
    [ cap 6     12 36 (gray 0.4) (gray 0.8)
    , frame (3*sqrt 3) 0.9 Cube (gray 0.5) (gray 0.7)
    , cap 3     12 36 (rgb 0 0 1) (rgb 0.8 0.8 1)
    , frame 3   0.9 Tetrahedron (gray 0.4) (gray 0.7)
    , cap 1.5    6 18 (gray 0.5) (gray 0.8)
    , frame 1.3 0.9 Dodecahedron (gray 0.6) (gray 0.8)
    , cap 0.85   6 18 (gray 0.6) (gray 0.9)
    , frame 0.7 0.8 Icosahedron (gray 0.7) (gray 0.8)
    , cap 0.5    6 18 (gray 0.7) white
    , frame 0.4 0.8 Octahedron (gray 0.5) (gray 0.8)
    , cap 0.2    6 18 (gray 0.5) white
    ]
  -- A full newsphere with six intermediate rings has seven latitude intervals.
  sun <- paramSurfaceNum (spherePoint 0.125) (0,2*pi) (-pi/2,pi/2) (18,7) (True,False)
  let sunMat = (shellMaterial mode (rgb 1 1 0) white) { matMeshEdge = Just (ParameterGrid edgePen) }
      globe = meshNode sun |> material sunMat |> silhouette edgePen
      deg x = x*pi/180
      -- Center the asymmetric picture in a symmetric perspective frustum.
      -- Leave space for the projected rim just beyond radius six.
      cam = defaultCamera
        { camEye = spherePoint 50 (deg (-20)) (deg 30)
        , camTarget = (0,0,-0.65)
        , camFovDeg = 360/pi * atan (5.61 / 50) }
      scene = (mconcat layers <> globe)
        |> camera cam
        |> lighting (LightingSpec (spherePoint 1 (deg 15) (deg 45)) 0 (2*highlightLimit))
        |> tuning defaultTuning { tunPanelBorderWidthPt = 0 }
  renderWith defaultRender (viewport (mm 183.6) (mm 168.3)) scene
