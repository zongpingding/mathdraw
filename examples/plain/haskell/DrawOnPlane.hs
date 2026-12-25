-- MathDraw recreation of LuaDraw's draw_on_plane example.
-- Each Plane maps mathematical (u,v) into 3D, then the shared parallel
-- projection maps that point into a native MathDraw vector overlay.
module Main (main, renderPreview) where

import Control.Monad (forM)
import System.Directory (createDirectoryIfMissing, doesFileExist)
import System.Process (readProcess)
import MathDraw.Plain
import System.Environment (lookupEnv)
import System.Exit (die)

data Plane = Plane { at3 :: Pt2 -> Pt3, uMin :: Double, uMax :: Double, uAxis :: Double }

leftFace, topFace, frontFace, rightFace :: Plane
leftFace  = Plane (\(u,v) -> (u,-5,v)) (-5) 5 0
topFace   = Plane (\(u,v) -> (-v,u,5)) (-5) 5 0
frontFace = Plane (\(u,v) -> (5,-v,u)) (-5) 5 0
rightFace = Plane (\(u,v) -> (-v,5,10-u)) 5 15 10

-- One calibrated oblique/parallel projection, shared by all four planes.
project :: Pt3 -> Pt2
project (x,y,z) =
  (0.5 * (539.5 - 30.6*x + 52.9*y), 0.5 * (1050 - (484.5 + 26.5*x + 15.1*y - 52.9*z)))

on :: Plane -> Pt2 -> Pt2
on p = project . at3 p

plus, minus :: Pt2 -> Pt2 -> Pt2
plus (a,b) (c,d) = (a+c,b+d)
minus (a,b) (c,d) = (a-c,b-d)

times :: Double -> Pt2 -> Pt2
times k (a,b) = (k*a,k*b)

unit :: Pt2 -> Pt2
unit v@(x,y) = times (1 / sqrt (x*x+y*y)) v

polygon :: [Pt2] -> [PathCmd]
polygon [] = []
polygon (p:ps) = MoveTo p : map LineTo ps ++ [ClosePath]

fill :: Color -> [PathCmd] -> Path2DItem
fill c p = Path2DItem p (Just c) FillNonZero Nothing

stroke :: Color -> Double -> [PathCmd] -> Path2DItem
stroke c w p = Path2DItem p Nothing FillNonZero (Just (strokeSolid c w))

segment :: Color -> Double -> Pt2 -> Pt2 -> Path2DItem
segment c w a b = stroke c w [MoveTo a, LineTo b]

edge :: Color -> Double -> Pt3 -> Pt3 -> Path2DItem
edge c w a b = segment c w (project a) (project b)

face :: Color -> [Pt3] -> Path2DItem
face c = fill c . polygon . map project

localLine :: Plane -> Color -> Double -> Pt2 -> Pt2 -> Path2DItem
localLine p c w a b = segment c w (on p a) (on p b)

axisInk, gridInk, redInk, farRed, farInk, borderInk :: Color
axisInk = rgb 0.045 0.056 0.055
gridInk = rgba 0.31 0.35 0.35 0.60
redInk = rgb 0.89 0.115 0.13
farRed = withAlpha 0.39 redInk
farInk = rgba 0.16 0.21 0.21 0.64
borderInk = rgb 0.14 0.17 0.17

grid :: Plane -> [Path2DItem]
grid p =
  [localLine p gridInk 0.55 (u,-5) (u,5) | u <- [uMin p+1 .. uMax p-1], u /= uAxis p]
  ++ [localLine p gridInk 0.55 (uMin p,v) (uMax p,v) | v <- [-4..4], v /= 0]

arrow :: Color -> Pt2 -> Pt2 -> Path2DItem
arrow c from tip = fill c (polygon [tip, base `plus` wing, notch, base `minus` wing])
  where
    d@(dx,dy) = unit (tip `minus` from)
    base = tip `minus` times 7 d
    notch = tip `minus` times 4.9 d
    wing = times 2.35 (-dy,dx)

axes :: Plane -> Color -> Bool -> Bool -> [Path2DItem]
axes p c showUArrow showVArrow =
  [localLine p c 0.8 (uMin p,0) (uMax p,0), localLine p c 0.8 (uAxis p,-5) (uAxis p,5)]
  ++ [localLine p c 0.65 (u,-0.16) (u,0.16) | u <- [uMin p+1 .. uMax p-1], u /= uAxis p]
  ++ [localLine p c 0.65 (uAxis p-0.16,v) (uAxis p+0.16,v) | v <- [-4..4], v /= 0]
  ++ [arrow c (on p (uMin p,0)) (on p (uMax p,0)) | showUArrow]
  ++ [arrow c (on p (uAxis p,-5)) (on p (uAxis p,5)) | showVArrow]

