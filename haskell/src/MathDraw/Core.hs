module MathDraw.Core
  ( (|>)
  , (|||)
  , (===)
  , Draw
  , DrawError (..)
  , drawError
  , Pt2
  , Pt3
  , Vec3
  , Color (..)
  , StrokeStyle (..)
  , TransparencyMode (..)
  , ShadingMode (..)
  , GeometrySolver (..)
  , MeshEdge (..)
  , strokeHairline
  , FogSpec (..)
  , MaterialSpec (..)
  , LightingSpec (..)
  , CameraSpec (..)
  , CylinderSpec (..)
  , SphereSpec (..)
  , CutSpec (..)
  , CutResult (..)
  , UVRect (..)
  , WrapSpec (..)
  , Profile2D (..)
  , SweepSpec (..)
  , ImplicitEq (..)
  , Geometry3D
  , Wrapped3D
  , Curve3D
  , Curve3DData (..)
  , styledCurve
  , Scene3D
  , sceneCurves
  , Diagram2D
  , Viewport (..)
  , runMathDraw
  , runMathDrawDefault
  , defaultCylinder
  , defaultSphere
  , defaultCut
  , defaultWrap
  , defaultSweep
  , defaultMaterial
  , defaultLighting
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
  , engineeringLines
  , translate3d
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
  , LineVisibility (..)
  , RenderSpec (..)
  , defaultRender
  , renderWith
  , Plane3D
  , BoolOp (..)
  , FormulaLayout2D (..)
  , orthoCamera
  , hiddenSilhouette
  , silhouetteWith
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
  , outputPdf
  , TexLabel (..)
  , outputPdfTex
  , outputSvg
  , outputGlb
  , viewport
  , mm
  , cm
  , strutX
  , strutY
  , Asset2D
  , assetWidthPt
  , assetHeightPt
  , PdfDoc
  , pdfPageCount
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
  , RasterSpec (..)
  , PixelFormat (..)
  , rasterImage2d
  , render2dOverlay
  , startMarker
  , endMarker
  , midMarkers
  , stroke3dMarked
  , marker3d
  , ConeSpec (..)
  , defaultCone
  , LoftSpec (..)
  , defaultLoft
  , ExtrudeSpec (..)
  , defaultExtrude
  , BoolSpec (..)
  , defaultBool
  , SilhouetteSpec (..)
  , defaultSilhouette
  , TextLayoutSpec (..)
  , defaultTextLayout
  , ProfileRegion (..)
  , simpleRegion
  , polygonWithHoles
  , cone
  , loft
  , polyhedron
  , revolve
  , extrude
  , extrudeAsset
  , instancedMesh
  , mat4FromPosDirScale
  , applyScalarColormap
  , setVertexColors
  , paramSurfaceWithScalar
  , MeshImportSpec (..)
  , defaultMeshImport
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
  , RevolveSpec (..)
  , defaultRevolve
  , revolveWith
  , SsiSpec (..)
  , defaultSsi
  , intersectSurfacesWith
  , AssetFlattenSpec (..)
  , defaultAssetFlatten
  , svgPathWith
  , textLayoutWith
  , boolOpWith
  , ScalarRange (..)
  , ScalarSpec (..)
  , defaultScalar
  ) where

import MathDraw.Core.Geometry
import MathDraw.Core.Ops
import MathDraw.Core.Scene
import MathDraw.Core.Session
import MathDraw.Core.Types
import MathDraw.Std.Layout
  ( Diagram2D
  , Viewport (..)
  , (|||)
  , (===)
  , cm
  , mm
  , strutX
  , strutY
  , viewport
  )
