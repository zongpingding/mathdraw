-- TeX-style irreducible microkernel facade for MathDraw (Core / Protocol v10).
-- Zero presets, zero defaults, zero syntax sugar, zero Std dependencies.
module MathDraw.Core
  ( -- * Fundamental value types
    Pt2
  , Vec2
  , Pt3
  , Vec3
  , Mat4
  , Plane3D
  , Color (..)
  , Viewport (..)
  , DrawError (..)

    -- * Opaque carrier types
  , Draw
  , Mesh3D
  , Region2
  , Wrapped3D
  , Asset2D
  , PdfDoc
  , Box2D

    -- * Runtime session and lexical scope
  , Session
  , withSession
  , runInSession
  , runMathDraw
  , withScope
  , ScopeExit (..)
  , ResourceRef
  , boxResources
  , meshResource
  , regionResource
  , wrappedResource
  , assetResource
  , pdfDocResource
  , preparedResource
  , drawError

    -- * 3D mesh constructors (10)
  , CylinderSpec (..)
  , SphereSpec (..)
  , ConeSpec (..)
  , ParamGridSpec (..)
  , LoftSpec (..)
  , ExtrudeSpec (..)
  , ProfileRegion (..)
  , Profile2D (..)
  , SweepSpec (..)
  , RevolveSpec (..)
  , MeshImportSpec (..)
  , meshCylinder
  , meshSphere
  , meshCone
  , meshParamSurface
  , meshPolyhedron
  , meshRevolve
  , meshLoft
  , meshRegion
  , meshSweep
  , meshImport

    -- * 2D regularized regions (6)
  , FillRule (..)
  , RegionOp (..)
  , PointClass (..)
  , Field2Spec (..)
  , regionFromPath
  , regionFromAsset
  , regionFromField
  , regionBool
  , regionComponents
  , regionSign
  , regionSignedDistance

    -- * 3D mesh transforms, attributes and spatial operators (6)
  , GeometrySolver (..)
  , BoolOp (..)
  , BoolSpec (..)
  , PlaneCutSpec (..)
  , ImplicitCutSpec (..)
  , Cutter (..)
  , SplitSpec (..)
  , SplitResult (..)
  , meshTransform
  , meshInstanced
  , meshSetVertexColors
  , Field3Spec (..)
  , FieldBoundaryMode (..)
  , SdfSignMode (..)
  , meshUpdateVertices
  , meshFromField3D
  , meshFromImplicit
  , meshSignedDistance3D
  , meshSignedField3D
  , meshSplit
  , meshBool
  , meshProject

    -- * Spatial intersections and geometric queries (5)
  , SceneMeasure (..)
  , Curve3D (..)
  , ImplicitEq (..)
  , SsiSpec (..)
  , SsiBackend (..)
  , SsiCompleteness (..)
  , SsiResult (..)
  , intersectSurfaces
  , intersectCurveSurface
  , meshBounds
  , projectPoint
  , measureScene

    -- * 2D assets, text runs, import and pure accessors
  , AssetImportKind (..)
  , FormulaBackend (..)
  , AssetFlattenSpec (..)
  , FontSource (..)
  , FontSpec (..)
  , TextDirection (..)
  , ShapingSpec (..)
  , TextSpec (..)
  , TextMetrics (..)
  , GlyphId
  , GlyphRun
  , GlyphTransform (..)
  , PositionedGlyph (..)
  , TextMapping (..)
  , PositionedRunSpec (..)
  , PathCmd (..)
  , Path2DItem (..)
  , PixelFormat (..)
  , PixelSpec (..)
  , assetImport
  , pdfDocOpen
  , pdfDocPage
  , assetFormula
  , shapeText
  , glyphRunFromPositioned
  , glyphRunMetrics
  , glyphRunItems
  , glyphRunResource
  , assetGlyphRun
  , glyphOutline
  , glyphRunOutlines
  , assetPath
  , assetSvgPath
  , assetPixels
  , assetSizePt
  , pdfDocPageCount

    -- * Surface UV wrapping and unwrapping (2)
  , UVRect (..)
  , WrapSpec (..)
  , WrapBack (..)
  , WrapStyle (..)
  , WrapSource (..)
  , UVItem (..)
  , UVView (..)
  , wrapOnto
  , unwrapUV

    -- * Pure scene assembly, view specification and 2D box layout (4 pure box ops)
  , LineJoin (..)
  , LineCap (..)
  , StrokeStyle (..)
  , TransparencyMode (..)
  , ShadingMode (..)
  , MeshEdge (..)
  , MaterialSpec (..)
  , SilhouetteSpec (..)
  , LightingSpec (..)
  , CameraSpec (..)
  , LineVisibility (..)
  , FogSpec (..)
  , RenderSpec (..)
  , ViewSpec (..)
  , ConeAlign (..)
  , MarkerKind (..)
  , CurveMarker (..)
  , Marker3D (..)
  , Label3D (..)
  , StampedAsset2D (..)
  , OverlayNode (..)
  , Overlay2DLayer (..)
  , MeshNode (..)
  , CurveNode (..)
  , Scene3D (..)
  , hcat
  , vcat
  , strutX
  , strutY

    -- * Prepared frames
  , PreparedScene
  , MeshNodeId
  , NodeUpdate (..)
  , preparedMeshNodes
  , prepareScene
  , renderPreparedFrame
  , measurePreparedFrame

    -- * Rendering and shipout (6)
  , TexLabel (..)
  , PdfTextMode (..)
  , PdfSpec (..)
  , PdfReport (..)
  , PdfFont (..)
  , PdfOccurrence (..)
  , CoordMode (..)
  , PlaybackMode (..)
  , ExportPolicy (..)
  , MdvaSpec (..)
  , AnimReport (..)
  , RdoProfile (..)
  , ScalarChannel (..)
  , IsoBandSpec (..)
  , ContourSpec (..)
  , TriVectorizeMode (..)
  , RasterPolicy (..)
  , BoxTransformSpec (..)
  , renderScene
  , renderOverlay
  , transformBox
  , stackBoxes
  , shipoutPdf
  , shipoutSvg
  , shipoutGlb
  , beginAnim
  , pushAnimFrame
  , finishAnim
  , abortAnim
  , shipoutMdva
  ) where

import MathDraw.Core.Layout
import MathDraw.Core.Ops
import MathDraw.Core.Scene
import MathDraw.Core.Session
import MathDraw.Core.Text
import MathDraw.Core.Types
