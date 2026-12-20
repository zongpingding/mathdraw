-- Work 12: Normal Sections of the Hyperbolic Paraboloid z = x * y
-- Uses Core.Dual exact normals, tangent plane patch, normal vector, and exact normal sections.
import qualified MathDraw.Core as C
import MathDraw.Core.Dual (Dual)
import MathDraw.Lab

withAlpha :: Double -> C.Color -> C.Color
withAlpha a (C.Color r g b _) = C.Color r g b a

saddleFn :: Dual -> Dual -> (Dual, Dual, Dual)
saddleFn u v = (u, v, u * v)

vAdd :: C.Vec3 -> C.Vec3 -> C.Vec3
vAdd (a, b, c) (d, e, f) = (a + d, b + e, c + f)

vScale :: Double -> C.Vec3 -> C.Vec3
vScale s (a, b, c) = (s * a, s * b, s * c)

vCross :: C.Vec3 -> C.Vec3 -> C.Vec3
vCross (a, b, c) (d, e, f) = (b * f - c * e, c * d - a * f, a * e - b * d)

vUnit :: C.Vec3 -> C.Vec3
vUnit (a, b, c) =
  let l = sqrt (a * a + b * b + c * c)
  in if l > 1.0e-12 then (a / l, b / l, c / l) else (0.0, 0.0, 1.0)

-- Exact normal section curve C_k = Pi_k \cap {z = x * y} through p0.
normalSectionCurve :: C.Pt3 -> C.Vec3 -> C.Vec3 -> C.Curve3D
normalSectionCurve p0@(x0, y0, _) nVec tk =
  let (nx, ny, nz) = nVec
      (tx, ty, _) = tk
      aCoef = nx * ny
      b0 = x0 * ny + y0 * nx - nz
      b1 = tx * ny + ty * nx
      c2 = tx * ty
      evalS s =
        let bVal = b0 + b1 * s
            cVal = c2 * s * s
            disc = bVal * bVal - 4.0 * aCoef * cVal
        in if disc < 0.0
             then Nothing
             else
               let denom = (-bVal) + sqrt disc
                   t = if abs denom < 1.0e-12 then 0.0 else (2.0 * cVal) / denom
                   p@(px, py, pz) = vAdd p0 (vAdd (vScale s tk) (vScale t nVec))
               in if abs px <= 1.0 && abs py <= 1.0 && abs pz <= 1.0
                    then Just p
                    else Nothing
      step = 0.025
      march dir = go step []
        where
          go s acc = case evalS (dir * s) of
            Just pt -> go (s + step) (pt : acc)
            Nothing -> acc
      pts = march (-1.0) ++ [p0] ++ reverse (march 1.0)
  in C.Curve3D pts []

buildNormalSection :: C.Color -> C.Color -> C.Color -> [C.Color] -> Double -> String -> Figure
buildNormalSection surfCol planeCol normCol secCols lineW caption = do
  let surf = paramSurfaceDual saddleFn (-1.0, 1.0) (-1.0, 1.0) (28, 28) (False, False)
      (p0, nVec) = surfacePointNormal saddleFn 0.50 0.42
      e1 = vUnit (1.0, 0.0, 0.42)
      e2 = vCross nVec e1
      angles = [0.0, pi / 4.0, pi / 2.0, 3.0 * pi / 4.0]
      mkSec ang col =
        let tk = vUnit (vAdd (vScale (cos ang) e1) (vScale (sin ang) e2))
            crv = normalSectionCurve p0 nVec tk
            hid = strokeOf (withAlpha 0.28 col) (0.75 * lineW)
        in line3dHidden (strokeOf col lineW) hid crv
      secItems = zipWith mkSec angles secCols
      tPatch = tangentPlanePatch p0 nVec 0.42
      nEnd = vAdd p0 (vScale 0.78 nVec)
      nArrow = arrow3d normCol 1.3 0.045 0.14 (C.Curve3D [p0, nEnd] [])
      surfMat = (matteMaterial surfCol) { C.matTransparency = C.PerSheetGroup }
      planeMat = (matteMaterial planeCol) { C.matTransparency = C.PerSheetGroup }
      cam = cameraFrom (4.2, -3.8, 2.8) (0.0, 0.0, -0.06) 34.0
      vp = C.Viewport 340.0 270.0
  sc <- scene3d $
    [ solid surfMat (silhouetteOutline 0.55) surf
    , solid planeMat (silhouetteOutline 0.45) tPatch
    , nArrow
    , label3d nEnd (6.0, 4.0) normCol "$\\mathbf{n}$"
    , label3d p0 (-10.0, -10.0) inkBlack "$P_0$"
    , titleOverlay2d 340.0 caption
    ] ++ secItems
  render3d (C.ViewSpec cam defaultLighting defaultRender Nothing) vp (pure sc)

figure :: Figure
figure = buildNormalSection
  (withAlpha 0.84 (rgb 0.72 0.84 0.96))
  (withAlpha 0.42 (rgb 0.96 0.84 0.48))
  crimsonRed
  [steelBlue, crimsonRed, forestGreen, warmAmber]
  1.35
  "Normal Sections of z = xy at P0 = (0.50, 0.42)"

textbook :: Figure
textbook = buildNormalSection
  (withAlpha 0.88 (rgb 0.78 0.88 0.98))
  (withAlpha 0.48 (rgb 0.98 0.88 0.54))
  crimsonRed
  [steelBlue, crimsonRed, forestGreen, warmAmber]
  1.60
  "Normal Sections of z = xy (Textbook Style)"

paper :: Figure
paper = buildNormalSection
  (withAlpha 0.82 (rgb 0.86 0.86 0.86))
  (withAlpha 0.36 (rgb 0.72 0.72 0.72))
  inkBlack
  [inkBlack, rgb 0.25 0.25 0.25, rgb 0.45 0.45 0.45, rgb 0.15 0.15 0.15]
  0.95
  "Normal Sections of z = xy (Paper B&W Style)"
