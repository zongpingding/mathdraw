module CylinderGeodesicsDemo (buildScene) where

import MathDraw.Plain

-- Rounded rectangle path (CCW) for even-odd framing mask.
roundedRectCCW :: Double -> Double -> Double -> Double -> Double -> [PathCmd]
roundedRectCCW x0 y0 w h r =
  let x1 = x0 + w
      y1 = y0 + h
      k  = 0.5522847498307936 * r
  in [ MoveTo (x0 + r, y0)
     , LineTo (x1 - r, y0)
     , CubicTo (x1 - r + k, y0) (x1, y0 + r - k) (x1, y0 + r)
     , LineTo (x1, y1 - r)
     , CubicTo (x1, y1 - r + k) (x1 - r + k, y1) (x1 - r, y1)
     , LineTo (x0 + r, y1)
     , CubicTo (x0 + r - k, y1) (x0, y1 - r + k) (x0, y1 - r)
     , LineTo (x0, y0 + r)
     , CubicTo (x0, y0 + r - k) (x0 + r - k, y0) (x0 + r, y0)
     , ClosePath
     ]

-- Outer viewport rectangle (CW) + inner rounded card (CCW) using FillEvenOdd.
frameMaskOverlay :: Double -> Double -> Double -> Double -> Overlay2DLayer
frameMaskOverlay w h pad rad =
  let outerCW =
        [ MoveTo (0, 0)
        , LineTo (0, h)
        , LineTo (w, h)
        , LineTo (w, 0)
        , ClosePath
        ]
      innerCCW = roundedRectCCW pad pad (w - 2 * pad) (h - 2 * pad) rad
      item = Path2DItem (outerCW ++ innerCCW) (Just (rgb 0.06 0.06 0.07)) FillEvenOdd Nothing
  in overlayFromPaths [item]

circleProfile :: Double -> Int -> Profile2D
circleProfile r n = ClosedProfile
  [ (r * cos a, r * sin a)
  | i <- [0 .. n - 1]
  , let a = 2.0 * pi * fromIntegral i / fromIntegral n
  ]

