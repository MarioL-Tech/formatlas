#include "dimensions.hpp"

#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_MakeVertex.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepClass3d_SolidClassifier.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepGProp.hxx>
#include <BRep_Tool.hxx>
#include <BRep_Builder.hxx>
#include <Bnd_Box.hxx>
#include <GCPnts_AbscissaPoint.hxx>
#include <GProp_GProps.hxx>
#include <IntCurvesFace_ShapeIntersector.hxx>
#include <Precision.hxx>
#include <Standard_Failure.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Edge.hxx>
#include <TopoDS_Face.hxx>
#include <TopoDS_Iterator.hxx>
#include <TopoDS_Vertex.hxx>
#include <gp_Cylinder.hxx>
#include <gp_Lin.hxx>
#include <gp_Sphere.hxx>

#include <algorithm>
#include <cmath>
#include <iomanip>
#include <iostream>
#include <limits>
#include <locale>
#include <optional>
#include <sstream>
#include <stdexcept>
#include <string>
#include <unordered_map>
#include <utility>
#include <vector>

namespace {
struct Ray {
    gp_Lin line;
    double extent;
};

struct FaceHit {
    TopoDS_Face face;
    gp_Pnt point;
};

struct EdgeHit {
    TopoDS_Edge edge;
    gp_Pnt point;
    double distance = std::numeric_limits<double>::infinity();
};

bool finite(const gp_XYZ& xyz) {
    return std::isfinite(xyz.X()) && std::isfinite(xyz.Y()) && std::isfinite(xyz.Z());
}

void write_xyz(std::ostream& out, const gp_XYZ& xyz) {
    if (!finite(xyz)) throw std::runtime_error("Measurement returned a non-finite point.");
    out << ' ' << xyz.X() << ' ' << xyz.Y() << ' ' << xyz.Z();
}

void write_length(std::ostream& out, double length) {
    if (!std::isfinite(length) || length < 0.0) {
        throw std::runtime_error("Measurement returned an invalid length.");
    }
    out << ' ' << length;
}

void end_args(std::istream& in) {
    in >> std::ws;
    if (!in.eof()) throw std::runtime_error("Unexpected measurement arguments.");
}

bool has_curve(const TopoDS_Edge& edge) {
    TopLoc_Location location;
    double first, last;
    return !BRep_Tool::Curve(edge, location, first, last).IsNull();
}

std::optional<gp_Cylinder> cylindrical_surface(const BRepAdaptor_Surface& surface) {
    if (surface.GetType() == GeomAbs_Cylinder) return surface.Cylinder();
    // IGES type 120 can encode a cylinder as a line revolved about a
    // parallel axis. Use the actual generating line, never a fitted circle.
    if (surface.GetType() == GeomAbs_SurfaceOfRevolution) {
        const auto curve = surface.BasisCurve();
        const auto axis = surface.AxeOfRevolution();
        if (!curve.IsNull() && curve->GetType() == GeomAbs_Line &&
            curve->Line().Direction().IsParallel(axis.Direction(), Precision::Angular())) {
            const double radius = gp_Lin(axis).Distance(curve->Line().Location());
            if (radius > Precision::Confusion())
                return gp_Cylinder(gp_Ax3(axis.Location(), axis.Direction()), radius);
        }
    }
    return std::nullopt;
}

class Dimensions {
public:
    Dimensions(const TopoDS_Shape& shape, const ModelFrame& frame, bool masked = false)
        : shape_(shape), frame_(frame), masked_(masked) {}

