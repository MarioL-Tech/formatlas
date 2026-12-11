#include <BRepBndLib.hxx>
#include <BRepMesh_IncrementalMesh.hxx>
#include <BRep_Tool.hxx>
#include <BRepTools.hxx>
#include <Bnd_Box.hxx>
#include <Poly_Triangulation.hxx>
#include <STEPControl_Reader.hxx>
#include <Standard_Failure.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>

#include <array>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <iostream>
#include <limits>
#include <locale>
#include <stdexcept>
#include <string>

namespace {
constexpr std::size_t triangle_limit = 300'000;

template<class Visit>
void for_each_face_mesh(const TopoDS_Shape& shape, Visit visit) {
    for (TopExp_Explorer explorer(shape, TopAbs_FACE); explorer.More(); explorer.Next()) {
        const auto& face = TopoDS::Face(explorer.Current());
        TopLoc_Location location;
        const auto triangulation = BRep_Tool::Triangulation(face, location);
        if (triangulation.IsNull() || triangulation->NbTriangles() == 0) {
            throw std::runtime_error("A STEP face could not be triangulated.");
        }
        visit(face, *triangulation, location.Transformation());
    }
}

std::size_t triangle_count(const TopoDS_Shape& shape) {
    std::size_t count = 0;
    for_each_face_mesh(shape, [&](const auto&, const auto& mesh, const auto&) {
        count += mesh.NbTriangles();
    });
    if (count == 0) throw std::runtime_error("No surfaces were found in this STEP file.");
    return count;
}

void write_binary_mesh(const TopoDS_Shape& shape, std::size_t count, bool preview,
                       const gp_Pnt& center, double scale) {
    static_assert(sizeof(float) == 4 && std::numeric_limits<float>::is_iec559);
    std::cout << "formatlas-mesh-v2\n" << count << (preview ? " preview\n" : " detail\n");
    for_each_face_mesh(shape, [&](const auto& face, const auto& mesh, const auto& transform) {
        for (int i = 1; i <= mesh.NbTriangles(); ++i) {
            int a, b, c;
            mesh.Triangle(i).Get(a, b, c);
            if (face.Orientation() == TopAbs_REVERSED) std::swap(b, c);
            std::array<unsigned char, 36> bytes;
            auto out = bytes.begin();
            for (const int node : {a, b, c}) {
                const auto point = mesh.Node(node).Transformed(transform);
                const auto xyz = (point.XYZ() - center.XYZ()) * scale;
                for (const double coordinate : {xyz.X(), xyz.Y(), xyz.Z()}) {
                    const auto value = static_cast<float>(coordinate);
                    std::uint32_t bits;
                    std::memcpy(&bits, &value, sizeof bits);
                    for (int shift = 0; shift < 32; shift += 8) {
                        *out++ = static_cast<unsigned char>(bits >> shift);
                    }
                }
            }
            std::cout.write(reinterpret_cast<const char*>(bytes.data()), bytes.size());
        }
    });
}

void mesh_step(const char* path) {
    STEPControl_Reader reader;
    if (reader.ReadFile(path) != IFSelect_RetDone || reader.TransferRoots() == 0) {
        throw std::runtime_error("Open Cascade could not read STEP geometry.");
    }

    const auto shape = reader.OneShape();
    Bnd_Box bounds;
    BRepBndLib::Add(shape, bounds, false);
    if (bounds.IsVoid() || bounds.IsOpen()) {
        throw std::runtime_error("The model has no finite bounds.");
    }
    const auto low = bounds.CornerMin();
    const auto high = bounds.CornerMax();
    const double diagonal = low.Distance(high);
    if (!std::isfinite(diagonal) || diagonal <= 0.0) {
        throw std::runtime_error("The model has no usable dimensions.");
    }
    const gp_Pnt center((low.XYZ() + high.XYZ()) * 0.5);
    for (const bool preview : {false, true}) {
        if (preview) {
            // OCCT reuses a finer mesh if it is still attached. Clean it before
            // remeshing, keeping triangulations on faces without exact geometry.
            BRepTools::Clean(shape);
        }
        BRepMesh_IncrementalMesh mesher(shape, diagonal * (preview ? 0.005 : 0.001),
                                        false, preview ? 0.75 : 0.35, true);
        const auto count = triangle_count(shape);
        if (count <= triangle_limit) {
            write_binary_mesh(shape, count, preview, center, 2.0 / diagonal);
            return;
        }
    }
    throw std::runtime_error("This STEP model exceeds the viewer's "
        + std::to_string(triangle_limit) + "-triangle limit even at preview detail.");
}
}

int main(int argc, char** argv) {
    if (argc != 2) {
        std::cerr << "Usage: formatlas-step-mesh FILE.step\n";
        return 2;
    }
    try {
        std::cout.imbue(std::locale::classic());
        mesh_step(argv[1]);
        return 0;
    } catch (const Standard_Failure& error) {
        std::cerr << "Open Cascade: " << error.GetMessageString() << '\n';
    } catch (const std::exception& error) {
        std::cerr << error.what() << '\n';
    }
    return 1;
}