sine :: Plane -> Color -> Path2DItem
sine p c = stroke c 1.6 (MoveTo (on p (uMin p, f (uMin p))) : zipWith spanCurve xs (drop 1 xs))
  where
    xs = [uMin p, uMin p+0.25 .. uMax p]
    f u = 2*sin u
    slope u = 2*cos u
    spanCurve a b = let h = (b-a)/3 in
      CubicTo (on p (a+h, f a+h*slope a)) (on p (b-h, f b-h*slope b)) (on p (b,f b))

disc :: Plane -> Path2DItem
disc = discWithOpacity 0.30 0.43

discWithOpacity :: Double -> Double -> Plane -> Path2DItem
discWithOpacity fillAlpha edgeAlpha p = Path2DItem path (Just (rgba 0.46 0.76 0.49 fillAlpha)) FillNonZero
  (Just (strokeSolid (rgba 0.27 0.61 0.36 edgeAlpha) 0.69))
  where
    k = 3 * (4*(sqrt 2-1)/3)
    q a b = on p (a,b)
    path = [ MoveTo (q 3 0), CubicTo (q 3 k) (q k 3) (q 0 3)
           , CubicTo (q (-k) 3) (q (-3) k) (q (-3) 0)
           , CubicTo (q (-3) (-k)) (q (-k) (-3)) (q 0 (-3))
           , CubicTo (q k (-3)) (q 3 (-k)) (q 3 0), ClosePath ]

type Basis = (Pt2, Pt2)

upright, topLetters, rightULetters, rightVLetters, leftLetters :: Basis
upright       = ((1,0),(0,1))
topLetters    = (unit (52.9,-15.1), unit (24,27))
rightULetters = ((0,-1),(1,0))
rightVLetters = (unit (30.6,26.5),(-0.18,0.98))
leftLetters   = (unit (-30.6,-26.5),(-0.07,1))

mapGlyph :: (Pt2 -> Pt2) -> PathCmd -> PathCmd
mapGlyph m path = case path of
  MoveTo a -> MoveTo (m a)
  LineTo a -> LineTo (m a)
  CubicTo a b c -> CubicTo (m a) (m b) (m c)
  QuadTo a b -> QuadTo (m a) (m b)
  ClosePath -> ClosePath
  ArcTo _ _ _ _ _ _ -> error "a font outline cannot contain an SVG endpoint arc"

data Caption = Caption Pt2 Basis Double Color String

drawCaption :: FontSpec -> Caption -> Draw [Path2DItem]
drawCaption font (Caption anchor (ex,ey) size col txt) = do
  run <- shapeText (defaultTextSpec { textFont = font, textSizePt = size }) txt
  paths <- glyphRunOutlines run
  let (cx,cy) = case inkBounds (glyphRunMetrics run) of
        Just (x0,y0,x1,y1) -> ((x0+x1)/2,(y0+y1)/2)
        Nothing           -> (0,0)
      place (x,y) = anchor `plus` times (x-cx) ex `plus` times (y-cy) ey
  pure [fill col (map (mapGlyph place) path) | path <- paths, not (null path)]

at :: Plane -> Pt2 -> Basis -> Double -> Color -> String -> Caption
at p pos b n c = Caption (on p pos) b n c

shownum :: Int -> String
shownum n | n < 0 = '−' : show (abs n)
          | otherwise = show n

numbers :: Plane -> Basis -> Basis -> Color -> Double -> Double -> [Caption]
numbers p bu bv c uOffset vOffset =
  [ at p (fromIntegral u,uOffset) bu 13 c (shownum u)
  | u <- [round (uMin p)+1 .. round (uMax p)-1], u /= round (uAxis p) ]
  ++ [ at p (uAxis p+vOffset,fromIntegral v) bv 13 c (shownum v)
     | v <- [-4..4], v /= 0 ]
  ++ [at p (uAxis p+vOffset,uOffset) bu 13 c (shownum (round (uAxis p)))]

