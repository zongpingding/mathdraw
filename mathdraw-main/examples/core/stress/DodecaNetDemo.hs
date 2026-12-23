module DodecaNetDemo
  ( buildNetPage
  , renderAnimFrames
  , packageAnim
  ) where

import Control.Monad (void)
import Data.List (foldl', isPrefixOf, nub, sortBy)
import Data.Ord (comparing)
import MathDraw.Core
import MathDraw.Core.Tuning
import System.Directory (copyFile)
import System.Exit (ExitCode (..), die)
import System.FilePath ((</>), (<.>))
import System.Process (CreateProcess (..), proc, readCreateProcessWithExitCode)
import Text.Printf (printf)

-- =========================================================================
-- Regular Dodecahedron Unfolding Net & 70-Frame Animation Stress Demo
-- Pure MathDraw.Core v3 implementation (measureScene + meshPolyhedron +
-- renderScene + withScope), zero MathDraw.Plain dependency.
-- =========================================================================

mm :: Double -> Double
mm x = x * (72.0 / 25.4)

rgb :: Double -> Double -> Double -> Color
rgb r g b = Color r g b 1.0

vAdd, vSub, vCross :: Vec3 -> Vec3 -> Vec3
vAdd (x1, y1, z1) (x2, y2, z2) = (x1 + x2, y1 + y2, z1 + z2)
vSub (x1, y1, z1) (x2, y2, z2) = (x1 - x2, y1 - y2, z1 - z2)
vCross (x1, y1, z1) (x2, y2, z2) =
  (y1 * z2 - z1 * y2, z1 * x2 - x1 * z2, x1 * y2 - y1 * x2)

vScale :: Double -> Vec3 -> Vec3
vScale s (x, y, z) = (s * x, s * y, s * z)

vDot :: Vec3 -> Vec3 -> Double
vDot (x1, y1, z1) (x2, y2, z2) = x1 * x2 + y1 * y2 + z1 * z2

vNorm :: Vec3 -> Double
vNorm v = sqrt (vDot v v)

vUnit :: Vec3 -> Vec3
vUnit v =
  let n = vNorm v
  in if n <= 1.0e-12 then (0.0, 0.0, 0.0) else vScale (1.0 / n) v

matIdentity :: Mat4
matIdentity =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , 0.0, 0.0, 0.0, 1.0
  ]

matTranslate :: Vec3 -> Mat4
matTranslate (tx, ty, tz) =
  [ 1.0, 0.0, 0.0, 0.0
  , 0.0, 1.0, 0.0, 0.0
  , 0.0, 0.0, 1.0, 0.0
  , tx,  ty,  tz,  1.0
  ]

matRotateZ :: Double -> Mat4
matRotateZ a =
  let c = cos a
      s = sin a
  in [ c,   s,   0.0, 0.0
     , -s,  c,   0.0, 0.0
     , 0.0, 0.0, 1.0, 0.0
     , 0.0, 0.0, 0.0, 1.0
     ]

matRotateAxis :: Vec3 -> Double -> Mat4
matRotateAxis axis a =
  let n = vNorm axis
  in if n <= 1.0e-12
       then matIdentity
       else
         let (ux, uy, uz) = vScale (1.0 / n) axis
             c = cos a
             s = sin a
             t = 1.0 - c
         in [ t * ux * ux + c,      t * ux * uy + s * uz, t * ux * uz - s * uy, 0.0
            , t * ux * uy - s * uz, t * uy * uy + c,      t * uy * uz + s * ux, 0.0
            , t * ux * uz + s * uy, t * uy * uz - s * ux, t * uz * uz + c,      0.0
            , 0.0,                  0.0,                  0.0,                  1.0
            ]

matMul :: Mat4 -> Mat4 -> Mat4
matMul a b =
  [ sum [ (a !! (k * 4 + r)) * (b !! (c * 4 + k)) | k <- [0 .. 3] ]
  | c <- [0 .. 3]
  , r <- [0 .. 3]
  ]

matApplyPt :: Mat4 -> Pt3 -> Pt3
matApplyPt m (x, y, z) =
  ( (m !! 0) * x + (m !! 4) * y + (m !! 8)  * z + (m !! 12)
  , (m !! 1) * x + (m !! 5) * y + (m !! 9)  * z + (m !! 13)
  , (m !! 2) * x + (m !! 6) * y + (m !! 10) * z + (m !! 14)
  )

