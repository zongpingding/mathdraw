module StrokeExtremesDemo (matrix, needles, caps, seams, torture, spikes) where

import MathDraw.Plain
import Text.Printf (printf)

type Caption = (Double, Double, Double, Color, String)

navyInk, muted, blue, teal, orange, grid :: Color
navyInk = rgb 0.065 0.14 0.23
muted = rgb 0.28 0.36 0.46
blue = rgb 0.09 0.32 0.65
teal = rgb 0.01 0.48 0.46
orange = rgb 0.97 0.32 0.09
grid = rgb 0.82 0.86 0.90

stamp :: Caption -> Draw StampedAsset2D
stamp (x,y,size,col,str) = do
  a <- assetText (defaultTextSpec { textSizePt = size }) col str
  let (w,h) = assetSizePt a
  pure (StampedAsset2D x y w h a (Just col))

path :: [Pt2] -> [PathCmd]
path [] = []
path (p:ps) = MoveTo p : map LineTo ps

draw :: StrokeStyle -> [PathCmd] -> Path2DItem
draw pen cmds = Path2DItem cmds Nothing FillNonZero (Just pen)

line :: Color -> Double -> [Pt2] -> Path2DItem
line col w = draw (strokeSolid col w) . path

mark :: Pt2 -> Path2DItem
mark (x,y) = line orange 3 [(x-0.1,y),(x+0.1,y)]

sheet :: String -> String -> String -> String -> [Caption] -> [Path2DItem] -> Draw Box2D
sheet n title subtitle foot labels items = do
  texts <- mapM stamp
    ([(16,508,10,teal,"MATHDRAW     /     STROKE LAB                                      14     +     " ++ n),
      (16,467,27,navyInk,title), (16,442,12,muted,subtitle), (16,11,11,muted,foot)] ++ labels)
  let rules = [line grid 0.7 [(16,y),(764,y)] | y <- [425,35]]
  renderOverlay (Viewport 780 540) (Overlay2DLayer Nothing FillNonZero 1.0 (map OverlayPath (rules ++ items) ++ map OverlayStamp texts))

columns :: [(Double, LineCap, String)]
columns = [(216,CapButt,"BUTT"),(432,CapRound,"ROUND"),(648,CapSquare,"SQUARE")]

heads :: [Caption]
heads = [(x-23,398,12,navyInk,name) | (x,_,name) <- columns]

rows :: [(Double, LineJoin, String,Color)]
rows = [(330,JoinMiter,"MITER",blue),(218,JoinRound,"ROUND",teal),(106,JoinBevel,"BEVEL",navyInk)]

matrix :: Draw Box2D
matrix = sheet "01" "Nine ways to turn"
  "One open path in all nine cells.   Width 24 pt    /    45 degree corner    /    Miter limit 4"
  "The white trace is the mathematical path. Orange dots mark its three vertices. Compare the free ends across each row."
  (heads ++ [(16,y-5,12,col,name) | (y,_,name,col) <- rows])
  (concat [cell x y cap join col | (x,cap,_) <- columns, (y,join,_,col) <- rows])
  where
    cell x y cap join col =
      let pts = [(x-72,y-29),(x+40,y-29),(x-18,y+29)]
          pen = (strokeSolid col 24) { strokeLineJoin=join, strokeLineCap=cap }
      in [draw pen (path pts),line white 0.8 pts] ++ map mark pts

-- The two arms have equal length. The outer tip is on the horizontal bisector.
wedge :: Double -> Double -> Double -> Double -> [Pt2]
wedge x y arm angle =
  let dy = arm * tan (angle*pi/360)
  in [(x-arm,y-dy),(x,y),(x-arm,y+dy)]

needles :: Draw Box2D
needles = sheet "02" "When the miter disappears"
  "Width 10 pt. Each of the first three rows straddles its exact cutoff by 0.02 degrees on either side. Watch the 100 pt spike."
  "Orange = vertex. Grey tick = theoretical full tip. The last row uses the Lab 09 triangle angle and limits 4, 10 and 20 from left to right."
  ([(x,398,11,muted,t) | (x,t) <- [(16,"LIMIT"),(130,"BELOW CUTOFF"),(343,"AT CUTOFF"),(555,"ABOVE CUTOFF")]]
   ++ [(16,y-3,14,navyInk,printf "%.0f" lim) | (lim,y) <- cuts] ++ [(16,84,12,navyInk,"LAB 09")]
   ++ [(x-52,y-34,10,muted,printf "%.5f deg    /    %.2f pt" a (5 / sin (a*pi/360))) | (x,y,a,_) <- tests])
  (concatMap cell tests)
  where
    cuts = [(4,352),(10,263),(20,174)]
    xs = [188,400,612]
    tests = [(x,y,360/pi*asin (1/lim)+delta,lim) | (lim,y) <- cuts, (x,delta) <- zip xs [-0.02,0,0.02]]
      ++ [(x,87,180/pi*atan (0.55/5.2),lim) | (x,lim) <- zip xs [4,10,20]]
    cell (x,y,a,lim) =
      let pen = (strokeSolid blue 10) {strokeLineJoin=JoinMiter,strokeLineCap=CapButt,strokeMiterLimit=lim}
          pts = wedge x y 52 a
          tip = x + 5 / sin (a*pi/360)
      in [line grid 0.8 [(tip,y-14),(tip,y+14)], draw pen (path pts),line white 0.55 pts,mark (x,y)]

