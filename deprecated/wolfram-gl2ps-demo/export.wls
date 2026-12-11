(* Wolfram -> GL2PS demo, first-stage ASCII scene exporter.
   Usage: wolframscript -file export.wls [scene.txt]
   No Wolfram Graphics3D rasterization is involved. *)

ClearAll["Global`*"];

output = If[Length[$ScriptCommandLine] >= 2,
  $ScriptCommandLine[[2]], "scene.txt"];
stream = OpenWrite[output, CharacterEncoding -> "UTF8"];
If[stream === $Failed,
  Print["Unable to open ", output]; Exit[1]
];

(* Plain decimal notation: C++ does not understand Mathematica's *^ exponent. *)
fmt[x_?NumericQ] := StringTrim @ ToString[
  NumberForm[N[x], {15, 7},
    ExponentFunction -> (Null &), NumberPoint -> ".",
    NumberPadding -> {"", ""}], OutputForm];

writeRecord[tag_String, numbers_List] :=
  WriteString[stream, tag, " ",
    StringRiffle[fmt /@ Flatten[numbers], " "], "\n"];

writeTriangle[vertices_List, color_List] :=
  writeRecord["tri", Join[Flatten[vertices], color]];
writeLine[a_List, b_List, color_List, width_: 2.] :=
  writeRecord["line", Join[a, b, color, {width}]];

(* Flat Lambert shading, evaluated on the Wolfram side. *)
lightDirection = Normalize[N[{1.0, -1.3, 2.2}]];
shade[normal_List, color_List] := Module[{intensity},
  intensity = 0.30 + 0.70 Max[0, Dot[Normalize[N[normal]], lightDirection]];
  Clip[intensity N[color], {0., 1.}]
];
writeLitTriangle[pts_List, color_List] := Module[{normal},
  normal = Cross[pts[[2]] - pts[[1]], pts[[3]] - pts[[1]]];
  If[Norm[normal] > 10^-9,
    writeTriangle[pts, shade[normal, color]]
  ]
];

WriteString[stream, "# Wolfram GL2PS demo - camera-space projection is done by C++\n"];
WriteString[stream, "WGL2PS 1\n"];

(* --- 1. Sphere: genuine triangular 3D surface mesh --- *)
sphereCenter = N[{-0.7, 0.05, 0.05}];
sphereRadius = 1.05;
spherePoint[phi_, theta_] := sphereCenter + sphereRadius *
  {Cos[phi] Sin[theta], Sin[phi] Sin[theta], Cos[theta]};

(* Symbolic geometry is available before sampling. For example:
   D[spherePoint[phi,theta],phi] and D[...,theta] give tangents. *)
nu = 24;
nv = 14;
Do[
  Module[{p00, p10, p01, p11, color = {0.22, 0.65, 0.88}},
    p00 = N[spherePoint[2 Pi i/nu, Pi j/nv]];
    p10 = N[spherePoint[2 Pi (i + 1)/nu, Pi j/nv]];
    p01 = N[spherePoint[2 Pi i/nu, Pi (j + 1)/nv]];
    p11 = N[spherePoint[2 Pi (i + 1)/nu, Pi (j + 1)/nv]];
    (* Winding chosen to point outward. Skip zero-area polar triangles. *)
    If[j > 0, writeLitTriangle[{p00, p11, p10}, color]];
    If[j < nv - 1, writeLitTriangle[{p00, p01, p11}, color]];
  ],
  {i, 0, nu - 1}, {j, 0, nv - 1}
];

(* --- 2. Cube: twelve triangles, also genuine 3D geometry --- *)
cubeCenter = N[{1.55, 0.25, -0.12}];
half = 0.72;
cubeVertices = (cubeCenter + half #) & /@ {
  {-1., -1., -1.}, {1., -1., -1.}, {1., 1., -1.}, {-1., 1., -1.},
  {-1., -1., 1.}, {1., -1., 1.}, {1., 1., 1.}, {-1., 1., 1.}
};
cubeFaces = {
  {1, 4, 3, 2}, {5, 6, 7, 8},
  {1, 2, 6, 5}, {2, 3, 7, 6},
  {3, 4, 8, 7}, {4, 1, 5, 8}
};
Do[
  Module[{q = cubeVertices[[face]], c = {0.99, 0.61, 0.27}},
    writeLitTriangle[q[[{1, 2, 3}]], c];
    writeLitTriangle[q[[{1, 3, 4}]], c];
  ],
  {face, cubeFaces}
];

(* --- 3. Space curve: may pass in front of or behind the sphere --- *)
Clear[t];
curveExpr = {-0.7 + t, 1.05 Cos[2.0 t], 0.78 Sin[2.0 t]};
curveTangent = D[curveExpr, t]; (* symbolic differentiation demonstration *)
curve[tval_?NumericQ] := N[curveExpr /. t -> tval];
curvePoints = Table[curve[tval], {tval, -1.95, 1.95, 3.90/180}];
Do[
  writeLine[curvePoints[[i]], curvePoints[[i + 1]],
    {0.93, 0.17, 0.26}, 2.8],
  {i, 1, Length[curvePoints] - 1}
];

Close[stream];
Print["Wrote ", output, " (triangles: ",
  nu*(2 nv - 2) + 12, ", curve segments: ",
  Length[curvePoints] - 1, ")"];
Print["Symbolic derivative of curve = ", curveTangent];
