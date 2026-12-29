#include "dimensions.hpp"
#include "step_assembly.hpp"
#include "step_colors.hpp"

#include <BRepAdaptor_Surface.hxx>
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
#include <Geom_BSplineSurface.hxx>
#include <IGESControl_Reader.hxx>
#include <IGESData_IGESModel.hxx>
#include <Poly_Triangulation.hxx>
#include <STEPControl_Reader.hxx>
#include <Standard_Failure.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Iterator.hxx>
#include <gp_Cone.hxx>
#include <gp_Quaternion.hxx>
#include <gp_Sphere.hxx>
#include <gp_Torus.hxx>
#include <gp_Vec.hxx>

#include <charconv>
#include <cmath>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <fcntl.h>
#include <filesystem>
#include <fstream>
#include <iomanip>
#include <iostream>
#include <limits>
#include <locale>
#include <poll.h>
#include <signal.h>
#include <sstream>
#include <stdexcept>
#include <string>
#include <string_view>
#include <sys/stat.h>
#include <type_traits>
#include <unistd.h>

namespace {
constexpr std::size_t triangle_limit = 3'000'000;
constexpr std::size_t vertex_limit = 4'500'000;

// Linux sends SIGIO when the last writer of this dedicated pipe closes.
// The tab never sends data. Stop even inside TransferRoots or a blocked
// write, without making OCCT's single-threaded transfer pay for a thread.
bool watch_tab() {
    struct stat input{};
    if (fstat(STDIN_FILENO, &input) != 0 || !S_ISFIFO(input.st_mode)) return false;
    struct sigaction cancel{};
    cancel.sa_handler = [](int) { std::_Exit(1); };
    sigemptyset(&cancel.sa_mask);
    sigset_t signals;
    sigemptyset(&signals);
    sigaddset(&signals, SIGIO);
    const int flags = fcntl(STDIN_FILENO, F_GETFL);
    if (flags == -1 || sigaction(SIGIO, &cancel, nullptr) != 0 ||
        sigprocmask(SIG_UNBLOCK, &signals, nullptr) != 0 ||
        fcntl(STDIN_FILENO, F_SETOWN, getpid()) == -1 ||
        fcntl(STDIN_FILENO, F_SETFL, flags | O_ASYNC) == -1) return false;

    // Arm first, then catch a tab already closed before registration.
    pollfd tab{STDIN_FILENO, POLLIN, 0};
    return poll(&tab, 1, 0) == 0;
}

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

class MeshWriter {
    unsigned char bytes[32768];
    std::size_t used = 0;

public:
    void flush() {
        std::cout.write(reinterpret_cast<const char*>(bytes), used);
        used = 0;
    }

    void word(std::uint32_t value) {
        if (used == sizeof bytes) flush();
        bytes[used++] = static_cast<unsigned char>(value);
        bytes[used++] = static_cast<unsigned char>(value >> 8);
        bytes[used++] = static_cast<unsigned char>(value >> 16);
        bytes[used++] = static_cast<unsigned char>(value >> 24);
    }