    void command(std::istream& in, std::ostream& out) {
        std::string command;
        in >> command;
        const bool hover = command == "hover";
        if (hover && !(in >> command)) throw std::runtime_error("Missing hover mode.");
        if ((command == "bounds" || (command == "component-bounds" && masked_)) && !hover) {
            end_args(in);
            bounds(out, command == "component-bounds");
        } else if (command == "properties" && !hover) {
            end_args(in);
            properties(out);
        } else if ((command == "component-sums" || command == "component-properties") && masked_ && !hover) {
            end_args(in);
            component_sums(out, command == "component-properties");
        } else if (command == "area" && !hover) {
            const auto ray = read_ray(in);
            end_args(in);
            const auto hit = pick(ray);
            if (!BRepCheck_Analyzer(hit.face).IsValid())
                throw std::runtime_error("Cannot measure an invalid face.");
            out << ' ' << surface_area(hit.face);
            write_xyz(out, normalize(hit.point));
        } else if (command == "thickness" && !hover) {
            const auto ray = read_ray(in);
            end_args(in);
            thickness(out, ray);
        } else if (command == "faces" && !hover) {
            const auto first = read_ray(in);
            const auto second = read_ray(in);
            end_args(in);
            faces(out, pick(first), pick(second));
        } else if (command == "faces" || command == "edge" || command == "round" || command == "auto" ||
                   command == "angle" || command == "center") {
            const auto ray = read_ray(in);
            double snap;
            if (!(in >> snap) || !std::isfinite(snap) || snap < 0.0) {
                throw std::runtime_error("Expected a finite nonnegative snap distance.");
            }
            end_args(in);
            snap *= frame_.units_per_normalized;
            if (!std::isfinite(snap)) throw std::runtime_error("Snap distance is too large.");
            const auto hit = pick(ray);
            if (hover) {
                // Skip expensive proximity searches on heavily perforated
                // faces, without restricting explicit measurements.
                int count = 0;
                for (TopExp_Explorer it(hit.face, TopAbs_EDGE); it.More(); it.Next()) {
                    if (++count > 256) throw std::runtime_error("Face exceeds highlight limit.");
                }
            }
            if (command == "faces") hover_face(out, hit.face);
            else if (command == "edge") edge(out, hit, snap, hover);
            else if (command == "round" || command == "center")
                round(out, hit, snap, hover, command == "center");
            else if (command == "angle") angle_reference(out, hit, snap, hover);
            else automatic(out, hit, snap, hover);
        } else {
            throw std::runtime_error("Unknown measurement command.");
        }
    }

private:
    TopoDS_Shape shape_;
    const ModelFrame& frame_;
    bool masked_;
    IntCurvesFace_ShapeIntersector intersector_;
    bool loaded_ = false;
    std::optional<bool> closed_solid_;

    Ray read_ray(std::istream& in) const {
        double ox, oy, oz, dx, dy, dz;
        if (!(in >> ox >> oy >> oz >> dx >> dy >> dz)) {
            throw std::runtime_error("Expected a finite ray origin and direction.");
        }
        const auto origin = frame_.center.XYZ() + gp_XYZ(ox, oy, oz) * frame_.units_per_normalized;
        const auto length = std::hypot(dx, dy, dz);
        const auto extent = length * frame_.units_per_normalized;
        if (!finite(origin) || !std::isfinite(extent) || extent <= 0.0) {
            throw std::runtime_error("Invalid measurement ray.");
        }
        return {gp_Lin(gp_Pnt(origin), gp_Dir(dx / length, dy / length, dz / length)), extent};
    }

    gp_XYZ normalize(const gp_Pnt& point) const {
        return (point.XYZ() - frame_.center.XYZ()) / frame_.units_per_normalized;
    }

    void check_surfaces() const {
        for (TopExp_Explorer explorer(shape_, TopAbs_FACE); explorer.More(); explorer.Next()) {
            TopLoc_Location location;
            if (BRep_Tool::Surface(TopoDS::Face(explorer.Current()), location).IsNull()) {
                throw std::runtime_error("This model has faces without exact CAD surfaces.");
            }
        }
    }

