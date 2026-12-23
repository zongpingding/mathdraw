"""Core socket regression for snapshot ownership, placement and ordered raster stamps."""
from pathlib import Path
from tempfile import TemporaryDirectory
from xml.etree import ElementTree as ET
import shutil

from session import CORE_RPC_VERSION, COLOR, daemon, overlay_layer, panel, stamp

DEST = Path("target/text-audit/after")
FIXTURES = Path("assets/text")
VIEW = dict(camera=dict(eye=[4.,3.,2.],target=[0.,0.,0.],fov_y_deg=35.),
            lighting=dict(dir=[1.,1.,2.],ambient=.35,diffuse=.65),
            render=dict(curve_visibility="HiddenLine",outline_visibility="OpaqueOnly"))


def font(path=None, face=0, axes=()):
    return dict(path=str(path.resolve()) if path else None,face_index=face,variations=axes)


def shape(rpc, text, source=None, size=12.):
    spec = dict(font=source or font(), shaping=dict(features=[]), size_pt=size)
    return rpc("ShapeText", text_spec=spec, text=text)


def asset(rpc, run, color=COLOR):
    return rpc("BuildGlyphRunAsset",run=run["handle"],color=color)


def reject(rpc, op, code="INVALID_HANDLE", **args):
    response = rpc.request(op, **args)
    assert response["status"] == "Err" and response["error"]["code"] == code, (op,response)


def svg(rpc, diagram, name):
    path = DEST / (name + ".svg")
    rpc("ExportSvg",path=str(path.resolve()),diagram=diagram)
    ET.parse(path)
    return path.read_bytes()


def leases(rpc, path):
    reject(rpc,"RequireProtocol","PROTOCOL_MISMATCH",version=CORE_RPC_VERSION - 1)
    shutil.copyfile(FIXTURES / "Latin.ttf",path)
    source = font(path)
    rpc("BeginScope")
    rpc("BeginScope")
    native = shape(rpc,"AV ffi",source)
    old = native["handle"]
    items = rpc("GetGlyphRunItems",run=old)["items"]
    spec = dict(font=source,size_pt=12.,advance=native["metrics"]["advance"],text="AV ffi")
    run = rpc("BuildPositionedGlyphRun",spec=spec,items=items)
    h = run["handle"]
    assert run["metrics"] == native["metrics"]
    original = rpc("GetRunOutlines",run=old)["paths"]
    assert original[2] == [] and original[-1] and rpc("GetRunOutlines",run=h)["paths"] == original
    rpc("EndScope",transfer=[h])
    reject(rpc,"GetGlyphRunItems",run=old)
    fresh = shape(rpc,"AV ffi",source)
    assert fresh["handle"] != old
    reject(rpc,"GetGlyphRunItems",run=old)
    ink = asset(rpc,run)
    reject(rpc,"GetGlyphRunItems",run=ink["handle"])
    import os
    from fontTools.ttLib import TTFont
    before = path.stat()
    with TTFont(path) as face:
        offset = face.reader.tables["hmtx"].offset+4*face.getGlyphID(face.getBestCmap()[65])
    with path.open("r+b") as stream:
        stream.seek(offset)
        width = int.from_bytes(stream.read(2),"big")
        stream.seek(offset)
        stream.write((width+1).to_bytes(2,"big"))
    os.utime(path,ns=(before.st_atime_ns,before.st_mtime_ns))
    assert path.stat().st_size==before.st_size
    assert shape(rpc,"AV ffi",source)["metrics"]["advance"]!=native["metrics"]["advance"]
    shutil.copyfile(FIXTURES / "Variable.ttf",path)
    assert shape(rpc,"AV ffi",source)["metrics"] != native["metrics"]
    reject(rpc,"BuildPositionedGlyphRun","FONT_MISMATCH",spec=spec,items=items)
    assert rpc("GetRunOutlines",run=h)["paths"] == original
    rpc("EndScope",transfer=[ink["handle"]])
    reject(rpc,"GetGlyphRunItems",run=h)
    path.unlink()
    diagram = panel(rpc,[stamp(ink,4.,4.)],120.,24.)
    assert b"<path" in svg(rpc,diagram,"snapshot")
    from extract import write
    assert write(rpc,"snapshot",diagram)["embedded"]>0
    return ink["handle"]