data Hinge = Hinge
  { hParent :: Int
  , hChild  :: Int
  , hPivot  :: Pt3
  , hAxis   :: Vec3
  , hAngle  :: Double
  }

dodecaVerts :: [Pt3]
dodecaVerts =
  let phi = (1.0 + sqrt 5.0) * 0.5
      psi = 1.0 / phi
      invR = 1.0 / sqrt 3.0
      sc (x, y, z) = (x * invR, y * invR, z * invR)
      cube = [(sx, sy, sz) | sx <- [-1.0, 1.0], sy <- [-1.0, 1.0], sz <- [-1.0, 1.0]]
      yz = [(0.0, sy * psi, sz * phi) | sy <- [-1.0, 1.0], sz <- [-1.0, 1.0]]
      xz = [(sx * phi, 0.0, sz * psi) | sx <- [-1.0, 1.0], sz <- [-1.0, 1.0]]
      xy = [(sx * psi, sy * phi, 0.0) | sx <- [-1.0, 1.0], sy <- [-1.0, 1.0]]
  in map sc (cube ++ yz ++ xz ++ xy)

faceBasis :: Vec3 -> (Vec3, Vec3)
faceBasis n =
  let ref = if abs (vDot n (0.0, 0.0, 1.0)) < 0.9 then (0.0, 0.0, 1.0) else (0.0, 1.0, 0.0)
      u = vUnit (vCross ref n)
      v = vCross n u
  in (u, v)