    FaceHit pick(const Ray& ray) {
        if (!loaded_) {
            check_surfaces();
            intersector_.Load(shape_, Precision::Confusion());
            loaded_ = true;
        }
        intersector_.PerformNearest(ray.line, 0.0, ray.extent);
        if (!intersector_.IsDone()) throw std::runtime_error("Open Cascade could not intersect this ray.");
        if (intersector_.NbPnt() == 0) throw std::runtime_error("No visible CAD face at this pick.");
        // Results are sorted by the parameter along the ray, starting at its near end.
        return {intersector_.Face(1), intersector_.Pnt(1)};
    }

    bool single_closed_solid() const {
        auto solid = shape_;
        while (solid.ShapeType() == TopAbs_COMPOUND) {
            TopoDS_Iterator it(solid);
            if (!it.More()) return false;
            solid = it.Value();
            it.Next();
            if (it.More()) return false;
        }
        if (solid.ShapeType() != TopAbs_SOLID || !BRepCheck_Analyzer(solid).IsValid()) return false;
        for (TopExp_Explorer it(solid, TopAbs_SHELL); it.More(); it.Next()) {
            if (!BRep_Tool::IsClosed(it.Current())) return false;
        }
        BRepClass3d_SolidClassifier classifier(solid);
        classifier.PerformInfinitePoint(Precision::Confusion());
        return classifier.State() == TopAbs_OUT;
    }

    void require_solid() {
        if (!closed_solid_) closed_solid_ = single_closed_solid();
        if (!*closed_solid_) throw std::runtime_error("This measurement needs one valid closed solid.");
    }

    static double checked_property(double value, double error) {
        if (!std::isfinite(value) || value <= 0 || !std::isfinite(error) || error < 0 || error > 1e-6)
            throw std::runtime_error("Could not verify the integral on this CAD geometry.");
        return value;
    }

    static double surface_area(const TopoDS_Shape& shape) {
        GProp_GProps area;
        const double error = BRepGProp::SurfaceProperties(shape, area, 1e-8);
        return checked_property(area.Mass(), error);
    }

    std::pair<double, double> integrals(GProp_GProps& volume) {
        check_surfaces();
        require_solid();
        const double area = surface_area(shape_);
        const double error = BRepGProp::VolumeProperties(shape_, volume, 1e-8);
        return {area, checked_property(volume.Mass(), error)};
    }

    void properties(std::ostream& out) {
        GProp_GProps volume;
        const auto [area, size] = integrals(volume);
        out << ' ' << area << ' ' << size;
        write_xyz(out, normalize(volume.CentreOfMass()));
    }

    void component_sums(std::ostream& out, bool with_center) const {
        // Only visible_shape creates this compound: one direct child per
        // selected leaf, even when two placements use the same solid.
        long double area = 0, volume = 0, mx = 0, my = 0, mz = 0;
        // A rigid placement leaves both integrals unchanged. Share only
        // forward occurrences of the very same transferred topology.
        struct Solid {
            double area, volume;
            gp_Pnt center;
        };
        std::unordered_map<const TopoDS_TShape*, Solid> checked;
        for (TopoDS_Iterator it(shape_); it.More(); it.Next()) {
            const auto& leaf = it.Value();
            const auto& placement = leaf.Location().Transformation();
            const bool rigid = leaf.Orientation() == TopAbs_FORWARD &&
                               placement.ScaleFactor() == 1.0 && !placement.IsNegative();
            const auto key = leaf.TShape().get();
            const auto hit = rigid ? checked.find(key) : checked.end();
            Solid value;
            if (hit != checked.end()) {
                value = hit->second;
            } else {
                // Cache the center in the prototype's coordinates, not
                // the first occurrence's. Keep the legacy sums unchanged.
                const auto solid = rigid && with_center ? leaf.Located(TopLoc_Location()) : leaf;
                GProp_GProps props;
                const auto [surface, size] = Dimensions(solid, frame_).integrals(props);
                value = {surface, size, props.CentreOfMass()};
                if (rigid) checked.emplace(key, value);
            }
            area += value.area;
            volume += value.volume;
            if (with_center) {
                if (rigid) value.center.Transform(placement);
                const long double weight = value.volume;
                mx += weight * value.center.X();
                my += weight * value.center.Y();
                mz += weight * value.center.Z();
            }
        }
        const auto limit = std::numeric_limits<double>::max();
        if (area > limit || volume > limit)
            throw std::runtime_error("Component sums exceed the measurement range.");
        out << (with_center ? " solids " : " sums ") << shape_.NbChildren() << ' ' << area << ' ' << volume;
        if (with_center) write_xyz(out, gp_XYZ(mx / volume, my / volume, mz / volume));
    }