def ordered(rpc):
    rpc("BeginScope")
    rgb = bytes([255,0,0])
    raster = rpc("BuildPixelAsset",width=1,height=1,rgba=False,interpolate=False,pixels=rgb)
    ink = asset(rpc,shape(rpc,"A"))
    cmds = [dict(op="MoveTo",x=0.,y=0.),dict(op="LineTo",x=30.,y=10.),
            dict(op="LineTo",x=0.,y=20.),dict(op="Close")]
    item = dict(cmds=cmds,fill=dict(r=0.,g=1.,b=0.,a=1.))
    vector = rpc("BuildPath2D",items=[item])
    stamps = [stamp(ink,0.,0.),stamp(raster,2.,2.),stamp(vector,0.,0.),stamp(ink,10.,2.)]
    layers = [overlay_layer([item],stamps),overlay_layer(stamps=[stamp(raster,5.,5.)])]
    scene = dict(meshes=[],curves=[],decals=[],overlays_2d=layers)
    direct = rpc("Render2DOverlay",layer=layers[0],viewport_pt=[80.,40.])["diagram"]
    check_order(svg(rpc,direct,"ordered-direct"),False)
    standard = rpc("RenderWith",view=VIEW,scene=scene,viewport_pt=[80.,40.])["diagram"]
    prepared = rpc("PrepareScene",scene=scene)["handle"]
    a = svg(rpc,standard,"ordered-scene")
    check_order(a,True)
    rpc("EndScope",transfer=[prepared,standard["id"]])
    rpc("BeginScope")
    frame = rpc("RenderPreparedFrame",prepared=prepared,view=VIEW,updates=[],viewport_pt=[80.,40.])["diagram"]
    rpc("EndScope",transfer=[frame["id"]])
    b = svg(rpc,frame,"ordered-prepared")
    assert a == b
    from extract import write
    from pdf_objects import Document
    ordinary = write(rpc,"mixed",standard)
    repeated = write(rpc,"mixed-prepared",frame)
    assert ordinary==repeated and ordinary["embedded"]==2
    doc = Document(DEST/"mixed.pdf")
    doc.inspect(verify_mathdraw=True)
    assert doc.logical==["A","A"]


def check_order(svg_bytes, two_layers):
    markers = [b"#00ff00",b"#20409f",b"<use ",b"#00ff00",b"#20409f"]
    if two_layers:
        markers.append(b"<use ")
    start = 0
    for token in markers:
        start = svg_bytes.index(token,start) + len(token)


def check(binary):
    DEST.mkdir(parents=True,exist_ok=True)
    with TemporaryDirectory() as tmp, daemon(binary,CORE_RPC_VERSION,DEST/"leases.log",8) as rpc:
        handle = leases(rpc,Path(tmp)/"字体样本.ttf")
        ordered(rpc)
        address = rpc.conn.getpeername()
        rpc.conn.shutdown(2)
        rpc.disconnected = True
        from session import Session
        import socket
        with socket.socket(socket.AF_UNIX) as conn:
            conn.settimeout(10)
            conn.connect(address)
            with conn.makefile("rb") as stream:
                other = Session(conn,stream,rpc.pid)
                other("RequireProtocol",version=CORE_RPC_VERSION)
                reject(other,"Render2DOverlay",viewport_pt=[10.,10.],layer=overlay_layer(stamps=[
                    dict(x_pt=0.,y_pt=0.,width_pt=2.,height_pt=2.,asset=handle)]))
                shape(other,"AV")
                other("EndSession")
    print("Core lease, snapshot, ordered stamp and prepared scene checks passed")


if __name__ == "__main__":
    check(Path("target/debug/mathdraw-daemon"))
