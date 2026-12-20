#include <lib3mf_implicit.hpp>
#include <zip.h>

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <filesystem>
#include <iostream>
#include <memory>
#include <stdexcept>
#include <string>
#include <vector>

namespace {
constexpr std::uint64_t archive_limit = 128 * 1024 * 1024;
constexpr std::uint64_t triangle_limit = 3'000'000;
using Point = std::array<double, 3>;
using Triangle = std::array<std::array<float, 3>, 3>;

void check_archive(const char* path) {
    if (std::filesystem::file_size(path) > archive_limit) {
        throw std::runtime_error("3MF archive exceeds 128 MiB.");
    }
    std::unique_ptr<zip_t, decltype(&zip_discard)> zip(zip_open(path, ZIP_RDONLY, nullptr),
                                                      zip_discard);
    if (!zip) throw std::runtime_error("Could not read the 3MF archive.");
    const auto entries = zip_get_num_entries(zip.get(), 0);
    if (entries < 0 || entries > 4096) throw std::runtime_error("Too many 3MF archive entries.");
    std::uint64_t remaining = archive_limit;
    for (zip_int64_t i = 0; i < entries; ++i) {
        zip_stat_t stat{};
        if (zip_stat_index(zip.get(), i, 0, &stat) != 0 || !(stat.valid & ZIP_STAT_SIZE)
            || stat.size > remaining) {
            throw std::runtime_error("3MF exceeds the 128 MiB unpacked archive limit.");
        }
        remaining -= stat.size;
    }
}

// Lib3MF stores the three basis vectors, then translation.
struct Transform {
    std::array<Point, 4> columns{{{1, 0, 0}, {0, 1, 0}, {0, 0, 1}, {0, 0, 0}}};

    Point apply(Point point, bool translate) const {
        Point result{};
        for (int i = 0; i < 3; ++i) {
            result[i] = columns[0][i] * point[0] + columns[1][i] * point[1]
                + columns[2][i] * point[2] + (translate ? columns[3][i] : 0.0);
        }
        return result;
    }

    Transform combine(const Lib3MF::sTransform& local) const {
        Transform combined;
        for (int i = 0; i < 4; ++i) {
            const auto& c = local.m_Fields[i];
            combined.columns[i] = apply({c[0], c[1], c[2]}, i == 3);
        }
        return combined;
    }

    bool mirrored() const {
        const auto& a = columns[0];
        const auto& b = columns[1];
        const auto& c = columns[2];
        return a[0] * (b[1] * c[2] - b[2] * c[1])
            + a[1] * (b[2] * c[0] - b[0] * c[2])
            + a[2] * (b[0] * c[1] - b[1] * c[0]) < 0;
    }
};

struct Scene {
    Lib3MF::PModel model;
    std::vector<Triangle> triangles;
    std::size_t visited = 0;