dodecaFaces :: [[Int]]
dodecaFaces =
  let phi = (1.0 + sqrt 5.0) * 0.5
      centers =
        [(0.0, sy * phi, sz) | sy <- [1.0, -1.0], sz <- [1.0, -1.0]]
        ++ [(sx, 0.0, sz * phi) | sx <- [1.0, -1.0], sz <- [1.0, -1.0]]
        ++ [(sx * phi, sy, 0.0) | sx <- [1.0, -1.0], sy <- [1.0, -1.0]]
      indexed = zip [0 :: Int ..] dodecaVerts
      mkFace c =
        let n = vUnit c
            (u, v) = faceBasis n
            top5 = take 5 (sortBy (comparing (\(_, p) -> negate (vDot p n))) indexed)
            cen = vScale 0.2 (foldl' vAdd (0.0, 0.0, 0.0) (map snd top5))
            ang (_, p) =
              let d = vSub p cen
              in atan2 (vDot d v) (vDot d u)
        in map fst (sortBy (comparing ang) top5)
  in map mkFace centers

faceNormal :: [Int] -> Vec3
faceNormal idxs =
  let pts = map (dodecaVerts !!) idxs
      cen = vScale (1.0 / fromIntegral (length pts)) (foldl' vAdd (0.0, 0.0, 0.0) pts)
  in vUnit cen

faceEdges :: [Int] -> [(Int, Int)]
faceEdges [] = []
faceEdges xs = zip xs (tail xs ++ [head xs])

canonEdge :: (Int, Int) -> (Int, Int)
canonEdge (a, b) = if a < b then (a, b) else (b, a)

buildUnfoldTree :: [[Int]] -> [Hinge]
buildUnfoldTree faces = go [0] [0] []
  where
    nFaces = length faces
    normals = map faceNormal faces
    edgeSets = map (map canonEdge . faceEdges) faces
    sharedEdge fi fj =
      [ e | e <- edgeSets !! fi, e `elem` (edgeSets !! fj) ]
    go [] _ acc = reverse acc
    go (p : q) visited acc =
      let neighbors =
            [ (c, head es)
            | c <- [0 .. nFaces - 1]
            , not (c `elem` visited)
            , let es = sharedEdge p c
            , not (null es)
            ]
          mkHinge (c, (u, v)) =
            let pu = dodecaVerts !! u
                pv = dodecaVerts !! v
                axis = vUnit (vSub pv pu)
                np = normals !! p
                nc = normals !! c
                ang = atan2 (vDot axis (vCross nc np)) (vDot nc np)
            in Hinge p c pu axis ang
          newVisited = visited ++ map fst neighbors
          newHinges = map mkHinge neighbors
      in go (q ++ map fst neighbors) newVisited (reverse newHinges ++ acc)

faceTransforms :: [Hinge] -> Double -> Mat4 -> [Mat4]
faceTransforms hinges t rootXf =
  let step acc h =
        let mPar = case lookup (hParent h) acc of
              Just m  -> m
              Nothing -> rootXf
            a = hPivot h
            rot = matTranslate a
                  `matMul` matRotateAxis (hAxis h) (t * hAngle h)
                  `matMul` matTranslate (vScale (-1.0) a)
        in acc ++ [(hChild h, mPar `matMul` rot)]
      pairs = foldl' step [(0, rootXf)] hinges
  in [ case lookup i pairs of
         Just m  -> m
         Nothing -> rootXf
     | i <- [0 .. length dodecaFaces - 1]
     ]

buildFaceMeshes :: Draw [Mesh3D]
buildFaceMeshes =
  mapM (\idxs -> meshPolyhedron (map (dodecaVerts !!) idxs) [[0, 1, 2, 3, 4]]) dodecaFaces

poseScene :: [Mesh3D] -> [Hinge] -> Double -> Double -> Scene3D
poseScene meshes hinges t rotZ =
  let rootXf = matRotateZ rotZ
      xfs = faceTransforms hinges t rootXf
      mat = MaterialSpec
        { matBaseColor      = rgb 0.72 0.19 0.24
        , matBackColor      = Just (rgb 0.94 0.89 0.78)
        , matSpecular       = 0.16
        , matShininess      = 24.0
        , matCreaseAngleDeg = 20.0
        , matCelBands       = Nothing
        , matMeshEdge       = Nothing
        , matTransparency   = PerFacet
        , matShading        = Faceted
        }
      sil = SilhouetteSpec (Just (StrokeStyle (rgb 0.88 0.68 0.18) 0.85 [] JoinRound CapRound 4)) Nothing
      nodes = [ MeshNode m xf mat sil | (xf, m) <- zip xfs meshes ]
  in Scene3D nodes [] [] [] [] []

-- Compact Core-only orthographic multi-frame fitter using Core.measureScene.
fitOrthoFrames :: Double -> Viewport -> CameraSpec -> (CameraSpec -> Draw [Maybe SceneMeasure]) -> Draw CameraSpec
fitOrthoFrames marginPt (Viewport vw vh) cam0 measure = go (0 :: Int) cam0
  where
    availW = max 1.0 (vw - 2.0 * marginPt)
    availH = max 1.0 (vh - 2.0 * marginPt)
    unionM [] = Nothing
    unionM (x : xs) = Just (foldl' mergeM x xs)
    mergeM a b = SceneMeasure
      { smInkMin = (min (fst (smInkMin a)) (fst (smInkMin b)), min (snd (smInkMin a)) (snd (smInkMin b)))
      , smInkMax = (max (fst (smInkMax a)) (fst (smInkMax b)), max (snd (smInkMax a)) (snd (smInkMax b)))
      , smDepthRange = (min (fst (smDepthRange a)) (fst (smDepthRange b)), max (snd (smDepthRange a)) (snd (smDepthRange b)))
      , smBehindCamera = smBehindCamera a || smBehindCamera b
      }
    camBasis cam =
      let fwd = vUnit (vSub (camTarget cam) (camEye cam))
          upRef = if abs (vDot fwd (0.0, 0.0, 1.0)) > 0.995 then (0.0, 1.0, 0.0) else (0.0, 0.0, 1.0)
          rgt = vUnit (vCross fwd upRef)
          up = vCross rgt fwd
      in (rgt, up)
    go iter cam
      | iter >= 6 = pure cam
      | otherwise = do
          ms <- measure cam
          case unionM [ m | Just m <- ms ] of
            Nothing -> pure cam
            Just sm ->
              let (x0, y0) = smInkMin sm
                  (x1, y1) = smInkMax sm
                  (z0, z1) = smDepthRange sm
                  hh = case camOrthoHalfHeight cam of
                    Just h  -> h
                    Nothing -> 2.0
                  inkW = max 1.0e-6 (x1 - x0)
                  inkH = max 1.0e-6 (y1 - y0)
                  cxPt = 0.5 * (x0 + x1)
                  cyPt = 0.5 * (y0 + y1)
                  ratio = max (inkW / availW) (inkH / availH)
                  (rgt, up) = camBasis cam
                  hw = hh * (vw / max 1.0e-9 vh)
                  dxW = ((cxPt - 0.5 * vw) / (0.5 * vw)) * hw
                  dyW = ((cyPt - 0.5 * vh) / (0.5 * vh)) * hh
                  shift = vAdd (vScale dxW rgt) (vScale dyW up)
                  spanZ = max 0.5 (z1 - z0)
                  camClip c = c { camNear = Just (z0 - 0.25 * spanZ), camFar = Just (z1 + 0.25 * spanZ) }
                  camNext = camClip (cam
                    { camEye = vAdd (camEye cam) shift
                    , camTarget = vAdd (camTarget cam) shift
                    , camOrthoHalfHeight = Just (max 1.0e-4 (hh * ratio))
                    })
              in if abs (ratio - 1.0) < 0.004 && abs (cxPt - 0.5 * vw) < 0.5 && abs (cyPt - 0.5 * vh) < 0.5
                   then pure (camClip cam)
                   else go (iter + 1) camNext

buildNetOverlay :: [Hinge] -> Viewport -> Draw Box2D
buildNetOverlay hinges vp@(Viewport vw vh) = do
  let xfs = faceTransforms hinges 1.0 matIdentity
      n0 = faceNormal (head dodecaFaces)
      pts0 = map (dodecaVerts !!) (head dodecaFaces)
      p0 = vScale 0.2 (foldl' vAdd (0.0, 0.0, 0.0) pts0)
      (u0, v0) = faceBasis n0
      proj2 p =
        let d = vSub p p0
        in (vDot d u0, vDot d v0)
      polys2 =
        [ map (proj2 . matApplyPt xf . (dodecaVerts !!)) idxs
        | (xf, idxs) <- zip xfs dodecaFaces
        ]
      allPts = concat polys2
      minX = minimum (map fst allPts)
      maxX = maximum (map fst allPts)
      minY = minimum (map snd allPts)
      maxY = maximum (map snd allPts)
      pad = 14.0
      sc = min ((vw - 2.0 * pad) / max 1.0e-6 (maxX - minX))
               ((vh - 2.0 * pad) / max 1.0e-6 (maxY - minY))
      ox = 0.5 * vw - 0.5 * sc * (minX + maxX)
      oy = 0.5 * vh - 0.5 * sc * (minY + maxY)
      toPt (x, y) = (ox + sc * x, oy + sc * y)
      screenPolys = map (map toPt) polys2

      hingePairs = [ (hParent h, hChild h) | h <- hinges ]
      isHingeFacePair fi fj =
        (fi, fj) `elem` hingePairs || (fj, fi) `elem` hingePairs

      edgeMap =
        [ (fi, canonEdge e, (toPt (proj2 (matApplyPt (xfs !! fi) (dodecaVerts !! a))),
                             toPt (proj2 (matApplyPt (xfs !! fi) (dodecaVerts !! b)))))
        | (fi, idxs) <- zip [0 ..] dodecaFaces
        , e@(a, b) <- faceEdges idxs
        ]
      edgeOwners ce = [ fi | (fi, ce', _) <- edgeMap, ce' == ce ]
      isHingeEdge ce =
        case nub (edgeOwners ce) of
          [f1, f2] -> isHingeFacePair f1 f2
          _        -> False

      hingeSegs =
        [ seg
        | h <- hinges
        , let pId = hParent h
              cId = hChild h
              shared = [ ce | (fi, ce, _) <- edgeMap, fi == pId, ce `elem` [ ce2 | (fj, ce2, _) <- edgeMap, fj == cId ] ]
        , ce <- take 1 shared
        , (fi, ce', seg) <- edgeMap
        , fi == pId && ce' == ce
        ]
      cutSegs = [ seg | (_, ce, seg) <- edgeMap, not (isHingeEdge ce) ]

      polyCmds [] = []
      polyCmds (p : ps) = MoveTo p : map LineTo ps ++ [ClosePath]
      fillItems = [ Path2DItem (polyCmds poly) (Just (rgb 0.96 0.93 0.87)) FillNonZero Nothing | poly <- screenPolys ]
      creaseStroke = StrokeStyle (rgb 0.22 0.38 0.64) 0.75 [3.5, 2.5] JoinRound CapRound 4
      cutStroke = StrokeStyle (rgb 0.11 0.14 0.19) 1.05 [] JoinRound CapRound 4
      creaseItems = [ Path2DItem [MoveTo a, LineTo b] Nothing FillNonZero (Just creaseStroke) | (a, b) <- hingeSegs ]
      cutItems = [ Path2DItem [MoveTo a, LineTo b] Nothing FillNonZero (Just cutStroke) | (a, b) <- cutSegs ]
      txtSpec = TextSpec (FontSpec BundledFont 0 []) (ShapingSpec [] Nothing Nothing Nothing) 10

  labelAssets <- mapM (\i -> shapeText (txtSpec { textSizePt = 9.0 }) (show i) >>= assetGlyphRun (rgb 0.22 0.24 0.28))
                      [0 .. length dodecaFaces - 1]
  let stamps =
        [ let (aw, ah) = assetSizePt ast
              cx = sum (map fst poly) / 5.0
              cy = sum (map snd poly) / 5.0
          in StampedAsset2D (cx - 0.5 * aw) (cy - 0.5 * ah) aw ah ast Nothing
        | (poly, ast) <- zip screenPolys labelAssets
        ]
      layer = Overlay2DLayer Nothing FillNonZero 1.0 (map OverlayPath (fillItems ++ creaseItems ++ cutItems) ++ map OverlayStamp stamps)
  renderOverlay vp layer

buildNetPage :: Draw Box2D
buildNetPage = do
  let hinges = buildUnfoldTree dodecaFaces
  meshes <- buildFaceMeshes
  netPanel <- buildNetOverlay hinges (Viewport (mm 180.0) (mm 102.0))
  let stripVp = Viewport (mm 42.75) (mm 42.75)
      ts = [0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0]
      scenes = [ poseScene meshes hinges t (0.35 * t) | t <- ts ]
      baseCam = CameraSpec (3.2, -4.6, 3.0) (0.0, 0.0, 0.0) 35.0 (Just 2.0) Nothing Nothing
  fittedCam <- fitOrthoFrames 8.0 stripVp baseCam (\cam -> mapM (measureScene cam stripVp) scenes)
  let view = ViewSpec fittedCam (LightingSpec (0.7, -0.6, 1.4) 0.42 0.58)
                      (RenderSpec HiddenLine OpaqueOnly Nothing Nothing) Nothing
  stripPanels <- mapM (renderScene view stripVp) scenes
  let intersperseX [] = []
      intersperseX [x] = [x]
      intersperseX (x : xs) = x : strutX (mm 3.0) : intersperseX xs
  pure (vcat [netPanel, strutY (mm 4.0), hcat (intersperseX stripPanels)])

dodecaAnimFrames :: Int
dodecaAnimFrames = 70

renderAnimFrames :: FilePath -> String -> Draw ()
renderAnimFrames tmpDir fmt = do
  let hinges = buildUnfoldTree dodecaFaces
      vp = Viewport 240.0 240.0
  meshes <- buildFaceMeshes
  let frames =
        [ let t = fromIntegral (min k (dodecaAnimFrames - k)) / 35.0
              rotZ = 2.0 * pi * fromIntegral k / fromIntegral dodecaAnimFrames
          in poseScene meshes hinges t rotZ
        | k <- [0 .. dodecaAnimFrames - 1]
        ]
      baseCam = CameraSpec (4.0, -4.2, 3.0) (0.0, 0.0, 0.0) 35.0 (Just 2.0) Nothing Nothing
  prepared <- prepareScene (poseScene meshes hinges 0 0)
  let updates sc = zipWith (\ident node -> NodeUpdate ident (Just (nodeTransform node)) Nothing)
                    (preparedMeshNodes prepared) (sceneMeshes sc)
      changes = map updates frames
  fittedCam <- fitOrthoFrames 12.0 vp baseCam (\cam -> mapM (measurePreparedFrame prepared cam vp) changes)
  let tun = TuningSpec 0.0025 0.012 1.0e-4 0.004 0.0015 0.0004 41.4 0.35 420 0.18 0.0
      view = ViewSpec fittedCam (LightingSpec (0.7, -0.6, 1.4) 0.42 0.58)
                      (RenderSpec HiddenLine OpaqueOnly Nothing Nothing) (Just tun)
      exportFrame (k, update) = withScope ReleaseAll $ do
        panel <- renderPreparedFrame prepared view vp update
        let path = tmpDir </> printf "frame-%03d" k <.> fmt
        if fmt == "svg"
          then shipoutSvg path panel
          else void (shipoutPdf path (PdfSpec PdfOutlines Nothing) panel)
  mapM_ exportFrame (zip [0 :: Int ..] changes)

packageAnim :: FilePath -> String -> FilePath -> IO ()
packageAnim tmpDir "pdf" outPath = do
  let texSrc = unlines
        [ "\\documentclass{article}"
        , "\\usepackage{graphicx,animate}"
        , "\\pagestyle{empty}"
        , "\\begin{document}"
        , "\\setbox0=\\hbox{\\animategraphics[controls,loop]{20}{frame-}{000}{069}}%"
        , "\\pdfpagewidth=\\wd0"
        , "\\pdfpageheight=\\ht0"
        , "\\pdfhorigin=0pt"
        , "\\pdfvorigin=0pt"
        , "\\shipout\\box0"
        , "\\end{document}"
        ]
      texFile = tmpDir </> "animate.tex"
      runPass = do
        let cp = (proc "pdflatex"
                    [ "-interaction=nonstopmode"
                    , "-halt-on-error"
                    , "-no-shell-escape"
                    , "animate.tex"
                    ]) { cwd = Just tmpDir }
        (ec, out, err) <- readCreateProcessWithExitCode cp ""
        case ec of
          ExitSuccess -> pure ()
          ExitFailure code ->
            die ("pdflatex animate failed (exit " ++ show code ++ "):\n" ++ out ++ err)
  writeFile texFile texSrc
  runPass
  runPass
  copyFile (tmpDir </> "animate.pdf") outPath
packageAnim tmpDir "svg" outPath = do
  raws <- mapM (\k -> readFile (tmpDir </> printf "frame-%03d.svg" k)) [0 .. dodecaAnimFrames - 1]
  case raws of
    [] -> die "no SVG frames rendered"
    (firstSvg : _) -> do
      let openTag = extractSvgOpen firstSvg
          durSec = fromIntegral dodecaAnimFrames / 20.0 :: Double
          groups =
            [ wrapSvgFrame k dodecaAnimFrames durSec (prefixSvgIds (printf "f%03d_" k) (extractSvgInner s))
            | (k, s) <- zip [0 :: Int ..] raws
            ]
      writeFile outPath (openTag ++ "\n" ++ concat groups ++ "</svg>\n")
packageAnim _ fmt _ = die ("unsupported animation format: " ++ fmt)

extractSvgOpen :: String -> String
extractSvgOpen s =
  case findSub "<svg" s of
    Nothing -> "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 240 240\">"
    Just rest -> takeWhile (/= '>') rest ++ ">"

extractSvgInner :: String -> String
extractSvgInner s =
  case findSub "<svg" s of
    Nothing -> ""
    Just rest -> stripClosingSvg (drop 1 (dropWhile (/= '>') rest))

stripClosingSvg :: String -> String
stripClosingSvg s =
  case findLastSub "</svg>" s of
    Just prefix -> prefix
    Nothing     -> s

findSub :: String -> String -> Maybe String
findSub _ [] = Nothing
findSub needle str@(_ : xs)
  | needle `isPrefixOf` str = Just str
  | otherwise = findSub needle xs

findLastSub :: String -> String -> Maybe String
findLastSub needle s = go Nothing [] s
  where
    go best _ [] = best
    go best acc str@(c : xs)
      | needle `isPrefixOf` str = go (Just (reverse acc)) (c : acc) xs
      | otherwise = go best (c : acc) xs

prefixSvgIds :: String -> String -> String
prefixSvgIds pfx =
  replaceAll "id=\"" ("id=\"" ++ pfx)
  . replaceAll "url(#" ("url(#" ++ pfx)
  . replaceAll "xlink:href=\"#" ("xlink:href=\"#" ++ pfx)
  . replaceAll "href=\"#" ("href=\"#" ++ pfx)

replaceAll :: String -> String -> String -> String
replaceAll _ _ [] = []
replaceAll pat rep str@(c : xs)
  | pat `isPrefixOf` str = rep ++ replaceAll pat rep (drop (length pat) str)
  | otherwise = c : replaceAll pat rep xs

wrapSvgFrame :: Int -> Int -> Double -> String -> String
wrapSvgFrame k n durSec body =
  let initDisp = if k == 0 then "inline" else "none"
      vals = concat
        [ (if i > 0 then ";" else "") ++ (if i == k then "inline" else "none")
        | i <- [0 .. n - 1]
        ]
      anim :: String
      anim = printf
        "<animate attributeName=\"display\" values=\"%s\" dur=\"%.2fs\" calcMode=\"discrete\" repeatCount=\"indefinite\"/>"
        vals durSec
  in printf "<g id=\"frame_%03d\" display=\"%s\">%s%s</g>\n" k initDisp anim body