    void thickness(std::ostream& out, const Ray& ray) {
        const auto hit = pick(ray);
        require_solid();
        if (intersector_.State(1) != TopAbs_IN || intersector_.Transition(1) != IntCurveSurface_In)
            throw std::runtime_error("Pick inside a face, away from edges and seams.");

        gp_Pnt start;
        gp_Vec du, dv;
        BRepAdaptor_Surface(hit.face).D1(intersector_.UParameter(1), intersector_.VParameter(1),
                                        start, du, dv);
        auto inward = du.Crossed(dv);
        if (hit.face.Orientation() == TopAbs_FORWARD) inward.Reverse();
        if (inward.Magnitude() <= gp::Resolution())
            throw std::runtime_error("No unique surface normal here.");

        // Include the starting face in the ordered intersections. Require a
        // clean entry followed by an exit; never skip an ambiguous near wall
        // to report a farther surface across a void.
        const double tol = std::max(Precision::Confusion(), BRep_Tool::Tolerance(hit.face));
        intersector_.Perform(gp_Lin(start, gp_Dir(inward)), -tol, 2 * frame_.units_per_normalized + tol);
        if (!intersector_.IsDone() || intersector_.NbPnt() < 2 ||
            !intersector_.Face(1).IsSame(hit.face) || std::abs(intersector_.WParameter(1)) > tol ||
            intersector_.Transition(1) != IntCurveSurface_In ||
            intersector_.Transition(2) != IntCurveSurface_Out || intersector_.State(2) != TopAbs_IN ||
            intersector_.WParameter(2) <= tol + BRep_Tool::Tolerance(intersector_.Face(2)))
            throw std::runtime_error("No unambiguous wall exit. Pick another point.");
        write_length(out, intersector_.WParameter(2));
        write_xyz(out, normalize(start));
        write_xyz(out, normalize(intersector_.Pnt(2)));
    }

    void bounds(std::ostream& out, bool assembly_coordinates) const {
        check_surfaces();
        for (TopExp_Explorer explorer(shape_, TopAbs_EDGE); explorer.More(); explorer.Next()) {
            const auto& edge = TopoDS::Edge(explorer.Current());
            if (!BRep_Tool::Degenerated(edge) && !has_curve(edge)) {
                throw std::runtime_error("This model has edges without exact 3D CAD curves.");
            }
        }
        Bnd_Box box;
        BRepBndLib::AddOptimal(shape_, box, false, false);
        if (box.IsVoid() || box.IsOpen()) throw std::runtime_error("The model has no finite dimensions.");
        const auto min = box.CornerMin();
        const auto max = box.CornerMax();
        if (assembly_coordinates) {
            // Report the placed STEP bounds before centering the view.
            out << " bounds " << shape_.NbChildren();
            write_xyz(out, min.XYZ());
            write_xyz(out, max.XYZ());
            return;
        }
        write_xyz(out, max.XYZ() - min.XYZ());
        write_xyz(out, normalize(min));
        write_xyz(out, normalize(max));
    }

