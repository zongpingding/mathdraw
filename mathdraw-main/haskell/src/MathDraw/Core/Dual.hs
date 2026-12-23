module MathDraw.Core.Dual
  ( Dual (..)
  , constD
  , dualVal
  , dualDeriv
  , evalWithDeriv
  , evalSurfaceWithNormal
  ) where

-- Strict forward-mode dual number: value and first derivative (never derive Eq/Ord).
data Dual = Dual !Double !Double deriving (Show)

-- Lifts a plain Double constant into a zero-derivative Dual (for Haskell2010 monomorphism).
constD :: Double -> Dual
constD x = Dual x 0.0

dualVal :: Dual -> Double
dualVal (Dual x _) = x

dualDeriv :: Dual -> Double
dualDeriv (Dual _ dx) = dx

-- Eq and Ord compare real parts only for consistent piecewise comparisons (e.g., t == pi).
instance Eq Dual where
  Dual x _ == Dual y _ = x == y

instance Ord Dual where
  compare (Dual x _) (Dual y _) = compare x y

instance Num Dual where
  Dual x dx + Dual y dy = Dual (x + y) (dx + dy)
  Dual x dx - Dual y dy = Dual (x - y) (dx - dy)
  Dual x dx * Dual y dy = Dual (x * y) (dx * y + x * dy)
  abs (Dual x dx)       = Dual (abs x) (if x >= 0.0 then dx else -dx)
  signum (Dual x _)     = Dual (signum x) 0.0
  fromInteger n         = Dual (fromInteger n) 0.0

instance Fractional Dual where
  Dual x dx / Dual y dy = Dual (x / y) ((dx * y - x * dy) / (y * y))
  fromRational r        = Dual (fromRational r) 0.0

instance Floating Dual where
  pi                    = Dual pi 0.0
  Dual x dx ** Dual y dy
    | dy == 0.0 && y == 0.0 = Dual 1.0 0.0
    | dy == 0.0 && y == 1.0 = Dual x dx
    | dy == 0.0 && x == 0.0 =
        let val = 0.0 ** y
            deriv
              | y > 1.0   = 0.0
              | dx == 0.0 = 0.0
              | otherwise = y * (0.0 ** (y - 1.0)) * dx
        in Dual val deriv
    | dy == 0.0 && x < 0.0  =
        let n = round y :: Integer
        in if fromInteger n == y
             then
               let val = x ^^ n
                   deriv = if dx == 0.0 then 0.0 else fromInteger n * (x ^^ (n - 1)) * dx
               in Dual val deriv
             else Dual (x ** y) (0.0 / 0.0)
    | dy == 0.0             =
        let val = x ** y
            deriv = if dx == 0.0 then 0.0 else y * (x ** (y - 1.0)) * dx
        in Dual val deriv
    | otherwise             =
        let val = x ** y
            deriv = val * (dy * log x + y * dx / x)
        in Dual val deriv
  exp (Dual x dx)       = let ex = exp x in Dual ex (ex * dx)
  log (Dual x dx)       = Dual (log x) (dx / x)
  sin (Dual x dx)       = Dual (sin x) (cos x * dx)
  cos (Dual x dx)       = Dual (cos x) (-sin x * dx)
  sqrt (Dual x dx)      = let sx = sqrt x in Dual sx (if sx == 0.0 then 0.0 else dx / (2.0 * sx))
  atan (Dual x dx)      = Dual (atan x) (dx / (1.0 + x * x))
  asin (Dual x dx)      = let d = sqrt (1.0 - x * x) in Dual (asin x) (if d == 0.0 then 0.0 else dx / d)
  acos (Dual x dx)      = let d = sqrt (1.0 - x * x) in Dual (acos x) (if d == 0.0 then 0.0 else -dx / d)
  sinh (Dual x dx)      = Dual (sinh x) (cosh x * dx)
  cosh (Dual x dx)      = Dual (cosh x) (sinh x * dx)
  asinh (Dual x dx)     = Dual (asinh x) (dx / sqrt (x * x + 1.0))
  acosh (Dual x dx)     = let d = sqrt (x * x - 1.0) in Dual (acosh x) (if d == 0.0 then 0.0 else dx / d)
  atanh (Dual x dx)     = let d = 1.0 - x * x in Dual (atanh x) (if d == 0.0 then 0.0 else dx / d)

-- Evaluates a 3D parametric curve and its exact analytical tangent vector at t.
evalWithDeriv
  :: (Dual -> (Dual, Dual, Dual))
  -> Double
  -> ((Double, Double, Double), (Double, Double, Double))
evalWithDeriv f t =
  let (Dual x dx, Dual y dy, Dual z dz) = f (Dual t 1.0)
  in ((x, y, z), (dx, dy, dz))

-- Evaluates a 3D parametric surface point and its exact analytical normal (r_u x r_v).
evalSurfaceWithNormal
  :: (Dual -> Dual -> (Dual, Dual, Dual))
  -> Double
  -> Double
  -> ((Double, Double, Double), (Double, Double, Double))
evalSurfaceWithNormal f u v =
  let (Dual x ux, Dual y uy, Dual z uz) = f (Dual u 1.0) (Dual v 0.0)
      (Dual _ vx, Dual _ vy, Dual _ vz) = f (Dual u 0.0) (Dual v 1.0)
      nx = uy * vz - uz * vy
      ny = uz * vx - ux * vz
      nz = ux * vy - uy * vx
  in ((x, y, z), (nx, ny, nz))