    void add(const Lib3MF::PObject& object, const Transform& world, unsigned depth) {
        if (depth > 64 || ++visited > 100'000)
            throw std::runtime_error("3MF exceeds the component hierarchy limit.");
        if (!object) throw std::runtime_error("3MF has a missing referenced object.");
        const auto id = object->GetUniqueResourceID();
        if (object->IsComponentsObject()) {
            auto group = model->GetComponentsObjectByID(id);
            for (Lib3MF_uint32 i = 0; i < group->GetComponentCount(); ++i) {
                auto component = group->GetComponent(i);
                add(component->GetObjectResource(),
                    component->HasTransform() ? world.combine(component->GetTransform()) : world,
                    depth + 1);
            }
        } else if (object->IsMeshObject()) {
            auto mesh = model->GetMeshObjectByID(id);
            if (mesh->BeamLattice()->GetBeamCount() != 0 || mesh->HasSlices(false))
                throw std::runtime_error("3MF beam lattices and slices are not supported.");
            const auto count = mesh->GetTriangleCount();
            if (count > triangle_limit - triangles.size())
                throw std::runtime_error("3MF exceeds the 3 million triangle limit after placing components.");
            const bool flip = world.mirrored();
            for (Lib3MF_uint32 i = 0; i < count; ++i) {
                auto indices = mesh->GetTriangle(i);
                if (flip) std::swap(indices.m_Indices[1], indices.m_Indices[2]);
                Triangle triangle{};
                for (int j = 0; j < 3; ++j) {
                    const auto p = mesh->GetVertex(indices.m_Indices[j]);
                    const auto& c = p.m_Coordinates;
                    const auto transformed = world.apply({c[0], c[1], c[2]}, true);
                    for (int k = 0; k < 3; ++k) {
                        triangle[j][k] = static_cast<float>(transformed[k]);
                        if (!std::isfinite(triangle[j][k]))
                            throw std::runtime_error("3MF contains a non-finite vertex or transform.");
                    }
                }
                triangles.push_back(triangle);
            }
        } else {
            throw std::runtime_error("3MF contains geometry other than triangle meshes and components.");
        }
    }
};

void write_u32(std::uint32_t value) {
    const unsigned char bytes[] = {static_cast<unsigned char>(value),
        static_cast<unsigned char>(value >> 8), static_cast<unsigned char>(value >> 16),
        static_cast<unsigned char>(value >> 24)};
    std::cout.write(reinterpret_cast<const char*>(bytes), sizeof bytes);
}
}

int main(int argc, char** argv) {
    if (argc != 2) return 2;
    try {
        check_archive(argv[1]);
        Scene scene{Lib3MF::CWrapper::loadLibrary()->CreateModel(), {}};
        auto reader = scene.model->QueryReader("3mf");
        // Lib3MF promotes optional vendor attributes and unknown metadata
        // to errors in strict mode. Keep rejecting every other warning,
        // including unsupported required extensions and missing resources.
        reader->SetStrictModeActive(false);
        reader->ReadFromFile(argv[1]);
        const auto warnings = reader->GetWarningCount();
        for (Lib3MF_uint32 i = 0; i < warnings; ++i) {
            Lib3MF_uint32 code = 0;
            const auto description = reader->GetWarning(i, code);
            constexpr Lib3MF_uint32 unknown_metadata = 0x80B2;
            constexpr Lib3MF_uint32 optional_namespace_attribute = 0x80A7;
            if (code != unknown_metadata && code != optional_namespace_attribute) {
                throw std::runtime_error(description);
            }
        }
        auto items = scene.model->GetBuildItems();
        const Transform identity;
        while (items->MoveNext()) {
            auto item = items->GetCurrent();
            scene.add(item->GetObjectResource(),
                      item->HasObjectTransform() ? identity.combine(item->GetObjectTransform()) : identity,
                      0);
        }
        if (scene.triangles.empty()) throw std::runtime_error("No triangle build items found in this 3MF.");
        // Instance transforms and coordinates use the declared model unit.
        using Unit = Lib3MF::eModelUnit;
        const char* unit;
        switch (scene.model->GetUnit()) {
            case Unit::MicroMeter: unit = "um"; break;
            case Unit::MilliMeter: unit = "mm"; break;
            case Unit::CentiMeter: unit = "cm"; break;
            case Unit::Meter: unit = "m"; break;
            case Unit::Inch: unit = "in"; break;
            case Unit::Foot: unit = "ft"; break;
            default: throw std::runtime_error("Unknown 3MF length unit.");
        }
        std::cout << "formatlas-3mf-v2\n" << unit << '\n' << scene.triangles.size() << '\n';
        static_assert(sizeof(float) == sizeof(std::uint32_t));
        for (const auto& triangle : scene.triangles)
            for (const auto& vertex : triangle)
                for (float axis : vertex) {
                    std::uint32_t bits;
                    std::memcpy(&bits, &axis, sizeof bits);
                    write_u32(bits);
                }
        return std::cout ? 0 : 1;
    } catch (const std::exception& error) {
        std::cerr << error.what() << '\n';
        return 1;
    }
}