    void xyz(const gp_XYZ& xyz) {
        static_assert(sizeof(float) == 4 && std::numeric_limits<float>::is_iec559);
        for (const double coordinate : {xyz.X(), xyz.Y(), xyz.Z()}) {
            const auto value = static_cast<float>(coordinate);
            std::uint32_t bits;
            std::memcpy(&bits, &value, sizeof bits);
            word(bits);
        }
    }
};

void write_binary_mesh(const TopoDS_Shape& shape, MeshSize size, bool preview,
                       const gp_Pnt& center, double units_per_normalized, std::string_view unit) {
    MeshWriter writer;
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
            writer.xyz((point.XYZ() - center.XYZ()) * scale);
            writer.xyz(normal.XYZ());
        }
    });
    std::uint32_t base = 0;
    for_each_face_mesh(shape, [&](const auto& face, const auto& mesh, const auto& transform) {
        for (int i = 1; i <= mesh->NbTriangles(); ++i) {
            int a, b, c;
            mesh->Triangle(i).Get(a, b, c);
            if (face.Orientation() == TopAbs_REVERSED) std::swap(b, c);
            if (transform.IsNegative()) std::swap(b, c);
            for (const int node : {a, b, c}) writer.word(base + node - 1);
        }
        base += mesh->NbNodes();
    });
    writer.flush();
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
                           std::vector<Component>* components = nullptr,
                           FaceColors* colors = nullptr) {
    Reader reader;
    if (reader.ReadFile(path) != IFSelect_RetDone) throw std::runtime_error(error);
    bool assembly = false;
    if constexpr (std::is_same_v<Reader, STEPControl_Reader>)
        assembly = components && check_step_assembly(reader);
    set_millimeters(reader);
    if (reader.TransferRoots() == 0) throw std::runtime_error(error);
    const auto shape = reader.OneShape();
    if constexpr (std::is_same_v<Reader, STEPControl_Reader>) {
        if (assembly) *components = step_components(reader, shape);
        if (colors && components && (!assembly || !components->empty())) {
            try {
                *colors = step_colors(reader, shape, *components);
            } catch (const Standard_Failure&) {
                // Optional presentation data must not prevent geometry import.
            }
        }
    }
    return shape;
}

