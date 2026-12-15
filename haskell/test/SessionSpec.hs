module Main (main) where

import Control.Exception (bracket)
import Control.Monad (unless, replicateM_)
import qualified Data.ByteString as BS
import MathDraw.Core
import MathDraw.Std.Mol
import System.Directory (getTemporaryDirectory, removeFile)
import System.Exit (die)
import System.IO (hClose, openBinaryTempFile)

sessionChecks :: Draw Bool
sessionChecks = do
  let ball r = sphere defaultSphere { sphRadius = r, sphUSegs = 16, sphVSegs = 8 }
      moved = translate3d (10,0,0) (ball 1)
      inst g = instancedMesh g [(mat4FromPosDirScale (0,0,0) (0,0,1) 1, Nothing)]
      extent ((lo,_,_), (hi,_,_)) = (lo,hi)
  a <- boundingBox moved
  b <- scale3d (1,1,1) moved >>= boundingBox
  c <- projectMeshOntoPlane (planeXY 0) moved >>= boundingBox
  x <- inst (ball 1) >>= scale3d (2,2,2) >>= boundingBox
  y <- inst (ball 2) >>= scale3d (2,2,2) >>= boundingBox
  let axis h = cylinderBetween defaultCylinder (0,0,0) (0,0,h) >>= boundingBox
      checkZ (lo,hi) ((_,_,z),(_,_,zMax)) = abs (lo-z) + abs (hi-zMax) < 1e-8
      bounded u v | u >= 0 && u <= 1 && v >= 0 && v <= 1 = (u,v,0)
                  | otherwise = error "finite difference outside domain"
      image smooth = rasterImage2d (RasterSpec 1 1 RGBA8 (viewport 20 20) smooth) (BS.pack [1,2,3,0])
  up <- axis 3
  down <- axis (-2)
  _ <- paramSurfaceNum bounded (0,1) (0,1) (2,2) (False,False)
  _ <- textLayout "B O" 12 >>= extrudeAsset defaultExtrude 2
  p <- image False
  q <- image False
  r <- image True
  pure (checkZ (0,3) up && checkZ (-2,0) down && p == q && p /= r && a == b && extent a == (9,11) && extent c == (9,11)
        && extent x == (-2,2) && extent y == (-4,4))

mappingChecks :: Draw Bool
mappingChecks = do
  let host = cylinder (CylinderSpec (0,0,0) 1 (-1) 1 24 4 True)
      rect = uvRect (pi - 0.5,pi + 0.5) (-0.5,0.5)
      source = WrapPolygon [(0,0),(1,0),(0,1)] coral
      vp = viewport 160 120
      style = defaultWrapStyle { wrapOpacity = 0.4 }
  ink <- wrapWith host rect defaultWrap style source
  again <- wrapWith host rect defaultWrap style source
  let scene = (meshNode host <> wrappedNode ink) |> camera (orthoCamera (-6,0,0) (0,0,0) 1.25)
      view = UVView defaultRender vp scene
      items = [UVDecal ink]
      observe v = unwrapVisibleUV host vp v items
  flat <- unwrapUVItems host vp items
  seen <- observe view
  cached <- observe view
  resized <- observe (UVView defaultRender (viewport 120 160) scene)
  changed <- observe (UVView defaultRender { curveVisibility = OpaqueOnly, outlineVisibility = HiddenLine } vp scene)
  pure (ink == again && seen == cached && flat /= seen && resized /= seen && changed /= seen)

checkGlb :: IO ()
checkGlb = do
  tmp <- getTemporaryDirectory
  bracket (openBinaryTempFile tmp "mathdraw.glb") (removeFile . fst) $ \(path, file) -> do
    hClose file
    result <- runMathDrawDefault $ do
      shape <- cone defaultCone { coneCenter = (0,0,0), coneBottomRadius = 1, coneTopRadius = 0, coneHeight = 2, coneUSegs = 12, coneVSegs = 1 }
      outputGlb path (meshNode shape)
    either (die . show) pure result
    bytes <- BS.readFile path
    unless (BS.take 8 bytes == BS.pack [103,108,84,70,2,0,0,0] && BS.length bytes > 20)
      (die "Expected a binary glTF 2.0 file")

checkSession :: IO ()
checkSession = do
  result <- runMathDrawDefault ((&&) <$> sessionChecks <*> mappingChecks)
  case result of
    Left err -> die (show err)
    Right ok -> unless ok (die "Geometry or mapping cache regression")

main :: IO ()
main = replicateM_ 2 checkSession >> checkGlb
