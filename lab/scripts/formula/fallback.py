"""Rebuild one isolated, tight TeX box. Keep its source and page as evidence."""
import json
import os
import re
import subprocess
import tempfile
from pathlib import Path

from .convert import encode
from .live import OUT, compile_tex, digest
from .reference import to_pt

BOX = r"""
\setbox0=\hbox{$@FORMULA@$}
\typeout{BOX \number\wd0,\number\ht0,\number\dp0}
\pdfvariable horigin=0pt
\pdfvariable vorigin=0pt
\pagewidth=\wd0
\pageheight=\dimexpr\ht0+\dp0\relax
\shipout\box0
"""


def full_page(template, formula, reason):
    code = template.replace("$@FORMULA@$",BOX).replace("@FORMULA@",formula)
    with tempfile.TemporaryDirectory(dir=OUT) as tmp:
        work = Path(tmp)
        page = compile_tex(work,"fallback",code)
        subprocess.run(["qpdf","--check",page],stdout=subprocess.DEVNULL,check=True)
        dimensions = re.search(r"BOX (\d+),(\d+),(\d+)",(work/"fallback.stdout").read_text())
        w,h,d = (to_pt(int(v)) for v in dimensions.groups())
        if min(w,h+d)<=0:
            raise ValueError("empty fallback box")
        dest = OUT/("fallback-"+digest(page))
        os.replace(page,dest.with_suffix(".pdf"))
        dest.with_suffix(".tex").write_text(code)
        dest.with_suffix(".json").write_text(json.dumps(dict(reason=reason,box=[w,h,d]))+"\n")
        from pdf_objects import Document
        document = Document(dest.with_suffix(".pdf"))
        ops = document.inspect()["operators"]
        unsafe = {"Do","BI","sh","gs","W","W*","scn","SCN"} & set(ops)
        if len(document.pages)!=1 or unsafe:
            raise ValueError(f"Unsupported fallback page {dest.name}: {sorted(unsafe)}")
        return "Page "+encode((w,h,d))+" "+encode(str(dest.with_suffix(".pdf")))+" "+encode(reason)
