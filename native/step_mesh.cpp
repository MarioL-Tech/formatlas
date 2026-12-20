#include "dimensions.hpp"
#include "step_assembly.hpp"

#include <BRepBndLib.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepGProp.hxx>
#include <BRep_Builder.hxx>
#include <BRepLib_ToolTriangulatedShape.hxx>
#include <BRepMesh_IncrementalMesh.hxx>
#include <BRep_Tool.hxx>
#include <BRepTools.hxx>
#include <Bnd_Box.hxx>
#include <GProp_GProps.hxx>
#include <IGESControl_Reader.hxx>
#include <IGESData_IGESModel.hxx>
#include <Poly_Triangulation.hxx>
#include <STEPControl_Reader.hxx>
#include <Standard_Failure.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Iterator.hxx>

#include <cmath>
#include <cstdint>
#include <cstring>
#include <filesystem>
#include <iomanip>
#include <iostream>
#include <limits>
#include <locale>
#include <sstream>
#include <stdexcept>
#include <string>
#include <string_view>
#include <type_traits>

namespace {
constexpr std::size_t triangle_limit = 3'000'000;
constexpr std::size_t vertex_limit = 4'500'000;

template<class Visit>
void for_each_face_mesh(const TopoDS_Shape& shape, Visit visit) {
    for (TopExp_Explorer explorer(shape, TopAbs_FACE); explorer.More(); explorer.Next()) {
        const auto& face = TopoDS::Face(explorer.Current());
        TopLoc_Location location;
        const auto triangulation = BRep_Tool::Triangulation(face, location);
        if (triangulation.IsNull() || triangulation->NbTriangles() == 0) {
            throw std::runtime_error("A CAD face could not be triangulated.");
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
    if (size.triangles == 0) throw std::runtime_error("No surfaces were found in this CAD file.");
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
                       const gp_Pnt& center, double units_per_normalized, std::string_view unit) {
    const double scale = 1.0 / units_per_normalized;
    // Keep vertices shared within each CAD face, but not across sharp edges.
    std::cout << "formatlas-mesh-v4\n" << size.triangles << ' ' << size.vertices
              << (preview ? " preview " : " detail ") << unit << ' '
              << std::setprecision(std::numeric_limits<double>::max_digits10)
              << units_per_normalized << '\n';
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

// Set the target length unit to millimeters after reading the file and before
// transferring roots. The readers then handle the units declared in the file.
void set_millimeters(STEPControl_Reader& reader) {
    reader.SetSystemLengthUnit(1.0);
}

void set_millimeters(IGESControl_Reader& reader) {
    reader.IGESModel()->ChangeGlobalSection().SetCascadeUnit(1.0);
}

template<class Reader>
TopoDS_Shape read_exchange(const char* path, const char* error,
                           std::vector<Component>* components = nullptr) {
    Reader reader;
    if (reader.ReadFile(path) != IFSelect_RetDone) throw std::runtime_error(error);
    if constexpr (std::is_same_v<Reader, STEPControl_Reader>) {
        if (components && !check_step_assembly(reader)) components = nullptr;
    }
    set_millimeters(reader);
    if (reader.TransferRoots() == 0) throw std::runtime_error(error);
    const auto shape = reader.OneShape();
    if constexpr (std::is_same_v<Reader, STEPControl_Reader>) {
        if (components) *components = step_components(reader, shape);
    }
    return shape;
}

void write_components(const std::vector<Component>& components) {
    if (components.empty()) return;
    std::ostringstream table;
    table << "formatlas-components-v1\n";
    for (const auto& component : components) {
        std::size_t triangles = 0;
        if (!component.leaf.IsNull()) {
            for_each_face_mesh(component.leaf, [&](const auto&, const auto& mesh, const auto&) {
                triangles += mesh->NbTriangles();
            });
            if (!triangles) return; // Cannot map a surface-free item to a draw range.
        }
        table << component.depth << '\t' << triangles << '\t' << component.name << '\n';
    }
    std::cout << table.str();
}

TopoDS_Shape read_brep(const char* path) {
    TopoDS_Shape shape;
    BRep_Builder builder;
    if (!BRepTools::Read(shape, path, builder) || shape.IsNull()) {
        throw std::runtime_error("Open Cascade could not read BREP geometry.");
    }
    return shape;
}

// Check the imported shape, not just the converter's STEP entity counts.
void check_solids(const TopoDS_Shape& shape, std::string_view bodies, std::string_view faces) {
    std::size_t solids = 0, face_count = 0;
    if (!shape.IsNull() && shape.ShapeType() == TopAbs_SOLID) {
        solids = 1;
    } else if (!shape.IsNull() && shape.ShapeType() == TopAbs_COMPOUND) {
        for (TopoDS_Iterator part(shape); part.More(); part.Next()) {
            if (part.Value().ShapeType() != TopAbs_SOLID) {
                throw std::runtime_error("Expected only solid bodies in the converted part.");
            }
            ++solids;
        }
    }
    if (!solids || std::to_string(solids) != bodies) {
        throw std::runtime_error("Unexpected number of converted solid bodies.");
    }
    for (TopExp_Explorer face(shape, TopAbs_FACE); face.More(); face.Next()) ++face_count;
    if (!face_count || std::to_string(face_count) != faces || !BRepCheck_Analyzer(shape).IsValid()) {
        throw std::runtime_error("Converted solid geometry is incomplete or invalid.");
    }
}

// Compare the imported solid to the volume of the original saved body,
// never to a volume estimated from the display triangles.
void check_volume(const TopoDS_Shape& shape, const char* text) {
    std::size_t parsed = 0;
    const double expected = std::stod(text, &parsed);
    if (parsed != std::strlen(text) || !std::isfinite(expected) || expected <= 0) {
        throw std::runtime_error("Invalid source volume.");
    }
    GProp_GProps properties;
    BRepGProp::VolumeProperties(shape, properties, 1e-8);
    const double volume = properties.Mass();
    if (!std::isfinite(volume) || std::abs(volume - expected) > expected * 1e-5) {
        throw std::runtime_error("Converted volume disagrees with the saved solid.");
    }
}

// The viewer and measurement rays must share this frame, before any meshing.
ModelFrame model_frame(const TopoDS_Shape& shape) {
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
    return {gp_Pnt((low.XYZ() + high.XYZ()) * 0.5), diagonal * 0.5};
}

void mesh_shape(const TopoDS_Shape& shape, const ModelFrame& frame, std::string_view unit) {
    const double diagonal = frame.units_per_normalized * 2.0;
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
            write_binary_mesh(shape, size, preview, frame.center, frame.units_per_normalized, unit);
            return;
        }
    }
    throw std::runtime_error("This CAD model exceeds the viewer's mesh budget even at preview detail.");
}
}

int main(int argc, char** argv) {
    int arg = 1;
    const bool measure = arg < argc && std::string_view(argv[arg]) == "--measure";
    if (measure) ++arg;
    const bool converted = (argc == 5 || argc == 6) && std::string_view(argv[1]) == "--check-solids";
    if (converted) arg = argc - 1;
    const std::string_view option = argc - arg == 2 ? argv[arg++] : "";
    if (argc - arg != 1 || (!option.empty() && option != "--iges" && option != "--brep") ||
        (measure && !std::filesystem::path(argv[arg]).is_absolute())) {
        std::cerr << "Usage: formatlas-step-mesh [--iges|--brep|--check-solids BODIES FACES [VOLUME_MM3]] FILE\n"
                  << "       formatlas-step-mesh --measure [--iges|--brep] ABSOLUTE_FILE\n";
        return 2;
    }
    try {
        std::cout.imbue(std::locale::classic());
        const char* path = argv[arg];
        TopoDS_Shape shape;
        std::vector<Component> components;
        if (option == "--iges") {
            shape = read_exchange<IGESControl_Reader>(path, "Open Cascade could not read IGES geometry.");
        } else if (option == "--brep") {
            shape = read_brep(path);
        } else {
            shape = read_exchange<STEPControl_Reader>(path, "Open Cascade could not read STEP geometry.",
                                                      converted ? nullptr : &components);
        }
        if (converted) check_solids(shape, argv[2], argv[3]);
        if (converted && argc == 6) check_volume(shape, argv[4]);
        const auto frame = model_frame(shape);
        if (measure) measure_shape(shape, frame, components);
        else {
            mesh_shape(shape, frame, option == "--brep" ? "source" : "mm");
            write_components(components);
        }
        return 0;
    } catch (const Standard_Failure& error) {
        std::cerr << "Open Cascade: " << error.GetMessageString() << '\n';
    } catch (const std::exception& error) {
        std::cerr << error.what() << '\n';
    }
    return 1;
}