    void faces(std::ostream& out, const FaceHit& first, const FaceHit& second) const {
        if (first.face.IsSame(second.face)) throw std::runtime_error("Pick two different faces.");
        const BRepExtrema_DistShapeShape distance(first.face, second.face);
        if (!distance.IsDone() || distance.NbSolution() == 0) {
            throw std::runtime_error("Open Cascade could not compute a distance between these faces.");
        }
        write_length(out, distance.Value());
        write_xyz(out, normalize(distance.PointOnShape1(1)));
        write_xyz(out, normalize(distance.PointOnShape2(1)));
    }

    EdgeHit nearest_edge(const FaceHit& hit, double snap, bool circle_only,
                         bool skip_seam = false) const {
        const TopoDS_Vertex vertex = BRepBuilderAPI_MakeVertex(hit.point);
        EdgeHit nearest;
        for (TopExp_Explorer explorer(hit.face, TopAbs_EDGE); explorer.More(); explorer.Next()) {
            const auto& edge = TopoDS::Edge(explorer.Current());
            if (BRep_Tool::Degenerated(edge) || !has_curve(edge)) continue;
            // A seam can be snapped in manual mode, but it isn't a physical
            // edge and must not hide the diameter of a round wall.
            if (skip_seam && BRep_Tool::IsClosed(edge, hit.face)) continue;
            if (circle_only && BRepAdaptor_Curve(edge).GetType() != GeomAbs_Circle) continue;
            const BRepExtrema_DistShapeShape distance(vertex, edge);
            if (!distance.IsDone() || distance.NbSolution() == 0) continue;
            const double tolerance = std::max({Precision::Confusion(), BRep_Tool::Tolerance(edge),
                                               BRep_Tool::Tolerance(hit.face)});
            if (distance.Value() - tolerance <= snap && distance.Value() < nearest.distance) {
                nearest = {edge, distance.PointOnShape2(1), distance.Value()};
            }
        }
        return nearest;
    }

    void edge(std::ostream& out, const FaceHit& hit, double snap, bool hover) const {
        const auto picked = nearest_edge(hit, snap, false);
        if (picked.edge.IsNull()) throw std::runtime_error("No exact CAD edge within snap distance.");
        if (hover) hover_curve(out, BRepAdaptor_Curve(picked.edge));
        else edge_length(out, picked);
    }

    void edge_length(std::ostream& out, const EdgeHit& picked) const {
        const BRepAdaptor_Curve curve(picked.edge);
        write_length(out, GCPnts_AbscissaPoint::Length(curve, curve.FirstParameter(),
                                                      curve.LastParameter(), Precision::Confusion()));
        write_xyz(out, normalize(picked.point));
        curve_guide(out, curve);
    }

    void curve_guide(std::ostream& out, const BRepAdaptor_Curve& curve, int max_points = 49) const {
        // These bounded samples only draw the annotation. They never enter
        // the length or radius calculation.
        const int steps = curve.GetType() == GeomAbs_Line ? 1 : max_points - 1;
        out << ' ' << steps + 1;
        const double first = curve.FirstParameter(), last = curve.LastParameter();
        for (int i = 0; i <= steps; ++i) {
            const auto param = i == steps ? last : first + (last - first) * (double(i) / steps);
            write_xyz(out, normalize(curve.Value(param)));
        }
    }

    void hover_curve(std::ostream& out, const BRepAdaptor_Curve& curve) const {
        out << " 1";
        curve_guide(out, curve);
    }

    void hover_face(std::ostream& out, const TopoDS_Face& face) const {
        constexpr int max_paths = 64;
        constexpr int max_points = 512;
        std::vector<TopoDS_Edge> edges;
        for (TopExp_Explorer explorer(face, TopAbs_EDGE); explorer.More(); explorer.Next()) {
            const auto& edge = TopoDS::Edge(explorer.Current());
            if ((edge.Orientation() != TopAbs_FORWARD && edge.Orientation() != TopAbs_REVERSED) ||
                BRep_Tool::Degenerated(edge) || BRep_Tool::IsClosed(edge, face) || !has_curve(edge)) {
                continue;
            }
            if (edges.size() == max_paths) throw std::runtime_error("Face exceeds highlight limit.");
            edges.push_back(edge);
        }
        if (edges.empty()) throw std::runtime_error("No visible CAD boundary at this pick.");
        const int points_per_path = std::min(49, max_points / static_cast<int>(edges.size()));
        out << ' ' << edges.size();
        for (const auto& edge : edges) curve_guide(out, BRepAdaptor_Curve(edge), points_per_path);
    }

