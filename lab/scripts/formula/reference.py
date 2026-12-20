"""Rebuild the paired STIX reference and verify the installed engine's coordinate contract."""
import json
import re
import subprocess as sp
import sys
import time
from fontTools.ttLib import TTFont

from .live import FORMULA, MATH, OUT, ROOT, compile_tex, digest, process, setup

sys.path.insert(0, str(ROOT/"scripts/text_audit"))
from pdf_objects import Document, operators, show_bytes

SP = 6578176 / 100

def to_pt(sp):
    return sp * 100 / 6578176
POSITION_PT = .01


def collection(project):
    fonts = ROOT/"assets/text"
    test = r"""\documentclass{article}
\usepackage{fontspec}
\pagestyle{empty}
\newcommand{\inspectface}{\directlua{local f=font.getfont(font.current());texio.write_nl("FACE "..tostring(f.subfont).." "..tostring(f.characters[65].index).." "..tostring(f.characters[65].width).." "..tostring(f.psname))}AV}
\begin{document}
"""
    for i in (0,1):
        test += r"{\fontspec[Path="+str(fonts)+r"/,FontIndex="+str(i)+r"]{Faces.ttc}\inspectface}"+"\n"
    compile_tex(project, "collection", test+r"\end{document}")
    found = re.findall(r"FACE (\d+) (\d+) ([\d.]+) (\w+)",(project/"collection.stdout").read_text())
    assert len(found)==2
    for i,(sub,gid,width,name) in enumerate(found):
        with TTFont(fonts/"Faces.ttc",fontNumber=i) as face:
            key = face.getBestCmap()[65]
            assert int(sub)==i+1 and name==face["name"].getDebugName(6)
            assert int(gid)==face.getGlyphID(key)
            assert float(width)==face["hmtx"][key][0]*655360/face["head"].unitsPerEm
    return found


def dimensions(project, src):
    measure = r"\setbox0=\hbox{$"+FORMULA+r"$}\typeout{MEASURE \number\wd0,\number\ht0,\number\dp0}"
    code = src.replace(r"\begin{document}",r"\begin{document}"+"\n"+measure)
    compile_tex(project, "metrics", code)
    return list(map(int,re.search(r"MEASURE (\d+),(\d+),(\d+)",(project/"metrics.stdout").read_text()).groups()))


def box(dl):
    assert dl["unit"]=="sp" and len(dl["lines"])==1
    line, = dl["lines"]
    before, after = [item for item in line["items"] if item[0]=="m"]
    assert before[1]=="on" and after[1]=="off"
    return [after[2]-before[2],line["h"],line["d"]]


def positions(doc, dl):
    line, = dl["lines"]
    glyphs = [g for g in line["items"] if g[0]=="g"]
    rules = [r for r in line["items"] if r[0]=="r"]
    gi, ri = 0,0
    errors = []
    data = b"\n".join(doc.stream(ref) for ref in doc.pages[0]["contents"])
    for op,args in operators(data):
        if op=="Tf":
            size = float(args[-1])
        if op=="Tm":
            x,y = map(float,args[-2:])
        if op=="cm":
            rx,ry = map(float,args[-2:])
        if op=="w":
            weight = float(args[0])
        if op=="l":
            _,a,b,w,h = rules[ri]
            errors.extend([rx-a/SP,ry-(dl["page_height"]-b-h/2)/SP,weight-h/SP,float(args[0])-w/SP])
            ri+=1
        if op in ("Tj","TJ"):
            raw = show_bytes(args)
            for pos in range(0,len(raw),2):
                _,f,_,gid,a,b,width,expansion = glyphs[gi]
                assert gid==int.from_bytes(raw[pos:pos+2],"big") and expansion==0
                errors.extend([x-a/SP,y-(dl["page_height"]-b)/SP,size-dl["fonts"][str(f)]["size"]/SP])
                x+=width/SP
                gi+=1
    assert gi==len(glyphs)==7 and ri==len(rules)==2
    delta = max(map(abs,errors))
    assert delta<POSITION_PT,delta
    return delta


def reference(renderer):
    from .convert import packet
    assert to_pt(6578176) == 100.
    src = setup().replace("@FORMULA@", FORMULA)
    project = OUT/"project"
    pdf = compile_tex(project,"main",src)
    faces = collection(project)
    measured = dimensions(project,src)
    lua = Document(pdf)
    info = lua.inspect()
    assert info["fonts"] and all(f["name"].endswith("+STIXTwoMath-Regular") for f in info["fonts"].values())
    (OUT/"lua.objects.json").write_text(json.dumps(info,indent=2)+"\n")
    (OUT/"live").mkdir(exist_ok=True)
    (OUT/"live/main.tex").write_bytes(src.encode())
    with process(src.encode(),"events") as session:
        page = session.converge(request=False)
        assert box(page)==measured
        assert not page["flags"] and not page["other"]
        fonts = json.loads((OUT/"stix.json").read_text())["fonts"]
        for f in page["fonts"].values():
            assert f["filename"]==fonts[MATH]["path"] and f["subfont"]==1
            assert "<"+f["filename"]+">" in (project/"main.log").read_text().replace("\n","")
        delta = positions(lua,page)
        report = dict(formula=FORMULA,source_sha256=digest(project/"main.tex"),faces=faces,
                      size_sp=measured,size_pt=[to_pt(n) for n in measured],max_error_pt=delta,
                      glyphs=page["glyphs"],rules=2,fonts=fonts)
        (OUT/"reference.json").write_text(json.dumps(report,indent=2)+"\n")
        (OUT/"page.json").write_text(json.dumps(page,indent=2)+"\n")
        print("STIX",measured,delta,flush=True)
        samples = []
        for n in range(30):
            replacement = FORMULA.replace("1+x",str(n+2)+"+x")
            target = src.replace(FORMULA,replacement).encode()
            start = time.perf_counter_ns()
            result = session.edit(target)
            assert result["routed"]=="fast",result
            preview, timing = session.preview(result)
            arrived = time.perf_counter_ns()
            payload = packet(preview)
            converted = time.perf_counter_ns()
            renderer.stdin.write(payload+"\n")
            renderer.stdin.flush()
            assert int(renderer.stdout.readline())==preview["glyphs"]
            assert (OUT/"preview.pdf").stat().st_size>0
            complete = time.perf_counter_ns()
            samples.append(dict(event="ParagraphUpdate",convert_us=(converted-arrived)/1000,
                                draw_us=(complete-converted)/1000,total_us=(complete-start)/1000,revision=session.revision,route=result["routed"],status="ok",exact_final=False,
                                preview_us=(arrived-start)/1000,engine=timing,starts=1,input=replacement))
        assert session.edit(target)["routed"]=="cache"
        final = session.converge()
        assert packet(final)==packet(preview)
        samples[-1].update(exact_final=True,final_us=(time.perf_counter_ns()-start)/1000)
        (OUT/"edits.json").write_text(json.dumps(samples,indent=2)+"\n")
        print("30 fast edits, cache hit and final convergence",session.revision)
    sp.run(["pdftoppm","-singlefile","-png","-r","300",pdf,OUT/"lua"],check=True)
    return page
