#include <BRepBndLib.hxx>
#include <BRepMesh_IncrementalMesh.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <Poly_Triangulation.hxx>
#include <STEPControl_Reader.hxx>
#include <Standard_Failure.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>

#include <array>
#include <cmath>
#include <iostream>
#include <locale>
#include <stdexcept>
#include <string>
#include <vector>

namespace {
constexpr std::size_t triangle_limit = 300'000;
using Triangle = std::array<gp_Pnt, 3>;

std::vector<Triangle> mesh_step(const char* path) {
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
    BRepMesh_IncrementalMesh mesher(shape, diagonal * 0.001, false, 0.35);

    std::vector<Triangle> result;
    for (TopExp_Explorer explorer(shape, TopAbs_FACE); explorer.More(); explorer.Next()) {
        const auto& face = TopoDS::Face(explorer.Current());
        TopLoc_Location location;
        const auto triangulation = BRep_Tool::Triangulation(face, location);
        if (triangulation.IsNull()) {
            throw std::runtime_error("A STEP face could not be triangulated.");
        }
        for (int i = 1; i <= triangulation->NbTriangles(); ++i) {
            if (result.size() == triangle_limit) {
                throw std::runtime_error("This STEP model exceeds the viewer's "
                    + std::to_string(triangle_limit) + "-triangle limit.");
            }
            int a, b, c;
            triangulation->Triangle(i).Get(a, b, c);
            if (face.Orientation() == TopAbs_REVERSED) std::swap(b, c);
            Triangle triangle;
            const std::array<int, 3> nodes{a, b, c};
            for (std::size_t j = 0; j < nodes.size(); ++j) {
                const auto point = triangulation->Node(nodes[j]).Transformed(location.Transformation());
                triangle[j] = gp_Pnt((point.XYZ() - center.XYZ()) * (2.0 / diagonal));
            }
            result.push_back(triangle);
        }
    }
    if (result.empty()) throw std::runtime_error("No surfaces were found in this STEP file.");
    return result;
}
}

int main(int argc, char** argv) {
    if (argc != 2) {
        std::cerr << "Usage: formatlas-step-mesh FILE.step\n";
        return 2;
    }
    try {
        std::cout.imbue(std::locale::classic());
        const auto mesh = mesh_step(argv[1]);
        std::cout << "formatlas-mesh-v1\n" << mesh.size() << '\n';
        for (const auto& triangle : mesh) {
            for (const auto& point : triangle) {
                std::cout << point.X() << ' ' << point.Y() << ' ' << point.Z() << ' ';
            }
            std::cout << '\n';
        }
        return 0;
    } catch (const Standard_Failure& error) {
        std::cerr << "Open Cascade: " << error.GetMessageString() << '\n';
    } catch (const std::exception& error) {
        std::cerr << error.what() << '\n';
    }
    return 1;
}
