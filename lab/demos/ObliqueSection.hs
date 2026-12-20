-- Work 05: Oblique sphere section with contrasting halves, normal vector, intersection curve,
-- plus a non-intersecting plane verifying Core's empty-half contract (no fake error).
module ObliqueSection
  ( figure
  , missPlane
  ) where

import qualified MathDraw.Core as C
import MathDraw.Lab

unitNormal :: C.Vec3
unitNormal =
  let (nx, ny, nz) = (0.72, 0.42, 0.90)
      l = sqrt (nx * nx + ny * ny + nz * nz)
  in (nx / l, ny / l, nz / l)

planePoint :: C.Pt3
planePoint = (0.0, 0.0, 0.20)

obliquePlane :: C.Plane3D
obliquePlane = planeFromNormalPoint unitNormal planePoint

sphereRadius :: Double
sphereRadius = 1.25

-- Analytical intersection circle between sphere (center 0, radius R) and obliquePlane.
sectionCircle :: C.Curve3D
sectionCircle =
  let (nx, ny, nz) = unitNormal
      (_, _, _, d) = obliquePlane
      dist = negate d
      c = (dist * nx, dist * ny, dist * nz)
      r = sqrt (max 0.0 (sphereRadius * sphereRadius - dist * dist))
      (ax, ay, az) = (-ny, nx, 0.0)
      al = sqrt (ax * ax + ay * ay + az * az)
      (e1x, e1y, e1z) = (ax / al, ay / al, az / al)
      (e2x, e2y, e2z) =
        ( ny * e1z - nz * e1y
        , nz * e1x - nx * e1z
        , nx * e1y - ny * e1x
        )
      pt t =
        let ct = cos t
            st = sin t
            (cx, cy, cz) = c
        in ( cx + r * (ct * e1x + st * e2x)
           , cy + r * (ct * e1y + st * e2y)
           , cz + r * (ct * e1z + st * e2z)
           )
  in curve3d pt (0.0, 2.0 * pi) 96

-- Extend normal arrow well beyond the lifted upper hemisphere so the shaft and cone tip are clear.
normalArrow :: C.Curve3D
normalArrow =
  let (nx, ny, nz) = unitNormal
      (_, _, _, d) = obliquePlane
      dist = negate d
      p0 = (dist * nx, dist * ny, dist * nz)
      p1 = ((dist + 2.05) * nx, (dist + 2.05) * ny, (dist + 2.05) * nz)
  in C.Curve3D [p0, p1] [unitNormal, unitNormal]

panelView :: C.ViewSpec
panelView = defaultView (5.2, -5.8, 3.0) (0.15, 0.0, 0.18)

panelVp :: C.Viewport
panelVp = C.Viewport 245.0 250.0

obliquePanel :: Figure
obliquePanel =
  withSplit defaultSplitSpec (planeCutter obliquePlane) (sphere sphereRadius) $ \negHalf posHalf ->
    let (nx, ny, nz) = unitNormal
        (_, _, _, d) = obliquePlane
        dist = negate d
        shiftNeg = translate3d (-0.16 * nx, -0.16 * ny, -0.16 * nz)
        shiftPos = translate3d ( 0.22 * nx,  0.22 * ny,  0.22 * nz)
        tipPt = ((dist + 2.15) * nx, (dist + 2.15) * ny, (dist + 2.15) * nz)
    in scene3d
         [ solidAt shiftNeg (glossyMaterial steelBlue) (silhouetteOutline 0.55) negHalf
         , solidAt shiftPos (glossyMaterial warmAmber) (silhouetteOutline 0.55) posHalf
         , line3dHidden (strokeOf crimsonRed 1.45) (dashedStroke crimsonRed 0.9 [3.0, 2.5]) sectionCircle
         , arrow3d crimsonRed 1.5 0.08 0.24 normalArrow
         , label3d tipPt (6.0, -4.0) crimsonRed "$\\mathbf{n}$"
         , titleOverlay2d 245.0 "Oblique Cut & Section Circle"
         ]
         |> render3d panelView panelVp

-- Non-intersecting plane z = 2.6 outside sphere of radius 1.25.
-- Must succeed cleanly under Core's empty-half contract without a fake error.
missPlane :: Figure
missPlane =
  withSplit defaultSplitSpec (planeCutter (planeZ 2.6)) (sphere sphereRadius) $ \negHalf posHalf ->
    let planeRing = curve3d (\t -> (1.30 * cos t, 1.30 * sin t, 1.65)) (0.0, 2.0 * pi) 72
    in scene3d
         [ solid (glossyMaterial forestGreen) (silhouetteOutline 0.55) negHalf
         , solidAt (translate3d (0.0, 0.0, 0.3)) (matteMaterial warmAmber) (silhouetteOutline 0.55) posHalf
         , line3d (dashedStroke slateGray 0.9 [3.5, 2.5]) planeRing
         , label3d (0.95, 0.95, 1.80) (6.0, -6.0) slateGray "$z = 2.6$"
         , titleOverlay2d 245.0 "Miss Plane (Empty +Half OK)"
         ]
         |> render3d panelView panelVp

figure :: Figure
figure = hstackSepM 12.0 [obliquePanel, missPlane]
