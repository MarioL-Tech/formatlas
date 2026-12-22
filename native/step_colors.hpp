#pragma once

#include <TopoDS_Shape.hxx>

#include <array>
#include <unordered_map>

class STEPControl_Reader;

// Definition-level opaque sRGB. Unstyled faces use the viewer's default.
using FaceColor = std::array<unsigned char, 4>;
using FaceColors = std::unordered_map<const TopoDS_TShape*, FaceColor>;

FaceColors step_colors(STEPControl_Reader& reader, const TopoDS_Shape& root);