curveLabel :: Plane -> Pt2 -> Basis -> Color -> [Caption]
curveLabel p uv b@(ex,ey) c =
  [ Caption a b 15 c "𝒞", Caption (a `plus` times 7.9 ex `minus` times 5 ey) b 9 c "𝑓" ]
  where a = on p uv

corners :: (Pt3,Pt3,Pt3,Pt3,Pt3,Pt3,Pt3,Pt3)
corners = ( (5,-5,5),(5,5,5),(-5,5,5),(-5,-5,5)
          , (5,-5,-5),(5,5,-5),(-5,5,-5),(-5,-5,-5) )

underlay :: [Path2DItem]
underlay =
  let (a,_,c,d,e,f,g,h) = corners
      bg = rgba 0.61 0.70 0.71 0.16
      guide = rgba 0.23 0.30 0.31 0.60
  in [face bg [d,c,g,h], face bg [e,h,g,f], face bg [a,d,h,e],
      edge guide 0.85 d h, edge guide 0.85 e h, edge guide 0.85 h g,
      discWithOpacity 0.18 0.24 leftFace] ++ axes leftFace farInk False False ++ [sine leftFace farRed]

shell :: [Path2DItem]
shell =
  let (a,b,c,d,e,f,g,_) = corners
  in [ face (rgba 0.68 0.77 0.78 0.45) [a,b,f,e]
     , face (rgba 0.62 0.69 0.70 0.53) [b,c,g,f]
     , face (rgba 0.64 0.70 0.74 0.51) [a,d,c,b] ]

outlines :: [Path2DItem]
outlines = let (a,b,c,d,e,f,g,_) = corners in
  [edge borderInk 0.84 p q | (p,q) <- [(a,b),(b,c),(c,d),(d,a),(a,e),(b,f),(c,g),(e,f),(f,g)]]

captionSpec :: ([Caption], [Caption])
captionSpec = (far, near)
  where
    far = numbers leftFace leftLetters leftLetters farInk (-0.50) 0.54
          ++ curveLabel leftFace (1.55,2.30) leftLetters farRed
    near = concat
      [ numbers topFace topLetters topLetters axisInk (-0.42) 0.46
      , numbers frontFace upright upright axisInk (-0.52) (-0.53)
      , [ c | c <- init (numbers rightFace rightVLetters rightVLetters axisInk 0.54 (-0.53)) ]
        ++ [at rightFace (uAxis rightFace + 0.46, 0.54) rightVLetters 13 axisInk "10"]
      , [at frontFace (4.53,0.38) upright 15 axisInk "𝑥", at frontFace (0.43,4.48) upright 15 axisInk "𝑦"]
      , curveLabel topFace (1.99,2.86) topLetters redInk
      , curveLabel frontFace (2.08,2.56) upright redInk
      , curveLabel rightFace (13.2,2.8) rightULetters redInk ]

drawing :: FontSpec -> Draw ()
drawing font = do
  let (far,near) = captionSpec
  farLabels <- concat <$> forM far (drawCaption font)
  nearLabels <- concat <$> forM near (drawCaption font)
  let parts = [underlay, farLabels, shell,
               grid topFace ++ grid rightFace,
               axes frontFace axisInk True True ++ axes topFace axisInk False False
                 ++ axes rightFace axisInk True True,
               map (\p -> sine p redInk) [frontFace,topFace,rightFace],
               [disc frontFace,disc topFace], nearLabels, outlines]
      scene = mconcat (map (overlayNode . overlayFromPaths) parts)
      view = defaultView { viewTuning = Just (defaultTuning { tunPanelBorderWidthPt = 0 }) }
  panel <- renderScene view (Viewport 532.5 525) scene
  pdf "review/draw-on-plane.pdf" panel
  shipoutSvg "review/draw-on-plane.svg" panel

mathFont :: IO FilePath
mathFont = do
  chosen <- lookupEnv "MATHDRAW_MATH_FONT"
  case chosen of
    Just path -> pure path
    Nothing -> do
      let path = "/usr/share/texmf/fonts/opentype/public/lm-math/latinmodern-math.otf"
      found <- doesFileExist path
      if found then pure path else takeWhile (/= '\n') <$> readProcess "kpsewhich" ["latinmodern-math.otf"] ""

renderPreview :: IO ()
renderPreview = do
  createDirectoryIfMissing True "review"
  f <- mathFont
  runMathDrawDefault (drawing (FontSpec (FontFile f) 0 [])) >>= either (die . show) pure

main :: IO ()
main = renderPreview
