// 3D Wolfram scene -> vector PDF using GL2PS without any OpenGL context.
// Usage: ./render scene.txt output.pdf [azimuth_deg=-55] [elevation_deg=28]
// Input:  tri x1 y1 z1 x2 y2 z2 x3 y3 z3 r g b
//         line x1 y1 z1 x2 y2 z2 r g b width
// All coordinates above are *world-space*. We project to window-space here.

#include <gl2ps.h>

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <iomanip>
#include <iostream>
#include <sstream>
#include <stdexcept>
#include <string>
#include <vector>

struct Vec3 {
  double x{}, y{}, z{};
};
struct RGB {
  double r{}, g{}, b{};
};
struct Primitive {
  bool is_line{};
  Vec3 points[3]{};
  RGB color{};
  double width{1.0};
};

Vec3 operator+(Vec3 a, Vec3 b) { return {a.x+b.x, a.y+b.y, a.z+b.z}; }
Vec3 operator-(Vec3 a, Vec3 b) { return {a.x-b.x, a.y-b.y, a.z-b.z}; }
Vec3 operator*(Vec3 a, double k) { return {a.x*k, a.y*k, a.z*k}; }
double dot(Vec3 a, Vec3 b) { return a.x*b.x + a.y*b.y + a.z*b.z; }
Vec3 cross(Vec3 a, Vec3 b) {
  return {a.y*b.z-a.z*b.y, a.z*b.x-a.x*b.z, a.x*b.y-a.y*b.x};
}
Vec3 unit(Vec3 v) {
  const double n = std::sqrt(dot(v,v));
  if (n < 1e-12) throw std::runtime_error("Zero-length camera vector");
  return v*(1.0/n);
}

struct Camera {
  // Angles specify the direction from the scene towards the viewer.
  static constexpr int width = 840, height = 620;
  Vec3 right, up, towards_viewer;
  Vec3 center{0.2, 0.0, 0.0};
  double scale = 140.0;
  explicit Camera(double azimuth_deg, double elevation_deg) {
    constexpr double pi = 3.14159265358979323846;
    const double a = azimuth_deg*pi/180.0;
    const double e = elevation_deg*pi/180.0;
    towards_viewer = unit({std::cos(e)*std::cos(a),
                           std::cos(e)*std::sin(a), std::sin(e)});
    right = unit(cross(Vec3{0., 0., 1.}, towards_viewer));
    up = unit(cross(towards_viewer, right));
  }
  Vec3 project(Vec3 world) const {
    const Vec3 p = world - center;
    // GL2PS wants OpenGL-like WINDOW coordinates, not a 3D world position.
    // A smaller z is closer to the viewer. Here z stays inside [0,1].
    const double z = 0.5 - dot(p, towards_viewer)*0.09;
    if (z < 0.0 || z > 1.0)
      throw std::runtime_error("Depth outside [0,1]; change camera depth scale");
    return {width*0.5 + scale*dot(p,right),
            height*0.5 + scale*dot(p,up), z};
  }
};

std::vector<Primitive> load(const std::string& filename) {
  std::ifstream in(filename);
  if (!in) throw std::runtime_error("Cannot open scene: " + filename);
  std::string line;
  int number=0;
  bool header=false;
  std::vector<Primitive> result;
  while (std::getline(in,line)) {
    ++number;
    if (line.empty() || line[0]=='#') continue;
    if (!header) {
      if (line != "WGL2PS 1") throw std::runtime_error("Invalid scene header");
      header=true; continue;
    }
    std::istringstream ss(line);
    std::string type;
    ss >> type;
    Primitive p;
    if (type == "tri") {
      p.is_line=false;
      for (auto& point : p.points) {
        if (!(ss >> point.x >> point.y >> point.z))
          throw std::runtime_error("Malformed tri at line " + std::to_string(number));
      }
    } else if (type == "line") {
      p.is_line=true;
      for (int j=0;j<2;++j) {
        if (!(ss >> p.points[j].x >> p.points[j].y >> p.points[j].z))
          throw std::runtime_error("Malformed line at line " + std::to_string(number));
      }
    } else {
      throw std::runtime_error("Unknown primitive at line " + std::to_string(number));
    }
    if (!(ss >> p.color.r >> p.color.g >> p.color.b))
      throw std::runtime_error("Malformed RGB at line " + std::to_string(number));
    if (p.is_line && !(ss >> p.width))
      throw std::runtime_error("Missing line width at line " + std::to_string(number));
    std::string junk;
    if (ss >> junk) throw std::runtime_error("Unexpected field at line " + std::to_string(number));
    result.push_back(p);
  }
  if (!header || result.empty()) throw std::runtime_error("Empty or invalid scene");
  return result;
}

