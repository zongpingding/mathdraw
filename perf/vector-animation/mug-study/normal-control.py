"""Use the shipping Haskell scene with either face normals or imported smooth normals."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

ROOT = Path.cwd()
OUT = ROOT / "target/mdva-mug-study"
EXAMPLE = ROOT / "examples/plain/haskell/mug_to_torus"
BODY = r"""
samples :: [Int]
samples = [0, 1, 150, 311, 540, 750, 1001]

moment :: Int -> Double
moment k = fromIntegral (samples !! k) / 1200

makeObj :: Int -> IO FilePath
makeObj k = do
  let path = "shape-" ++ show k ++ ".obj"
      t = moment k
      m = ease 0.09 0.435 t - ease 0.55 0.895 t
      (vertices,faces,_) = geometry (ease 0 0.48 m) (ease 0.30 1 m)
      vertex (x,y,z) = unwords ["v", show x, show y, show z]
      polygon face = unwords ("f" : map (show . (+1)) face)
  writeFile path (unlines (map vertex vertices ++ map polygon faces))
  makeAbsolute path

main :: IO ()
main = do
  paths <- mapM makeObj [0 .. length samples-1]
  let spec = (defaultMdvaSpec 60) {mdvaCoordScale=64, mdvaBackground=rgb 0.975 0.966 0.935}
      output label smooth = do
        report <- runAnimHtml (label ++ ".html") (Just label) spec (length samples)
          (\k -> frame (if smooth then Just (paths !! k) else Nothing) (moment k))
        print report
  output "control-faces" False
  output "control-smooth" True
"""


def generate():
    template = (EXAMPLE / "MugToTorus.hs").read_text().split("main :: IO ()")[0]
    template = template.replace("createDirectoryIfMissing", "makeAbsolute")
    template = template.replace("import System.Environment (getArgs)\n", "")
    template = template.replace("import System.Exit (die)\n", "")
    template = template.replace("frame :: Double", "frame :: Maybe FilePath -> Double")
    template = template.replace("frame t = do", "frame obj t = do")
    assert template.count("  mesh <- meshPolyhedron vertices faces") == 1
    template = template.replace("  mesh <- meshPolyhedron vertices faces", """  mesh <- case obj of
    Nothing -> meshPolyhedron vertices faces
    Just path -> meshImport (defaultMeshImport { importNormalizeUnit=False
                                                , importRecomputeNormals=True
                                                , importCreaseAngleDeg=100 }) path""")
    out = OUT / "NormalStudy.hs"
    out.write_text(template + BODY)
    return out


def run():
    OUT.mkdir(exist_ok=True, parents=True)
    replay = sys.argv[1:] == ["replay"]
    here = Path(__file__).resolve().parent
    if replay:
        subprocess.run(["node",here/"replay.cjs","emit"],check=True)
    source = here/"PathReplay.hs" if replay else generate()
    binary = OUT / ("paths" if replay else "normals")
    subprocess.run(["cabal","exec","--","ghc","-O2","-Wall","-Werror","-XHaskell2010",
                    "-package","mathdraw","-package","mathdraw-lab","-package","array",
                    "-package","containers","-package","binary","-package","bytestring",
                    "-i"+str(EXAMPLE),"-outputdir",str(OUT/(binary.name+"-build")),
                    str(source),"-o",str(binary)],cwd=ROOT/"lab",check=True)
    with tempfile.TemporaryDirectory(prefix="mdva-normal-") as tmp:
        socket = Path(tmp)/"md.sock"
        env = dict(os.environ, MATHDRAW_SOCKET=str(socket), MATHDRAW_BIN=str(ROOT/"target/release/mathdraw"))
        server = subprocess.Popen([ROOT/"target/release/mathdraw-daemon","--socket",socket],cwd=OUT,env=env)
        try:
            until = time.monotonic()+10
            while not socket.is_socket() and server.poll() is None and time.monotonic()<until:
                time.sleep(0.05)
            assert socket.is_socket()
            subprocess.run([binary],cwd=OUT,env=env,check=True)
        finally:
            if server.poll() is None:
                server.terminate()
            server.wait(timeout=10)
    if replay:
        subprocess.run(["node",here/"replay.cjs","check"],check=True)


if __name__ == "__main__":
    run()