caps :: Draw Box2D
caps = sheet "03" "A stroke shorter than its own cap"
  "Every column uses the same centerlines. The vertical orange ticks are the requested endpoints. Length / width and dash + gap are in pt."
  "Compare zero and 0.01 pt dashes. Zero-length square caps can disappear in some viewers. A 2 pt gap can close completely."
  (heads ++ [(16,y-4,10,navyInk,t) | (y,t) <- zip ys ["80 / 36 pt","1 / 36 pt","0.01 / 36 pt","0 + 32 pt","0.01 + 32 pt","4 + 2 pt"]])
  (concat [cell x cap y len w ds | (x,cap,_) <- columns, (y,(len,w,ds)) <- zip ys specs])
  where
    ys = [360,301,242,183,124,65]
    specs = [(80,36,[]),(1,36,[]),(0.01,36,[]),(124,18,[0,32]),(124,18,[0.01,32]),(124,18,[4,2])]
    cell x cap y len w ds =
      let l = x-len/2
          r = x+len/2
          pen = (strokeSolid teal w) {strokeLineCap=cap,strokeDash=ds}
      in line grid 0.6 [(x-90,y),(x+90,y)] : draw pen (path [(l,y),(r,y)])
         : [line orange 0.7 [(u,y+d*23),(u,y+d*(w/2+1))] | u <- [l,r], d <- [-1,1]]

seams :: Draw Box2D
seams = sheet "04" "Same coordinates, different seams"
  "Width 14 pt. Miter limit 8. Each triangle starts at the orange vertex. Only the first row closes the path."
  "The fourth row puts a dash boundary at the vertex. The last row lets one dash continue across the turn."
  (heads ++ [(16,y-5,10,navyInk,t) | (y,t) <- zip ys ["ClosePath","LineTo start","MoveTo split","Ends at tip","Crosses tip"]])
  (concat [cell x y cap k | (x,cap,_) <- columns, (y,k) <- zip ys [0::Int ..]])
  where
    ys = [355,286,217,148,79]
    cell x y cap k =
      let a = (x+40,y)
          b = (x-60,y-20)
          c = (x-60,y+20)
          arm = sqrt 10400
          cmds = case k of
            0 -> path [a,b,c] ++ [ClosePath]
            1 -> path [a,b,c,a]
            2 -> path [b,a] ++ path [a,c]
            _ -> path [b,a,c]
          ds = case k of
            3 -> [arm,21]
            4 -> [arm+35,21]
            _ -> []
          pen = (strokeSolid blue 14) {strokeLineJoin=JoinMiter,strokeLineCap=cap,strokeMiterLimit=8,strokeDash=ds}
      in [draw pen cmds,mark a]

torture :: Draw Box2D
torture = sheet "05" "Foldbacks and singular turns"
  "Columns vary the join. All strokes use butt caps. Left column uses limit 32. Orange dots are mathematical vertices."
  "The bottom row packs 401 vertices into 166 pt. Check the translucent stroke for spikes and dark seams."
  ([(x-25,398,12,col,t) | ((x,_,_),(_,_,t,col)) <- zip columns rows]
    ++ [(16,y-4,10,navyInk,t) | (y,t) <- zip ys ["0.1 degree","Exact U-turn","0.001 pt jog","Cubic cusp","401 points"]])
  (concat [cell x y join col k | ((x,_,_),(_,join,_,col)) <- zip columns rows, (y,k) <- zip ys [0::Int ..]])
  where
    ys = [355,286,217,148,79]
    cell x y join col k =
      let pts = case k of
            0 -> wedge (x+56) y 128 0.1
            1 -> [(x-72,y),(x+56,y),(x-36,y)]
            2 -> [(x-72,y-15),(x,y),(x-0.001,y),(x+70,y+15)]
            _ -> [(x-83+166*t,y+16*sin (t*48*pi)) | i <- [0::Int ..400], let t = fromIntegral i/400]
          cmds = if k==3 then [MoveTo (x-76,y-18),CubicTo (x+100,y+18) (x+100,y-18) (x-76,y+18)] else path pts
          pen = (strokeSolid (withAlpha 0.78 col) (if k==4 then 1.4 else 12))
                  {strokeLineJoin=join,strokeLineCap=CapButt,strokeMiterLimit=32}
      in draw pen cmds : [mark (x+56,y) | k<2]

spikes :: Draw Box2D
spikes = sheet "06" "Beyond the mathematical vertex"
  "A 2 pt stroke meets at 0.25 degrees. The miter ratio is 458.3666. The same path is drawn four times at actual size."
  "Orange = path vertex. The grey tick lies 458.37 pt beyond it. Zoom in on the last row to inspect the much thinner needle."
  ([(16,y+17,11,navyInk,t) | (y,t) <- zip ys
     ["Miter    /    limit 458","Miter    /    limit 459","Round","Bevel","Miter    /    limit 12000    /    0.01 degrees    /    0.08 pt"]])
  (concat [cell y join lim w a | (y,(join,lim,w,a)) <- zip ys specs])
  where
    ys = [365,292,219,146,73]
    specs = [(JoinMiter,458,2,0.25),(JoinMiter,459,2,0.25),(JoinRound,4,2,0.25),
             (JoinBevel,4,2,0.25),(JoinMiter,12000,0.08,0.01)]
    cell y join lim w a =
      let pen = (strokeSolid blue w) {strokeLineJoin=join,strokeLineCap=CapButt,strokeMiterLimit=lim}
          tip = 236 + w/2 / sin (a*pi/360)
      in [line grid 0.6 [(tip,y-10),(tip,y+10)],draw pen (path (wedge 236 y 220 a)),
          line orange 0.8 [(236,y-10),(236,y-3)]]
