module MathDraw.Core
  ( (|>)
  , (|||)
  , (===)
  , Draw
  , DrawError (..)
  , Pt2
  , Pt3
  , Vec3
  , Color (..)
  , StrokeStyle (..)
  , TransparencyMode (..)
  , ShadingMode (..)
  , GeometrySolver (..)
  , MaterialSpec (..)
  , LightingSpec (..)
  , CameraSpec (..)
  , CylinderSpec (..)
  , SphereSpec (..)
  , CutOptions (..)
  , CutResult (..)
  , UVRect (..)
  , WrapOptions (..)
  , Profile2D (..)
  , SweepOptions (..)
  , ImplicitEq (..)
  , Geometry3D
  , Wrapped3D
  , Curve3D (..)
  , Curve3DData (..)
  , SceneItem (..)
  , Scene3D (..)
  , Diagram2D (..)
  , Viewport (..)
  , runMathDraw
  , runMathDrawDefault
  , defaultCyl
  , defaultSphere
  , defaultCut
  , defaultWrap
  , defaultSweep
  , defaultMat
  , defaultLight
  , defaultCamera
  , rgb
  , withAlpha
  , black
  , white
  , slate
  , crimson
  , warmgray
  , cobalt
  , coral
  , stroke
  , strokeWidthPt
  , withAlphaStroke
  , dashed
  , strokeSolid
  , strokeDashed
  , cylinder
  , sphere
  , meshNode
  , wrappedNode
  , material
  , transparency
  , shading
  , silhouette
  , lighting
  , camera
  , stroke3d
  , translate3d
  , withSolver
  , planeZ
  , uvRect
  , sym
  , curve3d
  , curve3dNum
  , curve3dFromPts
  , circle2d
  , arc2d
  , firstBranch
  , requireSingleBranch
  , cutByPlane
  , WrapSource (..)
  , WrapBack (..)
  , WrapStyle (..)
  , defaultWrapStyle
  , wrapWith
  , sweep
  , intersectSurfaces
  , intersectSurfacesIn
  , LineVisibility (..)
  , RenderOptions (..)
  , defaultRenderOptions
  , renderWith
  , Plane3D
  , BoolOp (..)
  , FormulaLayout2D (..)
  , orthoCamera
  , hiddenSilhouette
  , silhouetteBoth
  , planeXY
  , planeXZ
  , planeYZ
  , planeFromPointNormal
  , planeFromPoints
  , projectCurveOntoPlane
  , projectCurveAlong
  , projectMeshOntoPlane
  , projectMeshAlong
  , boolOp
  , boolUnion
  , boolIntersect
  , boolDiff
  , UVItem (..)
  , UVView (..)
  , unwrapUVItems
  , unwrapVisibleUV
  , texLayout
  , typstLayout
  , intersectSurfacesWithTimeout
  , outputPdf
  , outputSvg
  , outputGlb
  , viewport
  , mm
  , cm
  , strutX
  , strutY
  , Asset2D (..)
  , PdfDoc (..)
  , Quat (..)
  , Label3D (..)
  , celBands
  , quatIdentity
  , quatNormalize
  , quatMul
  , quatAxisAngle
  , quatFromTo
  , paramSurface
  , paramSurfaceNum
  , transformMesh
  , rotateQuat
  , rotateAxis
  , rotateX
  , rotateY
  , rotateZ
  , rotateFromTo
  , scale3d
  , input
  , inputSvg
  , inputPdfPage
  , inputPdfDoc
  , pdfPage
  , inputImage
  , textLayout
  , textLayoutWithFont
  , texAsset
  , typstAsset
  , labelNode
  , label3dAt
  , textLabel3d
  , texLabel3d
  , typstLabel3d
  , intersectCurveSurface
  , segment3d
  , evalCurveAtArc
  , PathCmd (..)
  , Path2DItem (..)
  , StampedAsset2D (..)
  , Overlay2DLayer (..)
  , ConeAlign (..)
  , MarkerKind (..)
  , CurveMarker (..)
  , Marker3D (..)
  , Colormap (..)
  , moveTo
  , lineTo
  , cubicTo
  , quadTo
  , arcTo
  , closePath
  , path2dItem
  , path2d
  , svgPath
  , overlay2d
  , clipBy2d
  , stampAsset2d
  , render2dOverlay
  , startMarker
  , endMarker
  , midMarkers
  , stroke3dMarked
  , marker3d
  , cone
  , loft
  , polyhedron
  , revolve
  , extrude
  , instancedMesh
  , mat4FromPosDirScale
  , applyScalarColormap
  , setVertexColors
  , paramSurfaceWithScalar
  , MeshImportOpts (..)
  , defaultMeshImportOpts
  , importMesh3d
  , importObj
  , importStl
  , stroke3dColored
  , colorFunctionCurve
  , evalColormapHs
  , boundingBox
  , projectPoint
  , evalCurveTangent
  , evalCurveFrame
  , TuningSpec (..)
  , defaultTuning
  , tuning
  , cameraClip
  , shininess
  , creaseAngle
  , RevolveOptions (..)
  , defaultRevolve
  , revolveWith
  , SsiOptions (..)
  , defaultSsi
  , intersectSurfacesWith
  , AssetFlattenOpts (..)
  , defaultFlattenOpts
  , svgPathWith
  , textLayoutWithOpts
  , boolOpWithCrease
  , coneWithApexEps
  , applyScalarColormapRange
  , paramSurfaceWithScalarRange
  ) where

import MathDraw.Core.Geometry
import MathDraw.Core.Ops
import MathDraw.Core.Scene
import MathDraw.Core.Session
import MathDraw.Core.Types
import MathDraw.Std.Layout
  ( Diagram2D (..)
  , Viewport (..)
  , (|||)
  , (===)
  , cm
  , mm
  , strutX
  , strutY
  , viewport
  )