    void rim_guide(std::ostream& out, const BRepAdaptor_Curve& curve, const gp_Pnt& point) const {
        const auto circle = curve.Circle();
        write_length(out, circle.Radius());
        write_xyz(out, normalize(circle.Location()));
        write_xyz(out, normalize(point));
        curve_guide(out, curve);
    }

    void round_guide(std::ostream& out, double radius, const gp_Pnt& center,
                     const gp_Pnt& point, gp_Vec tangent, bool hover) const {
        const gp_Vec radial = gp_Vec(center, point).Normalized() * radius;
        tangent = tangent.Normalized() * radius;
        if (hover) {
            out << " 1";
        } else {
            write_length(out, radius);
            write_xyz(out, normalize(center));
            write_xyz(out, normalize(center.Translated(radial)));
        }
        constexpr int steps = 48;
        const double turn = 2.0 * std::acos(-1.0);
        out << ' ' << steps + 1;
        for (int i = 0; i <= steps; ++i) {
            const double angle = turn * i / steps;
            write_xyz(out, normalize(center.Translated(radial * std::cos(angle) +
                                                       tangent * std::sin(angle))));
        }
    }

    // Axis data is in original CAD coordinates, separate from the normalized
    // guide. Spacing must not depend on pick depth or the display samples.
    void write_axis(std::ostream& out, const gp_Pnt& center, const gp_Dir& direction) const {
        write_xyz(out, center.XYZ());
        write_xyz(out, direction.XYZ());
    }

    void round(std::ostream& out, const FaceHit& hit, double snap, bool hover, bool center) const {
        const auto rim = nearest_edge(hit, snap, true, center);
        if (!rim.edge.IsNull()) {
            const BRepAdaptor_Curve curve(rim.edge);
            if (hover) hover_curve(out, curve);
            else {
                if (center) write_axis(out, curve.Circle().Location(), curve.Circle().Axis().Direction());
                rim_guide(out, curve, rim.point);
            }
            return;
        }
        if (surface_guide(out, hit, "", hover, center)) return;
        if (center) throw std::runtime_error("Pick a circular rim or cylindrical wall.");
        throw std::runtime_error("Pick a cylinder, sphere or circular edge.");
    }

    bool surface_guide(std::ostream& out, const FaceHit& hit, const char* prefix, bool hover,
                       bool axis_only = false) const {
        const BRepAdaptor_Surface surface(hit.face);
        if (const auto cylinder = cylindrical_surface(surface)) {
            const auto axis = cylinder->Axis();
            const gp_Vec along(axis.Direction());
            const gp_Pnt origin = axis.Location();
            const gp_Pnt center = origin.Translated(along * gp_Vec(origin, hit.point).Dot(along));
            if (!hover && axis_only) write_axis(out, center, axis.Direction());
            if (!hover) out << prefix;
            round_guide(out, cylinder->Radius(), center, hit.point,
                        along.Crossed(gp_Vec(center, hit.point)), hover);
            return true;
        }
        if (!axis_only && surface.GetType() == GeomAbs_Sphere) {
            const auto sphere = surface.Sphere();
            const gp_Pnt center = sphere.Location();
            const gp_Ax2 plane(center, gp_Dir(gp_Vec(center, hit.point)));
            if (!hover) out << prefix;
            round_guide(out, sphere.Radius(), center, hit.point, gp_Vec(plane.XDirection()), hover);
            return true;
        }
        return false;
    }

