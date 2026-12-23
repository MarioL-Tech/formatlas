#pragma once

#include <TopoDS_Shape.hxx>

#include <array>
#include <vector>

class STEPControl_Reader;
struct Component;

// In placed face traversal order. Unstyled faces use the viewer's default.
using FaceColor = std::array<unsigned char, 4>;
using FaceColors = std::vector<FaceColor>;

FaceColors step_colors(STEPControl_Reader& reader, const TopoDS_Shape& root,
                       const std::vector<Component>& components);
