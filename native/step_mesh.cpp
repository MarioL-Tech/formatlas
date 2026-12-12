#include <BRepBndLib.hxx>
#include <BRepLib_ToolTriangulatedShape.hxx>
#include <BRepMesh_IncrementalMesh.hxx>
#include <BRep_Tool.hxx>
#include <BRepTools.hxx>
#include <Bnd_Box.hxx>
#include <Poly_Triangulation.hxx>
#include <STEPControl_Reader.hxx>
#include <Standard_Failure.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>

#include <cmath>
#include <cstdint>
#include <cstring>
#include <iostream>
#include <limits>
#include <locale>
#include <stdexcept>
#include <string>

namespace {
constexpr std::size_t triangle_limit = 2'000'000;
constexpr std::size_t vertex_limit = 3'000'000;

template<class Visit>
void for_each_face_mesh(const TopoDS_Shape& shape, Visit visit) {
    for (TopExp_Explorer explorer(shape, TopAbs_FACE); explorer.More(); explorer.Next()) {
        const auto& face = TopoDS::Face(explorer.Current());
        TopLoc_Location location;
        const auto triangulation = BRep_Tool::Triangulation(face, location);
        if (triangulation.IsNull() || triangulation->NbTriangles() == 0) {
            throw std::runtime_error("A STEP face could not be triangulated.");
        }
        visit(face, triangulation, location.Transformation());
    }
}

struct MeshSize { std::size_t triangles = 0, vertices = 0; };

MeshSize mesh_size(const TopoDS_Shape& shape) {
    MeshSize size;
    for_each_face_mesh(shape, [&](const auto&, const auto& mesh, const auto&) {
        size.triangles += mesh->NbTriangles();
        size.vertices += mesh->NbNodes();
    });
    if (size.triangles == 0) throw std::runtime_error("No surfaces were found in this STEP file.");
    return size;
}

void write_u32(std::uint32_t value) {
    const unsigned char bytes[] = {
        static_cast<unsigned char>(value), static_cast<unsigned char>(value >> 8),
        static_cast<unsigned char>(value >> 16), static_cast<unsigned char>(value >> 24),
    };
    std::cout.write(reinterpret_cast<const char*>(bytes), sizeof bytes);
}

void write_xyz(const gp_XYZ& xyz) {
    static_assert(sizeof(float) == 4 && std::numeric_limits<float>::is_iec559);
    for (const double coordinate : {xyz.X(), xyz.Y(), xyz.Z()}) {
        const auto value = static_cast<float>(coordinate);
        std::uint32_t bits;
        std::memcpy(&bits, &value, sizeof bits);
        write_u32(bits);
    }
}

void write_binary_mesh(const TopoDS_Shape& shape, MeshSize size, bool preview,
                       const gp_Pnt& center, double scale) {
    // Keep vertices shared within each CAD face, but not across sharp edges.
    std::cout << "formatlas-mesh-v3\n" << size.triangles << ' ' << size.vertices
              << (preview ? " preview\n" : " detail\n");
    for_each_face_mesh(shape, [&](const auto& face, const auto& mesh, const auto& transform) {
        const auto forward = TopoDS::Face(face.Located(TopLoc_Location()).Oriented(TopAbs_FORWARD));
        if (mesh->HasUVNodes() && !BRep_Tool::Surface(forward).IsNull()) {
            BRepLib_ToolTriangulatedShape::ComputeNormals(forward, mesh);
        } else if (!mesh->HasNormals()) {
            mesh->ComputeNormals();
        }
        for (int i = 1; i <= mesh->NbNodes(); ++i) {
            const auto point = mesh->Node(i).Transformed(transform);
            auto normal = mesh->Normal(i).Transformed(transform);
            if (face.Orientation() == TopAbs_REVERSED) normal.Reverse();
            write_xyz((point.XYZ() - center.XYZ()) * scale);
            write_xyz(normal.XYZ());
        }
    });
    std::uint32_t base = 0;
    for_each_face_mesh(shape, [&](const auto& face, const auto& mesh, const auto& transform) {
        for (int i = 1; i <= mesh->NbTriangles(); ++i) {
            int a, b, c;
            mesh->Triangle(i).Get(a, b, c);
            if (face.Orientation() == TopAbs_REVERSED) std::swap(b, c);
            if (transform.IsNegative()) std::swap(b, c);
            for (const int node : {a, b, c}) write_u32(base + node - 1);
        }
        base += mesh->NbNodes();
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
        BRepMesh_IncrementalMesh mesher(shape, diagonal * (preview ? 0.001 : 0.0004),
                                        false, preview ? 0.35 : 0.20, true);
        const auto size = mesh_size(shape);
        if (size.triangles <= triangle_limit && size.vertices <= vertex_limit) {
            write_binary_mesh(shape, size, preview, center, 2.0 / diagonal);
            return;
        }
    }
    throw std::runtime_error("This STEP model exceeds the viewer's mesh budget even at preview detail.");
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