helixCurve :: Double -> Double -> Double -> Double -> Int -> Double -> Curve3D
helixCurve rad phi0 z0 z1 turns gamma =
  let nSegs = max 72 (48 * turns)
      dz    = z1 - z0
      dPhi  = 2.0 * pi * fromIntegral turns
      eps   = 1.0e-4
      pos t =
        let phi = phi0 + dPhi * t
            z   = z0 + dz * (t ** gamma)
        in (rad * cos phi, rad * sin phi, z)
      tanAt t =
        let tA = max 0.0 (t - eps)
            tB = min 1.0 (t + eps)
            (xA, yA, zA) = pos tA
            (xB, yB, zB) = pos tB
            dx = xB - xA
            dy = yB - yA
            dz' = zB - zA
            len = sqrt (dx * dx + dy * dy + dz' * dz')
        in if len > 1.0e-12 then (dx / len, dy / len, dz' / len) else (0, 0, 1)
      ts = [fromIntegral i / fromIntegral nSegs | i <- [0 .. nSegs]]
  in Curve3D (map pos ts) (map tanAt ts)

straightCurve :: Double -> Double -> Double -> Double -> Curve3D
straightCurve rad phi0 z0 z1 =
  let nSegs = 40
      x = rad * cos phi0
      y = rad * sin phi0
      pts = [ (x, y, z0 + (z1 - z0) * fromIntegral i / fromIntegral nSegs)
            | i <- [0 .. nSegs]
            ]
  in Curve3D pts (replicate (nSegs + 1) (0, 0, 1))

glossyMat :: Color -> Double -> Double -> MaterialSpec
glossyMat col specAmt shin =
  defaultMaterial
    { matBaseColor      = col
    , matSpecular       = specAmt
    , matShininess      = shin
    , matCreaseAngleDeg = 180.0
    , matShading        = Gouraud
    }

buildScene :: Draw Box2D
buildScene = do
  let rCyl = 0.68
      zMin = -3.05
      zMax =  3.05
      phi0 = -2.28
      zP   = -1.80
      zQ   =  1.78
      pPos = ((rCyl + 0.07) * cos phi0, (rCyl + 0.07) * sin phi0, zP)
      qPos = ((rCyl + 0.07) * cos phi0, (rCyl + 0.07) * sin phi0, zQ)

  -- Translucent blue glass open cylinder with crisp vertical specular highlight
  cyl <- meshCylinder defaultCylinder
    { cylRadius = rCyl
    , cylZMin   = zMin
    , cylZMax   = zMax
    , cylUSegs  = 144
    , cylVSegs  = 24
    , cylCapped = False
    }
  let glassMat = defaultMaterial
        { matBaseColor      = rgba 0.13 0.39 0.60 0.44
        , matBackColor      = Just (rgba 0.09 0.27 0.45 0.44)
        , matSpecular       = 1.00
        , matShininess      = 108.0
        , matCreaseAngleDeg = 180.0
        , matTransparency   = PerFacet
        , matShading        = Gouraud
        }

  -- Straight vertical geodesic (k = 0)
  let rodR = 0.058
  rodMesh <- meshSweep defaultSweep (circleProfile rodR 16)
               (straightCurve (rCyl + rodR + 0.010) phi0 zP zQ)
  let rodMat = glossyMat (rgb 0.79 0.56 0.88) 0.58 32.0

  -- Helical geodesics (k = 1..8) with pastel palette and upper coil packing
  let specs :: [(Int, Double, Double, Color)]
      specs =
        [ (1, 0.052, 0.88, rgb 0.81 0.57 0.89) -- lilac purple
        , (2, 0.046, 0.78, rgb 0.74 0.89 0.71) -- mint green
        , (3, 0.042, 0.66, rgb 0.96 0.91 0.68) -- butter yellow
        , (4, 0.038, 0.54, rgb 0.95 0.75 0.63) -- warm peach
        , (5, 0.034, 0.44, rgb 0.95 0.70 0.73) -- coral pink
        , (6, 0.030, 0.36, rgb 0.93 0.69 0.79) -- rose pink
        , (7, 0.027, 0.30, rgb 0.91 0.68 0.84) -- soft lavender
        , (8, 0.024, 0.25, rgb 0.93 0.74 0.83) -- pale blush
        ]
  helixNodes <- mapM (\(k, tr, gam, col) -> do
    let rPath = rCyl + tr + 0.003 * fromIntegral k
    m <- meshSweep defaultSweep (circleProfile tr 12) (helixCurve rPath phi0 zP zQ k gam)
    pure (meshNode m (glossyMat col 0.48 26.0) noSilhouette)
    ) specs

  -- Glossy endpoint spheres P (bottom white) and Q (top purple)
  sphP <- meshSphere defaultSphere { sphCenter = pPos, sphRadius = 0.22, sphUSegs = 48, sphVSegs = 24 }
  sphQ <- meshSphere defaultSphere { sphCenter = qPos, sphRadius = 0.17, sphUSegs = 48, sphVSegs = 24 }
  let pMat = glossyMat (rgb 0.97 0.96 0.98) 0.78 40.0
      qMat = glossyMat (rgb 0.77 0.54 0.86) 0.78 40.0

  let cam = defaultCamera
        { camEye    = (0.0, -16.8, 1.25)
        , camTarget = (0.0,   0.0, 0.0)
        , camFovDeg = 27.0
        }
      lit = LightingSpec (0.68, -0.70, 0.20) 0.40 0.60
      ren = defaultRender { bgColor = Just (rgb 0.545 0.545 0.55) }
      vw  = defaultView { viewCamera = cam, viewLighting = lit, viewRender = ren }
      scene = mconcat
        ( [ meshNode cyl glassMat noSilhouette
          , meshNode rodMesh rodMat noSilhouette
          , meshNode sphP pMat noSilhouette
          , meshNode sphQ qMat noSilhouette
          , overlayNode (frameMaskOverlay 360.0 360.0 16.0 22.0)
          ] ++ helixNodes
        )
  renderScene vw (Viewport 360.0 360.0) scene