void write_colors(const TopoDS_Shape& shape, const FaceColors& colors) {
    if (colors.empty()) return;
    std::cout << "formatlas-colors-v1\n";
    std::vector<FaceColor> block;
    std::size_t index = 0;
    for_each_face_mesh(shape, [&](const auto&, const auto& mesh, const auto&) {
        block.assign(mesh->NbNodes(), colors.at(index++));
        std::cout.write(reinterpret_cast<const char*>(block.data()), block.size() * sizeof(FaceColor));
    });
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

std::istringstream read_placement_line(std::istream& input) {
    // Room even for finite doubles written out in full decimal notation.
    char line[4096];
    if (!input.getline(line, sizeof line)) {
        throw std::runtime_error("Missing or oversized FreeCAD placement line.");
    }
    const auto length = input.gcount() - (input.eof() ? 0 : 1); // Exclude the newline.
    std::istringstream fields(std::string(line, length));
    fields.imbue(std::locale::classic());
    return fields;
}

double read_placement_number(std::istream& fields) {
    std::string token;
    fields >> token;
    std::istringstream number(token);
    number.imbue(std::locale::classic());
    double value;
    if (!(number >> value) || !number.eof() || !std::isfinite(value)) {
        throw std::runtime_error("Invalid FreeCAD placement number.");
    }
    return value;
}

TopoDS_Shape read_freecad(const std::filesystem::path& directory, std::vector<Component>& components) {
    constexpr int part_limit = 128;
    constexpr double quaternion_tolerance = 1e-6;
    std::ifstream input(directory / "placements", std::ios::binary);
    if (!input) throw std::runtime_error("Could not open FreeCAD placements.");
    auto header = read_placement_line(input);
    std::string count, extra;
    header >> count;
    int parts = 0;
    const auto end = count.data() + count.size();
    const auto parsed = std::from_chars(count.data(), end, parts);
    if (parsed.ec != std::errc{} || parsed.ptr != end || parts < 1 || parts > part_limit || (header >> extra)) {
        throw std::runtime_error("Invalid FreeCAD part count.");
    }

    TopoDS_Compound compound;
    BRep_Builder builder;
    builder.MakeCompound(compound);
    components.push_back({0, "FreeCAD", {}});
    for (int i = 0; i < parts; ++i) {
        auto fields = read_placement_line(input);
        std::string replace;
        if (!(fields >> replace) || (replace != "0" && replace != "1")) {
            throw std::runtime_error("Invalid FreeCAD placement replace flag.");
        }
        const double tx = read_placement_number(fields);
        const double ty = read_placement_number(fields);
        const double tz = read_placement_number(fields);
        const double qx = read_placement_number(fields);
        const double qy = read_placement_number(fields);
        const double qz = read_placement_number(fields);
        const double qw = read_placement_number(fields);
        const double norm = std::hypot(std::hypot(qx, qy), std::hypot(qz, qw));
        if (std::abs(norm - 1.0) > quaternion_tolerance || (fields >> extra)) {
            throw std::runtime_error("Invalid FreeCAD placement record or quaternion.");
        }

        gp_Trsf transform;
        transform.SetTransformation(gp_Quaternion(qx / norm, qy / norm, qz / norm, qw / norm),
                                    gp_Vec(tx, ty, tz));
        const TopLoc_Location placement(transform);
        const auto name = std::to_string(i);
        const auto saved = read_brep((directory / (name + ".brp")).string().c_str());
        // A group prepends its transform; a link can instead replace the saved top-level location.
        const auto placed = replace == "0" ? saved.Moved(placement) : saved.Located(placement);
        if (!TopExp_Explorer(placed, TopAbs_FACE).More() || !BRepCheck_Analyzer(placed).IsValid()) {
            throw std::runtime_error("FreeCAD part " + name + " has no surfaces or has invalid geometry.");
        }
        builder.Add(compound, placed);
        components.push_back({1, name, placed});
    }
    if (input.peek() != std::char_traits<char>::eof() || input.bad()) {
        throw std::runtime_error("Unexpected data after FreeCAD placement records.");
    }
    return compound;
}

// Check the imported shape, not just the converter's STEP entity counts.
void check_solids(const TopoDS_Shape& shape, std::string_view bodies, std::string_view faces,
                  bool check_face_records) {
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
    if (check_face_records && (solids != 1 || face_count < 1 || face_count > 512)) {
        throw std::runtime_error("Face checks require one solid with 1 to 512 faces.");
    }
    if (!face_count || std::to_string(face_count) != faces || !BRepCheck_Analyzer(shape).IsValid()) {
        throw std::runtime_error("Converted solid geometry is incomplete or invalid.");
    }
}

bool matches_property(double actual, double expected) {
    return std::isfinite(actual) && std::abs(actual - expected) <= expected * 1e-5;
}

// Compare the imported solid to the volume of the original saved body,
// never to a volume estimated from the display triangles.
void check_volume(const TopoDS_Shape& shape, double expected) {
    if (!std::isfinite(expected) || expected <= 0) {
        throw std::runtime_error("Invalid source volume.");
    }
    GProp_GProps properties;
    BRepGProp::VolumeProperties(shape, properties, 1e-8);
    if (!matches_property(properties.Mass(), expected)) {
        throw std::runtime_error("Converted volume disagrees with the saved solid.");
    }
}

bool read_number(std::istringstream& input, double& value) {
    // Formatted extraction alone would accept adjacent numbers such as 0-1.
    return (input >> value) && std::isfinite(value) && (input.eof() ||
        std::isspace(static_cast<char>(input.peek()), std::locale::classic()));
}

void check_bounds(const TopoDS_Shape& shape, std::istringstream& input, const std::string& entity,
                  double tolerance = 0.001) {
    Bnd_Box bounds;
    BRepBndLib::AddOptimal(shape, bounds, false, false);
    if (bounds.IsVoid() || bounds.IsOpen()) throw std::runtime_error("Missing " + entity + " bounds.");
    for (const auto& point : {bounds.CornerMin(), bounds.CornerMax()}) {
        for (double coordinate : {point.X(), point.Y(), point.Z()}) {
            double expected;
            if (!read_number(input, expected) || !std::isfinite(coordinate)
                || std::abs(coordinate - expected) > tolerance) {
                throw std::runtime_error("Converted " + entity + " disagrees with saved bounds.");
            }
        }
    }
}

// Match the converter's saved body order before exposing independent leaves.
// Reject reordered records rather than guessing which body goes where.
void check_bodies(const TopoDS_Shape& shape, const char* records, std::vector<Component>& components) {
    std::istringstream input(records);
    input.imbue(std::locale::classic());
    components.push_back({0, "Solid bodies", {}});
    for (TopExp_Explorer it(shape, TopAbs_SOLID); it.More(); it.Next()) {
        const auto& solid = it.Current();
        int faces = 0;
        for (TopExp_Explorer face(solid, TopAbs_FACE); face.More(); face.Next()) ++faces;
        int expected_faces;
        double volume;
        if (!(input >> expected_faces >> volume) || faces != expected_faces) {
            throw std::runtime_error("Converted body has unexpected faces.");
        }
        check_volume(solid, volume);
        check_bounds(solid, input, "body");
        components.push_back({1, "Body " + std::to_string(components.size()), solid});
    }
    if (!(input >> std::ws).eof()) throw std::runtime_error("Unexpected extra body data.");
    if (components.size() == 2) components.clear(); // No selector for a single solid.
}

// Compare the entire saved polynomial surface, not a few sampled points.
// Knot multiplicities are encoded by repeating the knot in the input.
bool matches_blend(const BRepAdaptor_Surface& surface, std::istringstream& input) {
    if (surface.GetType() != GeomAbs_BSplineSurface || surface.UDegree() != 3
        || surface.VDegree() != 3 || surface.IsUPeriodic() || surface.IsVPeriodic()
        || surface.IsURational() || surface.IsVRational()) return false;
    const int rows = surface.NbUPoles(), cols = surface.NbVPoles();
    double count;
    if (rows < 4 || rows > 64 || cols < 4 || cols > 64
        || !read_number(input, count) || count != rows
        || !read_number(input, count) || count != cols) return false;
    const auto spline = surface.BSpline(); // Includes the placement of the imported face.
    auto matches = [&](double actual) {
        double expected;
        return read_number(input, expected) && std::abs(actual - expected) <= 1e-8;
    };
    auto knots = [&](const auto& values, const auto& multiplicities) {
        double previous = 0;
        for (int i = 1; i <= values.Length(); ++i) {
            double knot;
            if (!read_number(input, knot) || (i > 1 && knot <= previous)
                || std::abs(values(i) - knot) > 1e-8) return false;
            for (int j = 1; j < multiplicities(i); ++j) {
                double repeated;
                if (!read_number(input, repeated) || repeated != knot) return false;
            }
            previous = knot;
        }
        return true;
    };
    if (!knots(spline->UKnots(), spline->UMultiplicities())
        || !knots(spline->VKnots(), spline->VMultiplicities())) return false;
    for (int i = 1; i <= rows; ++i) {
        for (int j = 1; j <= cols; ++j) {
            const auto& p = spline->Pole(i, j);
            if (!matches(p.X()) || !matches(p.Y()) || !matches(p.Z())) return false;
        }
    }
    return true;
}

bool matches_surface(const TopoDS_Face& face, std::string_view kind, std::istringstream& input) {
    const BRepAdaptor_Surface surface(face);
    const auto type = surface.GetType();
    if (kind == "blend") return matches_blend(surface, input);
    if (kind == "plane") return type == GeomAbs_Plane;
    if (kind == "cylinder") return type == GeomAbs_Cylinder;
    if (kind == "sphere" || kind == "cone") {
        double expected;
        if (!read_number(input, expected) || expected <= 0) return false;
        if (kind == "sphere") {
            return type == GeomAbs_Sphere && matches_property(surface.Sphere().Radius(), expected);
        }
        return type == GeomAbs_Cone && expected < std::acos(0.0)
            && matches_property(std::abs(surface.Cone().SemiAngle()), expected);
    }
    if (kind != "torus" || type != GeomAbs_Torus) return false;
    const auto torus = surface.Torus();
    return std::isfinite(torus.MajorRadius()) && torus.MajorRadius() > torus.MinorRadius()
        && torus.MinorRadius() > 0;
}

void check_faces(const TopoDS_Shape& shape, const char* records) {
    for (const unsigned char byte : std::string_view(records)) {
        if (byte > 0x7f) throw std::runtime_error("Face checks must be ASCII.");
    }
    std::istringstream input(records);
    input.imbue(std::locale::classic());
    for (TopExp_Explorer it(shape, TopAbs_FACE); it.More(); it.Next()) {
        const auto& face = TopoDS::Face(it.Current());
        std::string kind;
        if (!(input >> kind) || !matches_surface(face, kind, input)) {
            throw std::runtime_error("Converted face has a missing or unexpected surface.");
        }
        double expected;
        if (!read_number(input, expected) || expected <= 0) {
            throw std::runtime_error("Invalid source face area.");
        }
        GProp_GProps properties;
        const double error = BRepGProp::SurfaceProperties(face, properties, 1e-8);
        if (!std::isfinite(error) || error < 0 || error > 1e-6) {
            throw std::runtime_error("Could not verify the integral on this CAD face.");
        }
        const double area = properties.Mass();
        if (area <= 0 || !matches_property(area, expected)) {
            throw std::runtime_error("Converted face disagrees with saved area.");
        }
        // Half of the blend budget is reserved for source trim uncertainty.
        check_bounds(face, input, "face", kind == "blend" ? 0.0005 : 0.001);
    }
    if (!(input >> std::ws).eof()) throw std::runtime_error("Unexpected extra face data.");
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
    const bool watch = arg < argc && std::string_view(argv[arg]) == "--watch";
    if (watch) ++arg;
    const bool measure = !watch && arg < argc && std::string_view(argv[arg]) == "--measure";
    if (measure) ++arg;
    const bool converted = argc >= 5 && argc <= 8 && std::string_view(argv[1]) == "--check-solids";
    const bool face_checks = converted && argc == 8;
    if (converted) arg = argc - 1;
    const bool freecad = !converted && arg < argc && std::string_view(argv[arg]) == "--freecad";
    const std::string_view option = (freecad || argc - arg == 2) ? argv[arg++] : "";
    if (argc - arg != 1 || (!option.empty() && option != "--iges" && option != "--brep" && !freecad) ||
        (measure && (freecad || !std::filesystem::path(argv[arg]).is_absolute()))) {
        std::cerr << "Usage: formatlas-step-mesh [--watch] [--iges|--brep] FILE\n"
                  << "       formatlas-step-mesh --check-solids BODIES FACES [VOLUME_MM3 [BODY_CHECKS [FACE_CHECKS]]] FILE\n"
                  << "       formatlas-step-mesh --measure [--iges|--brep] ABSOLUTE_FILE\n"
                  << "       formatlas-step-mesh [--watch] --freecad DIR\n";
        return 2;
    }
    try {
        if (watch && !watch_tab()) return 1;
        std::cout.imbue(std::locale::classic());
        const char* path = argv[arg];
        TopoDS_Shape shape;
        std::vector<Component> components;
        FaceColors colors;
        if (option == "--iges") {
            shape = read_exchange<IGESControl_Reader>(path, "Open Cascade could not read IGES geometry.");
        } else if (option == "--brep") {
            shape = read_brep(path);
        } else if (freecad) {
            shape = read_freecad(path, components);
        } else {
            shape = read_exchange<STEPControl_Reader>(path, "Open Cascade could not read STEP geometry.",
                                                      converted ? nullptr : &components,
                                                      converted || measure ? nullptr : &colors);
        }
        if (converted) check_solids(shape, argv[2], argv[3], face_checks);
        if (converted && argc >= 6) {
            std::size_t parsed = 0;
            const double volume = std::stod(argv[4], &parsed);
            if (parsed != std::strlen(argv[4])) throw std::runtime_error("Invalid source volume.");
            check_volume(shape, volume);
            if (argc >= 7) check_bodies(shape, argv[5], components);
            if (face_checks) check_faces(shape, argv[6]);
        }
        const auto frame = model_frame(shape);
        if (measure) measure_shape(shape, frame, components);
        else {
            mesh_shape(shape, frame, option == "--brep" ? "source" : "mm");
            write_colors(shape, colors);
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