    void angle_reference(std::ostream& out, const FaceHit& hit, double snap, bool hover) const {
        const auto picked = nearest_edge(hit, snap, false, true);
        if (!picked.edge.IsNull()) {
            const BRepAdaptor_Curve curve(picked.edge);
            if (curve.GetType() == GeomAbs_Line) {
                if (hover) {
                    hover_curve(out, curve);
                } else {
                    out << " edge";
                    write_xyz(out, normalize(picked.point));
                    write_xyz(out, curve.Line().Direction().XYZ());
                    write_xyz(out, normalize(curve.Value(curve.FirstParameter())));
                    write_xyz(out, normalize(curve.Value(curve.LastParameter())));
                }
                return;
            }
        }
        const BRepAdaptor_Surface surface(hit.face);
        if (surface.GetType() != GeomAbs_Plane) {
            throw std::runtime_error("Pick a flat face or a straight edge to measure an angle.");
        }
        if (hover) return hover_face(out, hit.face);
        out << " plane";
        write_xyz(out, normalize(hit.point));
        write_xyz(out, surface.Plane().Axis().Direction().XYZ());
    }

    void automatic(std::ostream& out, const FaceHit& hit, double snap, bool hover) const {
        const auto picked = nearest_edge(hit, snap, false, true);
        if (!picked.edge.IsNull()) {
            const BRepAdaptor_Curve curve(picked.edge);
            if (hover) {
                hover_curve(out, curve);
            } else if (curve.GetType() == GeomAbs_Circle) {
                out << " round";
                rim_guide(out, curve, picked.point);
            } else {
                out << " edge";
                edge_length(out, picked);
            }
            return;
        }
        if (surface_guide(out, hit, " round", hover)) return;
        if (hover) return hover_face(out, hit.face);
        out << " face";
        write_xyz(out, normalize(hit.point));
    }
};

TopoDS_Shape visible_shape(const std::vector<Component>& components, const std::string& mask) {
    BRep_Builder builder;
    TopoDS_Compound visible;
    builder.MakeCompound(visible);
    std::size_t i = 0;
    for (const auto& row : components) {
        if (row.leaf.IsNull()) continue;
        if (i >= mask.size() || (mask[i] != '0' && mask[i] != '1'))
            throw std::runtime_error("Invalid STEP visibility mask.");
        if (mask[i++] == '1') builder.Add(visible, row.leaf);
    }
    if (!visible.NbChildren() || i != mask.size())
        throw std::runtime_error("No matching visible STEP components.");
    return visible;
}
}

void measure_shape(const TopoDS_Shape& shape, const ModelFrame& frame,
                   const std::vector<Component>& components) {
    std::optional<Dimensions> dimensions(std::in_place, shape, frame);
    std::cout << "formatlas-dimensions-v4 " << std::setprecision(std::numeric_limits<double>::max_digits10)
              << frame.units_per_normalized << '\n' << std::flush;
    std::string line;
    while (std::getline(std::cin, line)) {
        try {
            std::istringstream input(line);
            input.imbue(std::locale::classic());
            std::ostringstream result;
            result.imbue(std::locale::classic());
            result << "ok" << std::setprecision(std::numeric_limits<double>::max_digits10);
            if (line.rfind("visible ", 0) == 0) {
                const auto mask = line.substr(8);
                // Discard cached intersections and solid checks, but retain
                // the original model frame so rays and annotations stay put.
                dimensions.emplace(mask == "all" ? shape : visible_shape(components, mask),
                                   frame, mask != "all");
            } else {
                dimensions->command(input, result);
            }
            std::cout << result.str() << '\n' << std::flush;
        } catch (const Standard_Failure&) {
            std::cout << "error Open Cascade could not compute this measurement.\n" << std::flush;
        } catch (const std::exception& error) {
            std::cout << "error " << error.what() << '\n' << std::flush;
        }
    }
}