GL2PSvertex vertex(Vec3 world, RGB c, const Camera& camera) {
  const Vec3 w = camera.project(world);
  GL2PSvertex out{};
  out.xyz[0] = static_cast<GLfloat>(w.x);
  out.xyz[1] = static_cast<GLfloat>(w.y);
  out.xyz[2] = static_cast<GLfloat>(w.z);
  out.rgba[0] = static_cast<GLfloat>(std::clamp(c.r,0.0,1.0));
  out.rgba[1] = static_cast<GLfloat>(std::clamp(c.g,0.0,1.0));
  out.rgba[2] = static_cast<GLfloat>(std::clamp(c.b,0.0,1.0));
  out.rgba[3] = 1.0f;
  return out;
}

void emit(const Primitive& p, const Camera& camera) {
  GL2PSvertex vertices[3]{};
  const int count = p.is_line ? 2 : 3;
  for (int j=0; j<count; ++j) vertices[j]=vertex(p.points[j], p.color, camera);
  // This call submits projected screen primitives without any GL context.
  gl2psAddPolyPrimitive(p.is_line ? GL2PS_LINE : GL2PS_TRIANGLE,
                       static_cast<GLshort>(count), vertices,
                       /*offset*/0, /*ofactor*/0.0f, /*ounits*/0.0f,
                       /*stipple pattern*/0xffff, /*stipple factor*/1,
                       static_cast<GLfloat>(p.is_line ? p.width : 1.0),
                       GL2PS_LINE_CAP_ROUND, GL2PS_LINE_JOIN_ROUND,
                       /*boundary*/0);
}

int main(int argc, char** argv) {
  if (argc < 3 || argc > 5) {
    std::cerr << "Usage: " << argv[0]
              << " scene.txt output.pdf [azimuth_deg=-55] [elevation_deg=28]\n";
    return 2;
  }
  try {
    const std::string filename=argv[2];
    const auto primitives=load(argv[1]);
    const Camera camera(argc>3 ? std::stod(argv[3]) : -55.0,
                        argc>4 ? std::stod(argv[4]) : 28.0);
    // Validate projections before creating an output file.
    for (const auto& p: primitives) {
      for (int j=0;j<(p.is_line?2:3);++j) camera.project(p.points[j]);
    }
    const int format = filename.size()>=4 &&
      filename.substr(filename.size()-4)==".svg" ? GL2PS_SVG : GL2PS_PDF;
    FILE *fp=std::fopen(filename.c_str(),"wb");
    if (!fp) throw std::runtime_error("Cannot create: "+filename);
    GLint viewport[4]={0,0,Camera::width,Camera::height};
    // Required: NO_OPENGL_CONTEXT + NO_BLENDING + GL_RGBA.
    const GLint options = GL2PS_NO_OPENGL_CONTEXT | GL2PS_NO_BLENDING |
                          GL2PS_OCCLUSION_CULL | GL2PS_COMPRESS;
    const GLint begin = gl2psBeginPage("Wolfram GL2PS demo", "Wolfram + GL2PS",
      viewport, format, GL2PS_BSP_SORT, options,
      GL_RGBA, 0, nullptr, 0, 0, 0,
      /* feedback buffer: not used in no-context mode */0, fp,
      filename.c_str());
    if (begin != GL2PS_SUCCESS) {
      std::fclose(fp);
      throw std::runtime_error("gl2psBeginPage failed (code " +
                               std::to_string(begin) + ")");
    }
    for (const auto& p : primitives) emit(p,camera);
    const GLint end=gl2psEndPage();
    std::fclose(fp);
    if (end != GL2PS_SUCCESS)
      throw std::runtime_error("gl2psEndPage failed (code " +
                               std::to_string(end) + ")");
    std::cout << "Wrote vector " << filename << " with "
              << primitives.size() << " primitives.\n";
  } catch (const std::exception& e) {
    std::cerr << "Error: " << e.what() << "\n";
    return 1;
  }
  return 0;
}
